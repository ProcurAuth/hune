// SPDX-License-Identifier: MIT OR Apache-2.0
//! The closed grammar of the lines of `SHOW GRANTS FOR CURRENT_USER()` (M1 of 8e.13).
//!
//! A line passes in one of two forms. Each other line fails. The functions never give the text of a line,
//! because a line of MariaDB can hold the hash of the password: a failure names the number of the line and a
//! fixed reason only.
//!
//! 1. `GRANT USAGE ON *.* TO <account>`, and on MariaDB a tail of `IDENTIFIED ...`, `REQUIRE ...` and
//!    `WITH <limit> <n> ...`. `WITH GRANT OPTION` never passes.
//! 2. `GRANT <list> ON <database>.<table> TO <account>`, where each item of the list is `SELECT` or
//!    `SELECT (<names>)`, the table is a name or `*`, and the database is a name other than `mysql`, `sys`,
//!    `performance_schema` and `information_schema`.

/// A token of a grant line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    /// A word, in upper case.
    Word(String),
    /// A name in backticks, with the doubled backticks undone.
    Name(String),
    /// A text in single quote marks. Its content is never kept.
    Text,
    /// A number, with digits and an optional fraction.
    Number,
    /// One punctuation byte: `*`, `.`, `,`, `(`, `)`, `@`.
    Punct(u8),
}

fn tokenize(b: &[u8]) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b' ' {
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Word(String::from_utf8_lossy(&b[s..i]).to_ascii_uppercase()));
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            out.push(Tok::Number);
        } else if c == b'`' {
            let mut name = Vec::new();
            i += 1;
            loop {
                let rest = b.get(i..)?;
                let j = rest.iter().position(|x| *x == b'`')?;
                name.extend_from_slice(&rest[..j]);
                i += j + 1;
                if b.get(i) == Some(&b'`') {
                    name.push(b'`');
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(Tok::Name(String::from_utf8_lossy(&name).into_owned()));
        } else if c == b'\'' {
            i += 1;
            loop {
                match b.get(i) {
                    None => return None,
                    Some(b'\\') => i += 2,
                    Some(b'\'') if b.get(i + 1) == Some(&b'\'') => i += 2,
                    Some(b'\'') => {
                        i += 1;
                        break;
                    }
                    Some(_) => i += 1,
                }
            }
            out.push(Tok::Text);
        } else if matches!(c, b'*' | b'.' | b',' | b'(' | b')' | b'@') {
            out.push(Tok::Punct(c));
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn word(&mut self, w: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Word(x)) if x == w) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn punct(&mut self, p: u8) -> bool {
        if self.peek() == Some(&Tok::Punct(p)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn name(&mut self) -> Option<String> {
        match self.peek() {
            Some(Tok::Name(n)) => {
                let n = n.clone();
                self.i += 1;
                Some(n)
            }
            _ => None,
        }
    }
    fn text(&mut self) -> bool {
        if self.peek() == Some(&Tok::Text) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn any_word(&mut self) -> bool {
        if matches!(self.peek(), Some(Tok::Word(_))) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn done(&self) -> bool {
        self.i == self.t.len()
    }
    /// `<user>@<host>`, each in backticks or in single quote marks.
    fn account(&mut self) -> bool {
        let part = |p: &mut P| p.name().is_some() || p.text();
        part(self) && self.punct(b'@') && part(self)
    }
}

/// The resource limits that MariaDB prints after `WITH`.
const LIMITS: [&str; 5] = [
    "MAX_QUERIES_PER_HOUR",
    "MAX_UPDATES_PER_HOUR",
    "MAX_CONNECTIONS_PER_HOUR",
    "MAX_USER_CONNECTIONS",
    "MAX_STATEMENT_TIME",
];

/// The databases that a `SELECT` grant MUST NOT name (8e.14).
const REFUSED_DATABASES: [&str; 4] = ["mysql", "sys", "performance_schema", "information_schema"];

/// The tail of a `USAGE` line of MariaDB. Gives false for each other text.
fn usage_tail(p: &mut P) -> bool {
    while !p.done() {
        if p.word("IDENTIFIED") {
            if p.word("BY") {
                if !(p.word("PASSWORD") && p.text()) {
                    return false;
                }
            } else if p.word("VIA") {
                loop {
                    if !p.any_word() {
                        return false;
                    }
                    if p.word("USING") {
                        let ok = p.text() || (p.word("PASSWORD") && p.punct(b'(') && p.text() && p.punct(b')'));
                        if !ok {
                            return false;
                        }
                    }
                    if !p.word("OR") {
                        break;
                    }
                }
            } else {
                return false;
            }
        } else if p.word("REQUIRE") {
            if !(p.word("SSL") || p.word("X509") || p.word("NONE")) {
                loop {
                    if !((p.word("ISSUER") || p.word("SUBJECT") || p.word("CIPHER")) && p.text()) {
                        return false;
                    }
                    if !p.word("AND")
                        && !matches!(p.peek(), Some(Tok::Word(w)) if w == "ISSUER" || w == "SUBJECT" || w == "CIPHER")
                    {
                        break;
                    }
                }
            }
        } else if p.word("WITH") {
            let mut any = false;
            while LIMITS.iter().any(|l| p.word(l)) {
                if p.peek() != Some(&Tok::Number) {
                    return false;
                }
                p.i += 1;
                any = true;
            }
            if !any {
                // This includes `WITH GRANT OPTION`.
                return false;
            }
        } else {
            return false;
        }
    }
    true
}

/// Checks one line of `SHOW GRANTS` (M1). Gives a fixed reason when the line fails.
///
/// # Errors
///
/// The line does not have one of the two forms of 8e.13.
#[cfg(test)]
pub(crate) fn check_line(line: &[u8]) -> Result<(), &'static str> {
    grant_database(line).map(|_| ())
}

/// Checks one line like [`check_line`] and gives the database pattern of a `SELECT` line, or `None` for the line
/// `USAGE`.
///
/// # Errors
///
/// As [`check_line`].
pub(crate) fn grant_database(line: &[u8]) -> Result<Option<String>, &'static str> {
    let Some(t) = tokenize(line) else {
        return Err("the line has a form that the check does not read");
    };
    let mut p = P { t, i: 0 };
    if !p.word("GRANT") {
        return Err("the line is not a GRANT");
    }
    if p.word("USAGE") {
        if !(p.word("ON") && p.punct(b'*') && p.punct(b'.') && p.punct(b'*') && p.word("TO") && p.account()) {
            return Err("the USAGE line has another form");
        }
        return if usage_tail(&mut p) { Ok(None) } else { Err("the USAGE line has a refused tail") };
    }
    // The list of privileges: SELECT, or SELECT (names), separated by commas.
    loop {
        if !p.word("SELECT") {
            return Err("the line grants a privilege other than SELECT, or a role");
        }
        if p.punct(b'(') {
            loop {
                if p.name().is_none() {
                    return Err("the column list has another form");
                }
                if p.punct(b')') {
                    break;
                }
                if !p.punct(b',') {
                    return Err("the column list has another form");
                }
            }
        }
        if !p.punct(b',') {
            break;
        }
    }
    if !p.word("ON") {
        return Err("the line has no ON");
    }
    let Some(db) = p.name() else {
        return Err("the SELECT grant is not on a named database");
    };
    if REFUSED_DATABASES.iter().any(|r| like_matches(db.as_bytes(), r.as_bytes())) {
        return Err("the SELECT grant is on a database of the server, or on a pattern that matches one");
    }
    if !p.punct(b'.') || !(p.punct(b'*') || p.name().is_some()) {
        return Err("the SELECT grant has another form");
    }
    if !(p.word("TO") && p.account()) {
        return Err("the SELECT grant has another form");
    }
    if !p.done() {
        return Err("the SELECT grant has a tail, for example WITH GRANT OPTION");
    }
    Ok(Some(db))
}

/// Tells if the database name of a grant, read as a `LIKE` pattern, matches `name` (8e.13, form 2).
///
/// In a grant, `%` matches any sequence and `_` matches one character, and `\` makes the next character plain. The
/// match folds ASCII case. A grant at the table level reads the name as plain text on MySQL, but the check reads it
/// as a pattern there too: that side is the safe one.
pub(crate) fn like_matches(pattern: &[u8], name: &[u8]) -> bool {
    // The tokens of the pattern: `None` for `%`, `Some(None)` for `_`, `Some(Some(b))` for a plain byte.
    let mut tokens: Vec<Option<Option<u8>>> = Vec::with_capacity(pattern.len());
    let mut i = 0;
    while i < pattern.len() {
        match pattern[i] {
            b'%' => tokens.push(None),
            b'_' => tokens.push(Some(None)),
            b'\\' if i + 1 < pattern.len() => {
                i += 1;
                tokens.push(Some(Some(pattern[i].to_ascii_lowercase())));
            }
            b => tokens.push(Some(Some(b.to_ascii_lowercase()))),
        }
        i += 1;
    }
    // reach[j]: the first j bytes of the name match the tokens read so far.
    let mut reach = vec![false; name.len() + 1];
    reach[0] = true;
    for t in tokens {
        let mut next = vec![false; name.len() + 1];
        match t {
            None => {
                let mut any = false;
                for j in 0..=name.len() {
                    any |= reach[j];
                    next[j] = any;
                }
            }
            Some(one) => {
                for j in 0..name.len() {
                    if reach[j] && one.is_none_or(|b| b == name[j].to_ascii_lowercase()) {
                        next[j + 1] = true;
                    }
                }
            }
        }
        reach = next;
    }
    reach[name.len()]
}

/// Checks each line (M1). Gives the number of the first line that fails, from 1, and its reason.
///
/// # Errors
///
/// The first line that fails.
#[cfg(test)]
pub(crate) fn check_lines<'a>(lines: impl IntoIterator<Item = &'a [u8]>) -> Result<(), (usize, &'static str)> {
    for (i, line) in lines.into_iter().enumerate() {
        check_line(line).map_err(|r| (i + 1, r))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn my01_a_wildcard_database_that_matches_a_database_of_the_server_fails() {
        for db in ["%", "my_ql", "m%", "sy_", "perf%", "MYSQL", "%schema", "information\\_schema", "_ys"] {
            let line = format!("GRANT SELECT ON `{db}`.* TO `hune`@`%`");
            assert!(check_line(line.as_bytes()).is_err(), "{line}");
            let line = format!("GRANT SELECT ON `{db}`.`user` TO `hune`@`%`");
            assert!(check_line(line.as_bytes()).is_err(), "{line}");
        }
        for db in ["shop", "shop\\_db", "shop%", "my\\_ql", "mysqlx", "sys2"] {
            let line = format!("GRANT SELECT ON `{db}`.* TO `hune`@`%`");
            assert_eq!(check_line(line.as_bytes()), Ok(()), "{line}");
        }
    }

    #[test]
    fn my01_the_measured_lines_of_a_good_account_pass() {
        for line in [
            "GRANT USAGE ON *.* TO `hune_ro`@`%`",
            "GRANT SELECT ON `shop`.* TO `hune_ro`@`%`",
            "GRANT SELECT ON `shop`.`orders` TO `hune_tbl`@`%`",
            "GRANT SELECT (`id`) ON `shop`.`orders` TO `hune_col`@`%`",
            "GRANT SELECT (`id`, `total`), SELECT (`x`) ON `shop`.`orders` TO `hune_col`@`%`",
            "GRANT USAGE ON *.* TO `hune_ro`@`%` IDENTIFIED BY PASSWORD '*0123456789ABCDEF'",
            "GRANT USAGE ON *.* TO `hune_ro`@`%` IDENTIFIED BY PASSWORD '*AB' REQUIRE SSL WITH MAX_USER_CONNECTIONS 18 MAX_STATEMENT_TIME 60.000000",
            "GRANT USAGE ON *.* TO `hune_sha2`@`%` IDENTIFIED VIA caching_sha2_password USING '$A$005$x''y' REQUIRE SSL",
            "GRANT USAGE ON *.* TO 'hune_ro'@'localhost'",
            "GRANT SELECT ON `a``b`.* TO `u`@`%`",
        ] {
            assert_eq!(check_line(line.as_bytes()), Ok(()), "{line}");
        }
    }

    #[test]
    fn my01_each_refused_form_fails() {
        for line in [
            "GRANT SELECT ON *.* TO `u`@`%`",
            "GRANT SELECT, INSERT ON `shop`.* TO `u`@`%`",
            "GRANT SELECT, EXECUTE ON `shop`.* TO `u`@`%`",
            "GRANT FILE ON *.* TO `u`@`%`",
            "GRANT PROCESS ON *.* TO `u`@`%`",
            "GRANT ALL PRIVILEGES ON `shop`.* TO `u`@`%`",
            "GRANT SELECT ON `shop`.* TO `u`@`%` WITH GRANT OPTION",
            "GRANT USAGE ON *.* TO `u`@`%` WITH GRANT OPTION",
            "GRANT `r_write`@`%` TO `u`@`%`",
            "GRANT `r_write` TO `u`@`%`",
            "GRANT PROXY ON ''@'%' TO 'u'@'%' WITH GRANT OPTION",
            "GRANT SYSTEM_VARIABLES_ADMIN ON *.* TO `u`@`%`",
            "GRANT SELECT ON `mysql`.* TO `u`@`%`",
            "GRANT SELECT ON `MySQL`.`user` TO `u`@`%`",
            "GRANT SELECT ON `performance_schema`.* TO `u`@`%`",
            "GRANT SELECT ON `sys`.* TO `u`@`%`",
            "SET DEFAULT ROLE `r` FOR `u`@`%`",
            "GRANT USAGE ON `shop`.* TO `u`@`%`",
            "GRANT SELECT ON `shop`.* TO `u`@`%` REQUIRE SSL",
            "GRANT USAGE ON *.* TO `u`@`%` IDENTIFIED BY 'clear'",
            "GRANT USAGE ON *.* TO `u`@`%` WITH MAX_USER_CONNECTIONS",
            "GRANT SELECT ON `shop`.* TO `u`@`%`; GRANT INSERT ON *.* TO `u`@`%`",
            "GRANT SELECT ON `shop`.* TO `u`@`%` \u{0}",
            "",
        ] {
            assert!(check_line(line.as_bytes()).is_err(), "{line}");
        }
    }

    #[test]
    fn my01_a_failure_names_the_line_and_never_its_text() {
        let lines =
            ["GRANT USAGE ON *.* TO `u`@`%` IDENTIFIED BY PASSWORD '*SECRETHASH'", "GRANT INSERT ON *.* TO `u`@`%`"];
        let e = check_lines(lines.iter().map(|l| l.as_bytes())).expect_err("line 2");
        // A hash with bytes that are not UTF-8 still passes.
        let raw: &[u8] = b"GRANT USAGE ON *.* TO `u`@`%` IDENTIFIED VIA caching_sha2_password USING '\xff\x00\x27\x27'";
        assert_eq!(check_line(raw), Ok(()));
        assert_eq!(e.0, 2);
        assert!(!e.1.contains("SECRET"));
    }
}

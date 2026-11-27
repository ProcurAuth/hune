// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lints of the SQL of the schema: the transactional lint for `base.sql` and each step, and the
//! expand-only lint for each step of number 3 or more. The module is compiled for the tests only.
//!
//! The lints read tokens, not text. A comment, a string, a quoted identifier and a dollar-quoted
//! body each give one token, so a word inside them never counts as a statement word.

/// One token of the SQL text.
#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// A word that is not quoted: a keyword or a name.
    Word(String),
    /// A name in double quotes, without the quotes.
    Quoted(String),
    /// A string literal or a dollar-quoted body.
    Str,
    /// A number.
    Num,
    /// One other character.
    Sym(char),
}

/// A token with its place in the text.
#[derive(Debug, Clone)]
struct Tk {
    tok: Tok,
    start: usize,
    end: usize,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Splits SQL text into tokens. Comments are dropped.
fn tokenize(sql: &str) -> Vec<Tk> {
    let chars: Vec<(usize, char)> = sql.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let at = |i: usize| chars.get(i).map(|c| c.1);
    let pos = |i: usize| chars.get(i).map_or(sql.len(), |c| c.0);
    while i < chars.len() {
        let c = chars[i].1;
        let start = pos(i);
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && at(i + 1) == Some('-') {
            while i < chars.len() && chars[i].1 != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == Some('*') {
            let mut depth = 1;
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i].1 == '/' && at(i + 1) == Some('*') {
                    depth += 1;
                    i += 2;
                } else if chars[i].1 == '*' && at(i + 1) == Some('/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if c == '\'' {
            i = skip_string(&chars, i, false);
            out.push(Tk { tok: Tok::Str, start, end: pos(i) });
        } else if c == '"' {
            let mut name = String::new();
            i += 1;
            while i < chars.len() {
                if chars[i].1 == '"' {
                    if at(i + 1) == Some('"') {
                        name.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                name.push(chars[i].1);
                i += 1;
            }
            out.push(Tk { tok: Tok::Quoted(name), start, end: pos(i) });
        } else if c == '$' && dollar_tag(&chars, i).is_some() {
            let tag = dollar_tag(&chars, i).unwrap_or_default();
            let close: Vec<char> = tag.chars().collect();
            i += close.len();
            while i < chars.len() && !(chars[i].1 == '$' && matches_at(&chars, i, &close)) {
                i += 1;
            }
            i = (i + close.len()).min(chars.len());
            out.push(Tk { tok: Tok::Str, start, end: pos(i) });
        } else if is_ident_start(c) {
            let mut j = i;
            while j < chars.len() && is_ident_part(chars[j].1) {
                j += 1;
            }
            let word: String = chars[i..j].iter().map(|c| c.1).collect();
            if (word == "E" || word == "e") && at(j) == Some('\'') {
                i = skip_string(&chars, j, true);
                out.push(Tk { tok: Tok::Str, start, end: pos(i) });
            } else {
                i = j;
                out.push(Tk { tok: Tok::Word(word), start, end: pos(i) });
            }
        } else if c.is_ascii_digit() {
            while i < chars.len() && (chars[i].1.is_ascii_alphanumeric() || chars[i].1 == '.') {
                i += 1;
            }
            out.push(Tk { tok: Tok::Num, start, end: pos(i) });
        } else {
            i += 1;
            out.push(Tk { tok: Tok::Sym(c), start, end: pos(i) });
        }
    }
    out
}

/// The text `$tag$` that opens a dollar-quoted body at `i`, if there is one.
fn dollar_tag(chars: &[(usize, char)], i: usize) -> Option<String> {
    let mut j = i + 1;
    if chars.get(j).is_some_and(|c| is_ident_start(c.1) && c.1 != '$') {
        while chars.get(j).is_some_and(|c| c.1.is_alphanumeric() || c.1 == '_') {
            j += 1;
        }
    }
    if chars.get(j).map(|c| c.1) == Some('$') { Some(chars[i..=j].iter().map(|c| c.1).collect()) } else { None }
}

fn matches_at(chars: &[(usize, char)], i: usize, pat: &[char]) -> bool {
    pat.iter().enumerate().all(|(k, p)| chars.get(i + k).map(|c| c.1) == Some(*p))
}

/// Skips a string literal that starts at the quote `i`. With `escapes`, a backslash escapes the next character.
fn skip_string(chars: &[(usize, char)], mut i: usize, escapes: bool) -> usize {
    i += 1;
    while i < chars.len() {
        let c = chars[i].1;
        if escapes && c == '\\' {
            i += 2;
            continue;
        }
        if c == '\'' {
            if chars.get(i + 1).map(|c| c.1) == Some('\'') {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    i
}

/// One statement: its tokens and its text.
struct Stmt<'a> {
    toks: Vec<Tk>,
    sql: &'a str,
}

impl Stmt<'_> {
    fn text(&self) -> String {
        let (Some(a), Some(b)) = (self.toks.first(), self.toks.last()) else { return String::new() };
        let one: String = self.sql[a.start..b.end].split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > 80 { format!("{}...", one.chars().take(80).collect::<String>()) } else { one }
    }

    /// The token `i` is the unquoted word `kw`, in any letter case.
    fn kw(&self, i: usize, kw: &str) -> bool {
        matches!(self.toks.get(i).map(|t| &t.tok), Some(Tok::Word(w)) if w.eq_ignore_ascii_case(kw))
    }

    fn sym(&self, i: usize, c: char) -> bool {
        matches!(self.toks.get(i).map(|t| &t.tok), Some(Tok::Sym(s)) if *s == c)
    }

    fn name_at(&self, i: usize) -> Option<(&str, bool)> {
        match self.toks.get(i).map(|t| &t.tok) {
            Some(Tok::Word(w)) => Some((w.as_str(), false)),
            Some(Tok::Quoted(w)) => Some((w.as_str(), true)),
            _ => None,
        }
    }

    fn has_seq(&self, words: &[&str]) -> bool {
        (0..self.toks.len()).any(|i| words.iter().enumerate().all(|(k, w)| self.kw(i + k, w)))
    }
}

/// Splits the SQL text into statements at the `;` that are not inside a string, a comment or a body.
fn statements(sql: &str) -> Vec<Stmt<'_>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for t in tokenize(sql) {
        if t.tok == Tok::Sym(';') {
            if !cur.is_empty() {
                out.push(Stmt { toks: std::mem::take(&mut cur), sql });
            }
        } else {
            cur.push(t);
        }
    }
    if !cur.is_empty() {
        out.push(Stmt { toks: cur, sql });
    }
    out
}

/// Checks that the name at `i` is `public.<name>`. It gives the index after the name.
fn qualified(st: &Stmt<'_>, i: usize) -> Result<usize, String> {
    let Some((first, quoted)) = st.name_at(i) else { return Ok(i) };
    let shown = if quoted { format!("\"{first}\"") } else { first.to_owned() };
    if !st.sym(i + 1, '.') || st.name_at(i + 2).is_none() {
        return Err(format!("the name {shown} is not qualified with public: {}", st.text()));
    }
    let is_public = if quoted { first == "public" } else { first.eq_ignore_ascii_case("public") };
    if !is_public {
        return Err(format!("the name {shown} is qualified with a schema other than public: {}", st.text()));
    }
    Ok(i + 3)
}

/// The index after the words `words` that start at `i` in order, each one optional in the list `optional`.
fn skip_words(st: &Stmt<'_>, mut i: usize, optional: &[&[&str]]) -> usize {
    'again: loop {
        for seq in optional {
            if seq.iter().enumerate().all(|(k, w)| st.kw(i + k, w)) {
                i += seq.len();
                continue 'again;
            }
        }
        return i;
    }
}

const FIRST_FORBIDDEN: &[&str] = &[
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "ABORT",
    "END",
    "START",
    "SAVEPOINT",
    "RELEASE",
    "VACUUM",
    "RESET",
    "GRANT",
    "REVOKE",
];
const PAIRS_FORBIDDEN: &[(&str, &str)] = &[
    ("CREATE", "EXTENSION"),
    ("CREATE", "ROLE"),
    ("CREATE", "USER"),
    ("CREATE", "GROUP"),
    ("CREATE", "DATABASE"),
    ("CREATE", "TABLESPACE"),
    ("ALTER", "SYSTEM"),
    ("ALTER", "ROLE"),
    ("ALTER", "USER"),
    ("ALTER", "DATABASE"),
    ("ALTER", "DEFAULT"),
    ("DROP", "ROLE"),
    ("DROP", "USER"),
    ("DROP", "DATABASE"),
    ("DROP", "EXTENSION"),
];

/// The transactional lint. It gives one text for each violation. `name` names the file in the texts.
pub(super) fn lint_transactional(name: &str, sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    for st in statements(sql) {
        let mut found: Vec<String> = Vec::new();
        let first = match st.toks.first().map(|t| &t.tok) {
            Some(Tok::Word(w)) => w.to_ascii_uppercase(),
            _ => String::new(),
        };
        if FIRST_FORBIDDEN.contains(&first.as_str()) {
            found.push(format!("the statement {first} is not allowed in a step: {}", st.text()));
        }
        if first == "SET" && !st.kw(1, "LOCAL") {
            found.push(format!("SET without LOCAL changes the session: {}", st.text()));
        }
        for (a, b) in PAIRS_FORBIDDEN {
            if st.kw(0, a) && st.kw(1, b) {
                found.push(format!("{a} {b} is not allowed in a step: {}", st.text()));
            }
        }
        if (0..st.toks.len()).any(|i| st.kw(i, "CONCURRENTLY")) {
            found.push(format!("CONCURRENTLY is not allowed in a step: {}", st.text()));
        }
        // The names must be qualified with public.
        let check = |found: &mut Vec<String>, r: Result<usize, String>| {
            if let Err(e) = r {
                found.push(e);
            }
        };
        let temp: &[&[&str]] = &[&["GLOBAL"], &["LOCAL"], &["TEMPORARY"], &["TEMP"], &["UNLOGGED"]];
        if st.kw(0, "CREATE") {
            let i = skip_words(&st, 1, temp);
            if st.kw(i, "TABLE") {
                check(&mut found, qualified(&st, skip_words(&st, i + 1, &[&["IF", "NOT", "EXISTS"]])));
            }
        }
        if st.kw(0, "ALTER") && st.kw(1, "TABLE") {
            check(&mut found, qualified(&st, skip_words(&st, 2, &[&["IF", "EXISTS"], &["ONLY"]])));
        }
        if st.kw(0, "DROP") && st.kw(1, "TABLE") {
            check(&mut found, qualified(&st, skip_words(&st, 2, &[&["IF", "EXISTS"]])));
        }
        if st.kw(0, "INSERT") && st.kw(1, "INTO") {
            check(&mut found, qualified(&st, 2));
        }
        if st.kw(0, "DELETE") && st.kw(1, "FROM") {
            check(&mut found, qualified(&st, skip_words(&st, 2, &[&["ONLY"]])));
        }
        if st.kw(0, "UPDATE") {
            check(&mut found, qualified(&st, skip_words(&st, 1, &[&["ONLY"]])));
        }
        if st.kw(0, "CREATE") {
            let i = skip_words(&st, 1, &[&["UNIQUE"]]);
            if st.kw(i, "INDEX") {
                if let Some(on) = (i..st.toks.len()).find(|k| st.kw(*k, "ON")) {
                    check(&mut found, qualified(&st, skip_words(&st, on + 1, &[&["ONLY"]])));
                }
            }
            let i = skip_words(&st, 1, &[&["OR", "REPLACE"]]);
            if st.kw(i, "FUNCTION") || st.kw(i, "PROCEDURE") {
                check(&mut found, qualified(&st, i + 1));
                if st.has_seq(&["SECURITY", "DEFINER"]) && !st.has_seq(&["SET", "search_path"]) {
                    found.push(format!("a SECURITY DEFINER function needs SET search_path: {}", st.text()));
                }
            }
        }
        for i in 0..st.toks.len() {
            if st.kw(i, "REFERENCES") {
                check(&mut found, qualified(&st, i + 1));
            }
        }
        out.extend(found.into_iter().map(|m| format!("{name}: {m}")));
    }
    out
}

/// The expand-only lint of the step `step`: CREATE TABLE, ALTER TABLE ... ADD COLUMN (nullable, or NOT NULL
/// with DEFAULT), non-unique CREATE INDEX, and CREATE FUNCTION (not OR REPLACE).
pub(super) fn lint_expand_only(step: i32, sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    for st in statements(sql) {
        let mut bad = |why: &str| out.push(format!("step {step}: {why}: {}", st.text()));
        if st.kw(0, "CREATE") && st.kw(1, "TABLE") {
            continue;
        }
        if st.kw(0, "CREATE") && st.kw(1, "INDEX") {
            continue;
        }
        if st.kw(0, "CREATE") && (st.kw(1, "FUNCTION") || st.kw(1, "PROCEDURE")) {
            continue;
        }
        if st.kw(0, "ALTER") && st.kw(1, "TABLE") {
            let mut i = skip_words(&st, 2, &[&["IF", "EXISTS"], &["ONLY"]]);
            // The table name: `public.name`.
            i = if st.sym(i + 1, '.') { i + 3 } else { i + 1 };
            let rest = &st.toks[i.min(st.toks.len())..];
            let mut actions: Vec<Vec<&Tk>> = vec![Vec::new()];
            let mut depth = 0i32;
            for t in rest {
                match t.tok {
                    Tok::Sym('(') => depth += 1,
                    Tok::Sym(')') => depth -= 1,
                    Tok::Sym(',') if depth == 0 => {
                        actions.push(Vec::new());
                        continue;
                    }
                    _ => {}
                }
                if let Some(last) = actions.last_mut() {
                    last.push(t);
                }
            }
            let word = |a: &[&Tk], k: usize, w: &str| matches!(a.get(k).map(|t| &t.tok), Some(Tok::Word(x)) if x.eq_ignore_ascii_case(w));
            let mut ok = true;
            for a in &actions {
                if !word(a, 0, "ADD") {
                    bad("only ADD COLUMN is allowed in ALTER TABLE");
                    ok = false;
                    break;
                }
                let column = word(a, 1, "COLUMN");
                let constraint =
                    ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN", "EXCLUDE"].iter().any(|w| word(a, 1, w));
                if !column && constraint {
                    bad("ADD of a constraint is not allowed");
                    ok = false;
                    break;
                }
                let has = |seq: &[&str]| (0..a.len()).any(|k| seq.iter().enumerate().all(|(j, w)| word(a, k + j, w)));
                if has(&["NOT", "NULL"]) && !has(&["DEFAULT"]) {
                    bad("a NOT NULL column needs a DEFAULT");
                    ok = false;
                    break;
                }
                if has(&["PRIMARY", "KEY"]) || has(&["UNIQUE"]) || has(&["REFERENCES"]) || has(&["GENERATED"]) {
                    bad("a new column cannot have a key, a unique constraint, a reference or a generated value");
                    ok = false;
                    break;
                }
            }
            let _ = ok;
            continue;
        }
        bad("the statement is not allowed in an expand-only step");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::schema::{BASE_SQL, STEP_SQL};
    use super::*;

    fn has(v: &[String], needle: &str) -> bool {
        v.iter().any(|m| m.contains(needle))
    }

    #[test]
    fn the_schema_files_pass_the_transactional_lint() {
        assert_eq!(lint_transactional("base.sql", BASE_SQL), Vec::<String>::new());
        for (n, sql) in STEP_SQL {
            assert_eq!(lint_transactional(&format!("step-{n}"), sql), Vec::<String>::new());
        }
    }

    #[test]
    fn the_steps_from_3_pass_the_expand_only_lint() {
        for (n, sql) in STEP_SQL.iter().filter(|s| s.0 >= 3) {
            assert_eq!(lint_expand_only(*n, sql), Vec::<String>::new(), "step {n}");
        }
    }

    #[test]
    fn the_transactional_lint_refuses_each_forbidden_statement() {
        let cases = [
            ("BEGIN; CREATE TABLE public.a (x int)", "BEGIN"),
            ("CREATE TABLE public.a (x int); COMMIT", "COMMIT"),
            ("ROLLBACK", "ROLLBACK"),
            ("START TRANSACTION", "START"),
            ("ABORT", "ABORT"),
            ("END", "END"),
            ("SAVEPOINT s", "SAVEPOINT"),
            ("VACUUM public.a", "VACUUM"),
            ("CREATE INDEX CONCURRENTLY i ON public.a (x)", "CONCURRENTLY"),
            ("CREATE EXTENSION citext", "CREATE EXTENSION"),
            ("CREATE ROLE r", "CREATE ROLE"),
            ("CREATE USER r", "CREATE USER"),
            ("CREATE DATABASE d", "CREATE DATABASE"),
            ("ALTER SYSTEM SET work_mem = 1", "ALTER SYSTEM"),
            ("DROP ROLE r", "DROP ROLE"),
            ("GRANT SELECT ON public.a TO x", "GRANT"),
            ("REVOKE SELECT ON public.a FROM x", "REVOKE"),
            ("ALTER DEFAULT PRIVILEGES GRANT SELECT ON TABLES TO x", "ALTER DEFAULT"),
            ("SET statement_timeout = 1", "SET without LOCAL"),
        ];
        for (sql, needle) in cases {
            let v = lint_transactional("t", sql);
            assert!(has(&v, needle), "{sql:?} must fail with {needle:?}: {v:?}");
        }
        assert!(lint_transactional("t", "SET LOCAL statement_timeout = 1").is_empty());
    }

    #[test]
    fn the_transactional_lint_refuses_unqualified_names() {
        let cases = [
            "CREATE TABLE a (x int)",
            "CREATE TABLE IF NOT EXISTS a (x int)",
            "CREATE TABLE other.a (x int)",
            "ALTER TABLE a ADD COLUMN y int",
            "ALTER TABLE ONLY a ADD COLUMN y int",
            "DROP TABLE IF EXISTS a",
            "CREATE INDEX i ON a (x)",
            "CREATE UNIQUE INDEX i ON ONLY a (x)",
            "CREATE FUNCTION f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
            "CREATE OR REPLACE FUNCTION f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
            "CREATE TABLE public.a (x int REFERENCES b (id))",
            "INSERT INTO a VALUES (1)",
            "UPDATE a SET x = 1",
            "DELETE FROM a",
        ];
        for sql in cases {
            let v = lint_transactional("t", sql);
            assert!(has(&v, "qualified"), "{sql:?} must fail: {v:?}");
        }
        for sql in [
            "CREATE TABLE public.a (x int)",
            "CREATE TABLE \"public\".\"a\" (x int)",
            "CREATE TABLE PUBLIC.a (x int)",
            "ALTER TABLE ONLY public.a ADD COLUMN y int",
            "CREATE INDEX i ON public.a (x)",
            "CREATE TABLE public.a (x int REFERENCES public.b (id))",
            "CREATE FUNCTION public.f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
        ] {
            assert!(lint_transactional("t", sql).is_empty(), "{sql:?}");
        }
        // A quoted "PUBLIC" is another schema.
        assert!(has(&lint_transactional("t", "CREATE TABLE \"PUBLIC\".a (x int)"), "other than public"));
    }

    #[test]
    fn the_transactional_lint_checks_security_definer() {
        let bad = "CREATE FUNCTION public.f() RETURNS int LANGUAGE sql SECURITY DEFINER AS 'SELECT 1'";
        assert!(has(&lint_transactional("t", bad), "SECURITY DEFINER"));
        let good = "CREATE FUNCTION public.f() RETURNS int LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog \
                    AS 'SELECT 1'";
        assert!(lint_transactional("t", good).is_empty());
        let invoker = "CREATE FUNCTION public.f() RETURNS int LANGUAGE sql AS 'SELECT 1'";
        assert!(lint_transactional("t", invoker).is_empty());
    }

    #[test]
    fn the_lints_respect_quotes_dollar_quotes_and_comments() {
        let sql = r#"
            -- BEGIN; COMMIT; CREATE EXTENSION x;
            /* VACUUM; /* nested COMMIT */ still a comment: CREATE ROLE r; */
            CREATE TABLE public.a (
                note text DEFAULT 'BEGIN; COMMIT; CREATE ROLE r',
                "commit" text DEFAULT E'it''s a \' VACUUM; CONCURRENTLY'
            );
            CREATE FUNCTION public.f() RETURNS void LANGUAGE plpgsql AS $body$
            BEGIN
                PERFORM 1; -- COMMIT
                COMMIT;
            END
            $body$;
            CREATE FUNCTION public.g() RETURNS void LANGUAGE plpgsql AS $$ BEGIN ROLLBACK; END $$;
        "#;
        assert_eq!(lint_transactional("t", sql), Vec::<String>::new());
        // The words outside of these places are found.
        let v = lint_transactional("t", "CREATE TABLE public.a (x int); /* ok */ COMMIT -- end");
        assert!(has(&v, "COMMIT"), "{v:?}");
        // A parameter `$1` is not a dollar quote.
        assert_eq!(statements("SELECT $1; SELECT $2").len(), 2);
        // Statements split only outside strings and bodies.
        assert_eq!(statements("SELECT ';'; SELECT $$;$$; SELECT 1").len(), 3);
    }

    #[test]
    fn the_expand_only_lint_allows_four_forms() {
        let ok = [
            "CREATE TABLE public.t (id integer PRIMARY KEY)",
            "ALTER TABLE public.t ADD COLUMN a integer",
            "ALTER TABLE public.t ADD COLUMN a integer NOT NULL DEFAULT 0",
            "ALTER TABLE public.t ADD COLUMN a integer, ADD COLUMN b text CHECK (b <> '')",
            "ALTER TABLE ONLY public.t ADD a text",
            "CREATE INDEX t_a ON public.t (a)",
            "CREATE FUNCTION public.f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
        ];
        for sql in ok {
            assert_eq!(lint_expand_only(4, sql), Vec::<String>::new(), "{sql:?}");
        }
    }

    #[test]
    fn the_expand_only_lint_refuses_the_rest() {
        let bad = [
            "ALTER TABLE public.t DROP COLUMN a",
            "ALTER TABLE public.t ALTER COLUMN a SET NOT NULL",
            "ALTER TABLE public.t ALTER COLUMN a DROP NOT NULL",
            "ALTER TABLE public.t RENAME COLUMN a TO b",
            "ALTER TABLE public.t ADD COLUMN a integer, DROP COLUMN b",
            "ALTER TABLE public.t ADD COLUMN a integer NOT NULL",
            "ALTER TABLE public.t ADD COLUMN a integer UNIQUE",
            "ALTER TABLE public.t ADD COLUMN a integer PRIMARY KEY",
            "ALTER TABLE public.t ADD COLUMN a integer REFERENCES public.u (id)",
            "ALTER TABLE public.t ADD CONSTRAINT c CHECK (a > 0)",
            "ALTER TABLE public.t ADD PRIMARY KEY (a)",
            "CREATE UNIQUE INDEX t_a ON public.t (a)",
            "CREATE OR REPLACE FUNCTION public.f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
            "DROP TABLE public.t",
            "DROP INDEX public.t_a",
            "UPDATE public.t SET a = 1",
            "INSERT INTO public.t VALUES (1)",
            "DELETE FROM public.t",
            "TRUNCATE public.t",
            "CREATE VIEW public.v AS SELECT 1",
            "DROP FUNCTION public.f()",
            "ALTER TABLE public.t RENAME TO u",
        ];
        for sql in bad {
            let v = lint_expand_only(4, sql);
            assert!(!v.is_empty(), "{sql:?} must fail");
            assert!(v[0].starts_with("step 4: "), "{v:?}");
            assert!(v[0].contains(&sql[..sql.len().min(30)]), "the message gives the statement: {v:?}");
        }
    }
}

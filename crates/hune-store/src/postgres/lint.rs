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
    // A step makes no session change and runs no program: the runner sets its own settings, and a DO block, a CALL,
    // a SELECT or a WITH can run any statement through a function.
    "SET",
    "DO",
    "CALL",
    "SELECT",
    "WITH",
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
            if st.kw(i, "INDEX")
                && let Some(on) = (i..st.toks.len()).find(|k| st.kw(*k, "ON"))
            {
                check(&mut found, qualified(&st, skip_words(&st, on + 1, &[&["ONLY"]])));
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

/// The first step that the expand-only lint covers. Step 3 makes the column `min_reader` on the table of one row
/// `hune_schema`, with a CHECK that the lint refuses for a table of many rows. Each later step follows the lint.
pub(super) const EXPAND_ONLY_FROM: i32 = 4;

/// The type words that a serial column uses.
const SERIAL_TYPES: &[&str] = &["serial", "bigserial", "smallserial", "serial2", "serial4", "serial8"];

/// The words that follow the first word of a type name or its modifiers, for example `double precision`.
const TYPE_WORDS: &[&str] = &["precision", "varying", "with", "without", "time", "zone"];

/// The names `public.<name>` that a statement holds outside strings, in order.
fn public_names(st: &Stmt<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < st.toks.len() {
        let is_public = match st.name_at(i) {
            Some((n, true)) => n == "public",
            Some((n, false)) => n.eq_ignore_ascii_case("public"),
            None => false,
        };
        if is_public
            && st.sym(i + 1, '.')
            && let Some((name, _)) = st.name_at(i + 2)
        {
            out.push(name.to_owned());
            i += 3;
        } else {
            i += 1;
        }
    }
    out
}

/// The built-in types that a new column can have: the name (lowercase, words joined by one space) and whether the type
/// can have a list of numbers (a length, a precision or a scale). A type with a schema, a quoted type and any other
/// name are not in the list.
const CLOSED_TYPES: &[(&str, bool)] = &[
    ("text", false),
    ("varchar", true),
    ("character varying", true),
    ("boolean", false),
    ("bool", false),
    ("smallint", false),
    ("int2", false),
    ("integer", false),
    ("int", false),
    ("int4", false),
    ("bigint", false),
    ("int8", false),
    ("numeric", true),
    ("decimal", true),
    ("real", false),
    ("float4", false),
    ("double precision", false),
    ("float8", false),
    ("date", false),
    ("time", true),
    ("time with time zone", true),
    ("time without time zone", true),
    ("timetz", true),
    ("timestamp", true),
    ("timestamp with time zone", true),
    ("timestamp without time zone", true),
    ("timestamptz", true),
    ("interval", true),
    ("uuid", false),
    ("jsonb", false),
    ("bytea", false),
];

/// Reads a type of the closed list that starts at `i` in `toks`: the name, a list of numbers, and the array marks. It
/// gives the index after the type. `None` when no type of the list starts there.
fn closed_type(toks: &[&Tk], mut i: usize) -> Option<usize> {
    let word = |i: usize| match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Word(w)) => Some(w.to_ascii_lowercase()),
        _ => None,
    };
    let sym = |i: usize, c: char| matches!(toks.get(i).map(|t| &t.tok), Some(Tok::Sym(s)) if *s == c);
    let mut name = word(i)?;
    i += 1;
    let mut args = false;
    loop {
        if let Some(w) = word(i).filter(|w| TYPE_WORDS.contains(&w.as_str())) {
            name.push(' ');
            name.push_str(&w);
            i += 1;
        } else if sym(i, '(') {
            // A list of numbers: a length, or a precision and a scale.
            let mut j = i + 1;
            while matches!(toks.get(j).map(|t| &t.tok), Some(Tok::Num | Tok::Sym(','))) {
                j += 1;
            }
            if !sym(j, ')') {
                return None;
            }
            args = true;
            i = j + 1;
        } else if sym(i, '[') {
            let mut j = i + 1;
            if matches!(toks.get(j).map(|t| &t.tok), Some(Tok::Num)) {
                j += 1;
            }
            if !sym(j, ']') {
                return None;
            }
            i = j + 1;
        } else {
            break;
        }
    }
    let (_, allows_args) = CLOSED_TYPES.iter().find(|(n, _)| *n == name)?;
    (*allows_args || !args).then_some(i)
}

/// Reads a constant default that starts at `i` in `toks`: a number with an optional sign, a string, `NULL`, `TRUE` or
/// `FALSE`, a typed literal (`date '2020-01-01'`), `CAST(literal AS type)`, and each of these followed by casts
/// `::type`. Each type is a type of the closed list. It gives the index after the default and whether the default is the
/// plain `NULL`.
fn constant_default(toks: &[&Tk], mut i: usize) -> Option<(usize, bool)> {
    let word = |i: usize| match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Word(w)) => Some(w.as_str()),
        _ => None,
    };
    let sym = |i: usize, c: char| matches!(toks.get(i).map(|t| &t.tok), Some(Tok::Sym(s)) if *s == c);
    let kind = |i: usize| toks.get(i).map(|t| &t.tok);
    let mut plain_null = false;
    if sym(i, '+') || sym(i, '-') {
        i += 1;
        if !matches!(kind(i), Some(Tok::Num)) {
            return None;
        }
        i += 1;
    } else if matches!(kind(i), Some(Tok::Num | Tok::Str)) {
        i += 1;
    } else {
        let w = word(i)?;
        if w.eq_ignore_ascii_case("null") {
            plain_null = true;
            i += 1;
        } else if w.eq_ignore_ascii_case("true") || w.eq_ignore_ascii_case("false") {
            i += 1;
        } else if w.eq_ignore_ascii_case("cast") && sym(i + 1, '(') {
            let literal = i + 2;
            if !matches!(kind(literal), Some(Tok::Num | Tok::Str))
                || !word(literal + 1).is_some_and(|a| a.eq_ignore_ascii_case("as"))
            {
                return None;
            }
            let end = closed_type(toks, literal + 2)?;
            if !sym(end, ')') {
                return None;
            }
            i = end + 1;
        } else {
            // A typed literal: a type of the list and a string.
            let end = closed_type(toks, i).filter(|end| matches!(kind(*end), Some(Tok::Str)))?;
            i = end + 1;
        }
    }
    while sym(i, ':') && sym(i + 1, ':') {
        i = closed_type(toks, i + 2)?;
        plain_null = false;
    }
    Some((i, plain_null))
}

/// The checks of one action `ADD [COLUMN] ...` of an ALTER TABLE. It gives the reason of a refusal.
fn check_add_column(a: &[&Tk]) -> Option<&'static str> {
    let word = |k: usize, w: &str| matches!(a.get(k).map(|t| &t.tok), Some(Tok::Word(x)) if x.eq_ignore_ascii_case(w));
    let has_word = |w: &str| (0..a.len()).any(|k| word(k, w));
    let has = |seq: &[&str]| (0..a.len()).any(|k| seq.iter().enumerate().all(|(j, w)| word(k + j, w)));
    let column = word(1, "COLUMN");
    if !column && ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN", "EXCLUDE"].iter().any(|w| word(1, w)) {
        return Some("ADD of a constraint is not allowed");
    }
    for w in ["CONSTRAINT", "CHECK"] {
        if has_word(w) {
            return Some("a new column cannot have a CHECK or a named constraint");
        }
    }
    if has_word("REFERENCES") {
        return Some("a new column cannot have a REFERENCES");
    }
    if has(&["PRIMARY", "KEY"]) || has_word("UNIQUE") {
        return Some("a new column cannot have a key or a unique constraint");
    }
    if has_word("GENERATED") || has_word("IDENTITY") {
        return Some("a new column cannot have a generated value or an identity");
    }
    if SERIAL_TYPES.iter().any(|t| has_word(t)) {
        return Some("a new column cannot have a serial type");
    }
    // The name, then the type, then only the options of the list.
    let mut i = 1;
    if column {
        i += 1;
    }
    if has(&["IF", "NOT", "EXISTS"]) && word(i, "IF") {
        i += 3;
    }
    i += 1;
    let Some(mut i) = closed_type(a, i) else {
        return Some("the type of a new column must be a built-in type of the closed list");
    };
    let (mut not_null, mut has_default, mut plain_null) = (false, false, false);
    while i < a.len() {
        if word(i, "NOT") && word(i + 1, "NULL") {
            not_null = true;
            i += 2;
        } else if word(i, "NULL") {
            i += 1;
        } else if word(i, "COLLATE") {
            let dotted = matches!(a.get(i + 2).map(|t| &t.tok), Some(Tok::Sym('.')));
            i += if dotted { 4 } else { 2 };
        } else if word(i, "DEFAULT") && !has_default {
            let Some((end, null)) = constant_default(a, i + 1) else {
                return Some("the default of a new column must be a constant");
            };
            (has_default, plain_null, i) = (true, null, end);
        } else if has_default {
            return Some("the default of a new column must be a constant");
        } else {
            return Some("a new column can have only NOT NULL, NULL, COLLATE and a constant DEFAULT after its type");
        }
    }
    if not_null && !has_default {
        return Some("a NOT NULL column needs a DEFAULT");
    }
    if not_null && plain_null {
        return Some("a NOT NULL column cannot have the default NULL");
    }
    None
}

/// The one step that the expand-only lint treats by a closed list of statements: step 6 changes the keys of two tables
/// and drops one table (26.3b rule 6, 26.5 rule 3, D191, D196).
pub(super) const EXCEPTION_STEP: i32 = 6;

/// The tables that step 6 may change.
const STEP_6_TABLES: &[&str] = &["hune_alert_incident_channels", "hune_alert_outbox"];
/// The one table that step 6 may drop.
const STEP_6_DROPPED: &str = "hune_alert_channel_targets";

/// The list of the statements of step 6 (26.5 rule 3). Each other statement is refused:
///
/// - `DROP TABLE public.hune_alert_channel_targets`, and no other drop of a table;
/// - `ALTER TABLE public.<table>` with `ADD COLUMN` (the rules of a new column apply), `DROP CONSTRAINT <name>` or
///   `ADD CONSTRAINT <name> PRIMARY KEY | UNIQUE | CHECK | FOREIGN KEY`, with `<table>` in [`STEP_6_TABLES`];
/// - a `REFERENCES` only to a table of [`STEP_6_TABLES`].
fn lint_step_6(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    for st in statements(sql) {
        let mut bad = |why: &str| out.push(format!("step {EXCEPTION_STEP}: {why}: {}", st.text()));
        let public_name = |i: usize| -> Option<&str> {
            let is_public = matches!(st.name_at(i), Some((n, q)) if (q && n == "public") || (!q && n.eq_ignore_ascii_case("public")));
            if is_public && st.sym(i + 1, '.') { st.name_at(i + 2).map(|n| n.0) } else { None }
        };
        if st.kw(0, "DROP") && st.kw(1, "TABLE") {
            if public_name(2) != Some(STEP_6_DROPPED) || st.toks.len() != 5 {
                bad("step 6 may drop only the table hune_alert_channel_targets, with no other word");
            }
            continue;
        }
        if !(st.kw(0, "ALTER") && st.kw(1, "TABLE")) {
            bad("the statement is not in the list of step 6");
            continue;
        }
        if !public_name(2).is_some_and(|t| STEP_6_TABLES.contains(&t)) {
            bad("step 6 may change only the tables hune_alert_incident_channels and hune_alert_outbox");
            continue;
        }
        let rest = &st.toks[5.min(st.toks.len())..];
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
        for a in &actions {
            if word(a, 0, "ADD") && word(a, 1, "COLUMN") {
                if let Some(why) = check_add_column(a) {
                    bad(why);
                }
            } else if word(a, 0, "ADD") && word(a, 1, "CONSTRAINT") {
                let kind_ok = (word(a, 3, "PRIMARY") && word(a, 4, "KEY"))
                    || word(a, 3, "UNIQUE")
                    || word(a, 3, "CHECK")
                    || (word(a, 3, "FOREIGN") && word(a, 4, "KEY"));
                if !kind_ok {
                    bad("step 6 may add only a PRIMARY KEY, a UNIQUE, a CHECK or a FOREIGN KEY constraint");
                }
                if (0..a.len()).any(|k| word(a, k, "NOT") && word(a, k + 1, "VALID")) {
                    bad("step 6 adds a constraint that is valid at once");
                }
                for k in 0..a.len() {
                    if word(a, k, "REFERENCES") {
                        let is_public = matches!(a.get(k + 1).map(|t| &t.tok), Some(Tok::Word(x)) if x.eq_ignore_ascii_case("public"))
                            && matches!(a.get(k + 2).map(|t| &t.tok), Some(Tok::Sym('.')));
                        let target = match a.get(k + 3).map(|t| &t.tok) {
                            Some(Tok::Word(x)) | Some(Tok::Quoted(x)) if is_public => Some(x.as_str()),
                            _ => None,
                        };
                        if !target.is_some_and(|t| STEP_6_TABLES.contains(&t)) {
                            bad("a REFERENCES of step 6 names a table of step 6 with the schema public");
                        }
                    }
                }
            } else if word(a, 0, "DROP") && word(a, 1, "CONSTRAINT") && a.len() == 3 {
                // `DROP CONSTRAINT <name>`: no IF EXISTS, no CASCADE.
            } else {
                bad("step 6 may hold only ADD COLUMN, ADD CONSTRAINT and DROP CONSTRAINT in ALTER TABLE");
            }
        }
        let other: std::collections::BTreeSet<String> =
            public_names(&st).into_iter().filter(|n| !STEP_6_TABLES.contains(&n.as_str())).collect();
        if !other.is_empty() {
            bad("the statement names a table that step 6 does not change");
        }
    }
    out
}

/// The expand-only lint of the step `step`: CREATE TABLE, ALTER TABLE ... ADD COLUMN, CREATE INDEX on a table that
/// the same step creates, and CREATE FUNCTION (not OR REPLACE). A new column is nullable, or NOT NULL with a constant
/// DEFAULT, and has no CHECK, no constraint, no REFERENCES, no key, no serial type and no identity. A new table has no
/// INHERITS, no PARTITION OF, no serial or identity column, and no REFERENCES to a table that the step does not
/// create. A statement names at most one table that the step does not create. Step 6 is the one exception: it has its
/// own list of statements ([`EXCEPTION_STEP`]).
pub(super) fn lint_expand_only(step: i32, sql: &str) -> Vec<String> {
    if step == EXCEPTION_STEP {
        return lint_step_6(sql);
    }
    let mut out = Vec::new();
    let mut created: Vec<String> = Vec::new();
    for st in statements(sql) {
        let mut bad = |why: &str| out.push(format!("step {step}: {why}: {}", st.text()));
        let has_word = |w: &str| (0..st.toks.len()).any(|i| st.kw(i, w));
        let temp: &[&[&str]] = &[&["GLOBAL"], &["LOCAL"], &["TEMPORARY"], &["TEMP"], &["UNLOGGED"]];
        let mut own: Option<String> = None;
        if st.kw(0, "CREATE") && (st.kw(1, "FUNCTION") || st.kw(1, "PROCEDURE")) {
            continue;
        }
        let table_at = skip_words(&st, 1, temp);
        if st.kw(0, "CREATE") && st.kw(table_at, "TABLE") {
            let at = skip_words(&st, table_at + 1, &[&["IF", "NOT", "EXISTS"]]);
            let name = if st.sym(at + 1, '.') { st.name_at(at + 2).map(|n| n.0.to_owned()) } else { None };
            if table_at > 1 {
                bad("a new table must be a plain table: no UNLOGGED, TEMPORARY, GLOBAL or LOCAL");
            }
            if has_word("INHERITS") {
                bad("a new table cannot inherit from a table");
            }
            let mut depth = 0i32;
            for (k, t) in st.toks.iter().enumerate().skip(at) {
                match t.tok {
                    Tok::Sym('(') => depth += 1,
                    Tok::Sym(')') => depth -= 1,
                    _ => {}
                }
                if depth == 0 && st.kw(k, "AS") {
                    bad("CREATE TABLE AS is not allowed: a step names each column");
                    break;
                }
            }
            if (0..st.toks.len()).any(|k| st.kw(k, "PARTITION") && st.kw(k + 1, "BY")) {
                bad("a new table cannot be partitioned");
            }
            if (1..st.toks.len()).any(|k| st.kw(k, "LIKE") && (st.sym(k - 1, '(') || st.sym(k - 1, ','))) {
                bad("a new table cannot copy another table with LIKE");
            }
            if (0..st.toks.len()).any(|k| st.kw(k, "PARTITION") && st.kw(k + 1, "OF")) {
                bad("a new table cannot be a partition");
            }
            if has_word("IDENTITY")
                || (0..st.toks.len()).any(|k| {
                    st.kw(k, "GENERATED") && st.kw(k + 1, "ALWAYS") && st.kw(k + 2, "AS") && st.kw(k + 3, "IDENTITY")
                })
            {
                bad("a new table cannot have an identity column");
            }
            if SERIAL_TYPES.iter().any(|t| has_word(t)) {
                bad("a new table cannot have a serial column");
            }
            for k in 0..st.toks.len() {
                if st.kw(k, "REFERENCES") {
                    let target = if st.sym(k + 2, '.') { st.name_at(k + 3).map(|n| n.0.to_owned()) } else { None };
                    let ok = target.as_ref().is_some_and(|t| created.contains(t) || Some(t) == name.as_ref());
                    if !ok {
                        bad("a new table can reference only a table that the same step creates");
                    }
                }
            }
            own = name;
        } else if st.kw(0, "CREATE") && st.kw(1, "INDEX") {
            let Some(on) = (2..st.toks.len()).find(|k| st.kw(*k, "ON")) else {
                bad("the index has no table");
                continue;
            };
            let at = skip_words(&st, on + 1, &[&["ONLY"]]);
            let table = if st.sym(at + 1, '.') { st.name_at(at + 2).map(|n| n.0.to_owned()) } else { None };
            if !table.as_ref().is_some_and(|t| created.contains(t)) {
                bad("CREATE INDEX is allowed only on a table that the same step creates");
            }
        } else if st.kw(0, "ALTER") && st.kw(1, "TABLE") {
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
            for a in &actions {
                let adds = matches!(a.first().map(|t| &t.tok), Some(Tok::Word(x)) if x.eq_ignore_ascii_case("ADD"));
                if !adds {
                    bad("only ADD COLUMN is allowed in ALTER TABLE");
                    break;
                }
                if let Some(why) = check_add_column(a) {
                    bad(why);
                    break;
                }
            }
        } else {
            bad("the statement is not allowed in an expand-only step");
            continue;
        }
        let existing: std::collections::BTreeSet<String> =
            public_names(&st).into_iter().filter(|n| !created.contains(n) && Some(n) != own.as_ref()).collect();
        if existing.len() > 1 {
            bad("the statement names two tables that the step does not create");
        }
        if let Some(n) = own {
            created.push(n);
        }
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
    fn the_steps_from_4_pass_the_expand_only_lint() {
        for (n, sql) in STEP_SQL.iter().filter(|s| s.0 >= EXPAND_ONLY_FROM) {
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
            ("SET statement_timeout = 1", "the statement SET"),
            ("SET LOCAL statement_timeout = 0", "the statement SET"),
            ("SET LOCAL ROLE r", "the statement SET"),
            ("SET LOCAL search_path = public", "the statement SET"),
            ("DO $$ BEGIN EXECUTE 'CREATE ROLE x'; END $$", "the statement DO"),
            ("DO $$ BEGIN EXECUTE 'CREATE EXTENSION hstore'; END $$", "the statement DO"),
            ("CALL public.p()", "the statement CALL"),
            ("SELECT pg_catalog.set_config('search_path', 'public', false)", "the statement SELECT"),
            ("SELECT 1", "the statement SELECT"),
            (
                "WITH x AS (SELECT pg_catalog.set_config('role', 'x', false)) INSERT INTO public.a SELECT 1",
                "the statement WITH",
            ),
        ];
        for (sql, needle) in cases {
            let v = lint_transactional("t", sql);
            assert!(has(&v, needle), "{sql:?} must fail with {needle:?}: {v:?}");
        }
        // A word that only looks like a refused statement is allowed: the first word decides.
        assert!(lint_transactional("t", "INSERT INTO public.a SELECT 1").is_empty());
        assert!(
            lint_transactional(
                "t",
                "CREATE TABLE public.a (x int DEFAULT 1); ALTER TABLE public.a SET (fillfactor = 70)"
            )
            .is_empty()
        );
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

    /// Step 3 is the one step that the lint does not cover: it adds the column `min_reader` with a CHECK to the
    /// table of one row.
    #[test]
    fn the_first_covered_step_is_the_first_after_the_window_step() {
        assert_eq!(EXPAND_ONLY_FROM, 4);
        assert!(STEP_SQL.iter().any(|s| s.0 == 3), "the window step exists");
        assert!(
            !lint_expand_only(3, STEP_SQL.iter().find(|s| s.0 == 3).unwrap().1).is_empty(),
            "the lint would refuse it"
        );
    }

    #[test]
    fn the_expand_only_lint_allows_the_expand_forms() {
        let ok = [
            "CREATE TABLE public.t (id integer PRIMARY KEY)",
            "CREATE TABLE public.t (id integer PRIMARY KEY, name text NOT NULL DEFAULT 'x', n bigint CHECK (n > 0))",
            "CREATE TABLE public.t (id integer PRIMARY KEY); CREATE TABLE public.u (t integer REFERENCES public.t (id))",
            "CREATE TABLE public.t (id integer PRIMARY KEY REFERENCES public.t (id))",
            "CREATE TABLE public.t (id integer); CREATE INDEX t_id ON public.t (id)",
            "ALTER TABLE public.t ADD COLUMN a integer",
            "ALTER TABLE public.t ADD COLUMN a integer NOT NULL DEFAULT 0",
            "ALTER TABLE public.t ADD COLUMN a integer NOT NULL DEFAULT -1",
            "ALTER TABLE public.t ADD COLUMN a text NOT NULL DEFAULT 'x'::text",
            "ALTER TABLE public.t ADD COLUMN a text DEFAULT CAST('x' AS text)",
            "ALTER TABLE public.t ADD COLUMN a numeric(10, 2) NOT NULL DEFAULT 0.5::numeric(10, 2)",
            "ALTER TABLE public.t ADD COLUMN a boolean NOT NULL DEFAULT false",
            "ALTER TABLE public.t ADD COLUMN a text[] DEFAULT '{}'::text[]",
            "ALTER TABLE public.t ADD COLUMN a timestamptz DEFAULT timestamptz '2020-01-01 00:00:00+00'",
            "ALTER TABLE public.t ADD COLUMN a integer DEFAULT NULL",
            "ALTER TABLE public.t ADD COLUMN a integer, ADD COLUMN b text",
            "ALTER TABLE ONLY public.t ADD a text",
            "ALTER TABLE public.t ADD COLUMN IF NOT EXISTS a text COLLATE \"C\"",
            "CREATE FUNCTION public.f() RETURNS int LANGUAGE sql AS 'SELECT 1'",
        ];
        for sql in ok {
            assert_eq!(lint_expand_only(4, sql), Vec::<String>::new(), "{sql:?}");
        }
    }

    /// AL-T46: step 6 holds only the statements of its list, with the one `DROP TABLE` of
    /// `hune_alert_channel_targets` (26.5 rule 3). A later step is again under the expand-only rules.
    #[test]
    fn al_t46_step_6_has_a_closed_list_of_statements() {
        let step6 = STEP_SQL.iter().find(|s| s.0 == EXCEPTION_STEP).expect("step 6").1;
        assert_eq!(lint_expand_only(EXCEPTION_STEP, step6), Vec::<String>::new());
        assert_eq!(lint_transactional("step-6", step6), Vec::<String>::new());
        let bad = [
            (
                step6.replace("DROP TABLE public.hune_alert_channel_targets", "DROP TABLE public.hune_alert_runs"),
                "may drop only",
            ),
            (format!("{step6}\nDROP TABLE public.hune_alert_runs;"), "may drop only"),
            (format!("{step6}\nCREATE UNIQUE INDEX i ON public.hune_alert_outbox (id);"), "not in the list"),
            (format!("{step6}\nCREATE INDEX i ON public.hune_alert_outbox (id);"), "not in the list"),
            (format!("{step6}\nALTER TABLE public.hune_alert_runs ADD COLUMN x integer;"), "may change only"),
            (format!("{step6}\nALTER TABLE public.hune_alert_outbox DROP COLUMN seq;"), "may hold only"),
            (format!("{step6}\nALTER TABLE public.hune_alert_outbox ALTER COLUMN seq TYPE bigint;"), "may hold only"),
            (format!("{step6}\nALTER TABLE public.hune_alert_outbox DROP CONSTRAINT IF EXISTS c;"), "may hold only"),
            (
                format!(
                    "{step6}\nALTER TABLE public.hune_alert_outbox ADD CONSTRAINT c FOREIGN KEY (id) REFERENCES public.hune_alerts (uid);"
                ),
                "names a table of step 6",
            ),
            (
                format!("{step6}\nALTER TABLE public.hune_alert_outbox ADD CONSTRAINT c CHECK (seq > 0) NOT VALID;"),
                "valid at once",
            ),
            (format!("{step6}\nALTER TABLE public.hune_alert_outbox ADD COLUMN x integer CHECK (x > 0);"), "CHECK"),
            (format!("{step6}\nUPDATE public.hune_alert_outbox SET seq = 0;"), "not in the list"),
            (format!("{step6}\nTRUNCATE public.hune_alert_outbox;"), "not in the list"),
            (format!("{step6}\nCREATE TABLE public.hune_x (id integer);"), "not in the list"),
            (format!("{step6}\nALTER TABLE hune_alert_outbox ADD COLUMN x integer;"), "may change only"),
        ];
        for (sql, why) in &bad {
            let v = lint_expand_only(EXCEPTION_STEP, sql);
            assert!(has(&v, why), "{why:?} in {v:?} for {sql:?}");
        }
        // A step 7 with DROP CONSTRAINT or DROP TABLE is under the expand-only rules.
        for sql in [
            "ALTER TABLE public.hune_alert_outbox DROP CONSTRAINT hune_alert_outbox_pkey",
            "DROP TABLE public.hune_alert_channel_targets",
            "ALTER TABLE public.hune_alert_outbox ADD CONSTRAINT c CHECK (seq > 0)",
        ] {
            assert!(!lint_expand_only(7, sql).is_empty(), "{sql:?} must fail in step 7");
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

    /// Each form below changes an existing table in a way that blocks the writers, that rewrites the table, that adds
    /// a trigger to it, or that an old binary cannot follow.
    #[test]
    fn the_expand_only_lint_refuses_each_hole() {
        let cases = [
            ("CREATE INDEX i ON public.hune_versions (saved_at)", "only on a table that the same step creates"),
            ("ALTER TABLE public.hune_versions ADD COLUMN r float8 DEFAULT random()", "must be a constant"),
            ("ALTER TABLE public.hune_versions ADD COLUMN c integer CHECK (c > 0)", "CHECK"),
            (
                "CREATE TABLE public.hune_tags (uid text REFERENCES public.hune_dashboards (uid))",
                "reference only a table that the same step creates",
            ),
            ("CREATE TABLE public.hune_v2 () INHERITS (public.hune_versions)", "inherit"),
            ("ALTER TABLE public.hune_versions ADD COLUMN x integer DEFAULT 0 CHECK (folder_id IS NOT NULL)", "CHECK"),
            ("ALTER TABLE public.hune_versions ADD COLUMN x integer CHECK (coalesce(x,0) > 0)", "CHECK"),
            (
                "ALTER TABLE public.hune_versions ADD COLUMN x integer NOT NULL DEFAULT NULL",
                "cannot have the default NULL",
            ),
            ("ALTER TABLE public.hune_versions ADD COLUMN x integer CONSTRAINT c CHECK (x > 0)", "named constraint"),
            ("CREATE TABLE public.hune_s (id serial)", "serial"),
            (
                "ALTER TABLE public.hune_versions ADD COLUMN t timestamptz DEFAULT clock_timestamp()",
                "must be a constant",
            ),
            ("ALTER TABLE public.hune_versions ADD COLUMN t timestamptz DEFAULT now()", "must be a constant"),
            ("ALTER TABLE public.hune_versions ADD COLUMN t uuid DEFAULT gen_random_uuid()", "must be a constant"),
            ("ALTER TABLE public.hune_versions ADD COLUMN n integer DEFAULT 1 + 1", "must be a constant"),
            ("ALTER TABLE public.hune_versions ADD COLUMN n integer DEFAULT (1)", "must be a constant"),
            ("ALTER TABLE public.hune_versions ADD COLUMN n bigserial", "serial"),
            ("ALTER TABLE public.hune_versions ADD COLUMN n integer GENERATED ALWAYS AS IDENTITY", "generated"),
            ("ALTER TABLE public.hune_versions ADD COLUMN n integer GENERATED ALWAYS AS (1) STORED", "generated"),
            ("CREATE TABLE public.hune_i (id integer GENERATED BY DEFAULT AS IDENTITY)", "identity"),
            ("CREATE TABLE public.hune_p PARTITION OF public.hune_versions DEFAULT", "partition"),
            (
                "CREATE TABLE public.hune_n AS SELECT a.uid FROM public.hune_dashboards a JOIN public.hune_versions b ON true",
                "names two tables",
            ),
        ];
        let missed: Vec<String> = cases
            .iter()
            .filter(|(sql, why)| !has(&lint_expand_only(4, sql), why))
            .map(|(sql, why)| format!("{sql:?} must fail with {why:?}"))
            .collect();
        assert!(missed.is_empty(), "{missed:#?}");
        // Each hole is refused, even after the step creates a table of its own.
        let v = lint_expand_only(
            4,
            "CREATE TABLE public.hune_t (id integer); CREATE INDEX i ON public.hune_versions (saved_at)",
        );
        assert!(has(&v, "only on a table that the same step creates"), "{v:?}");
        // The statement of the text above is the second one, and the first passes.
        assert_eq!(v.len(), 1, "{v:?}");
    }

    /// A new table is a plain logged table with its own columns: no copy of a table, no query result, no partitions and
    /// no UNLOGGED, TEMPORARY, GLOBAL or LOCAL word.
    #[test]
    fn the_expand_only_lint_refuses_the_forms_of_a_new_table_that_copy_or_change_the_kind() {
        let cases = [
            ("CREATE UNLOGGED TABLE public.t (i int)", "plain table"),
            ("CREATE TEMPORARY TABLE public.t (i int)", "plain table"),
            ("CREATE TEMP TABLE public.t (i int)", "plain table"),
            ("CREATE GLOBAL TEMPORARY TABLE public.t (i int)", "plain table"),
            ("CREATE TABLE public.t AS SELECT * FROM public.hune_versions", "CREATE TABLE AS"),
            ("CREATE TABLE public.t (i int) AS SELECT 1", "CREATE TABLE AS"),
            ("CREATE TABLE IF NOT EXISTS public.t AS SELECT 1", "CREATE TABLE AS"),
            ("CREATE TABLE public.t (LIKE public.hune_versions INCLUDING ALL)", "LIKE"),
            ("CREATE TABLE public.t (i int, LIKE public.hune_versions)", "LIKE"),
            ("CREATE TABLE public.t (i int) PARTITION BY RANGE (i)", "partitioned"),
        ];
        for (sql, why) in cases {
            let v = lint_expand_only(4, sql);
            assert!(has(&v, why), "{sql:?} must fail with {why:?}: {v:?}");
        }
        // The words in a name, a string or a CHECK expression are not these forms.
        for sql in [
            "CREATE TABLE public.t (i int, name text CHECK (name LIKE 'a%'))",
            "CREATE TABLE public.t (i int GENERATED ALWAYS AS (i + 1) STORED)",
            "CREATE TABLE public.t (\"as\" text DEFAULT 'AS SELECT PARTITION BY LIKE')",
        ] {
            assert_eq!(lint_expand_only(4, sql), Vec::<String>::new(), "{sql:?}");
        }
    }

    /// A new column has a type of the closed list of built-in types, with its length, precision and array marks. It has
    /// no schema in the type, no quoted type and no type from `information_schema`, and nothing after the type but
    /// NOT NULL, NULL, COLLATE and a constant DEFAULT.
    #[test]
    fn the_expand_only_lint_checks_the_type_and_the_options_of_a_new_column() {
        let ok = [
            "text",
            "text[]",
            "text[][]",
            "varchar(20)",
            "varchar",
            "character varying(20)",
            "boolean",
            "smallint",
            "integer",
            "bigint",
            "numeric(10, 2)",
            "numeric",
            "real",
            "double precision",
            "double precision[]",
            "date",
            "time",
            "time with time zone",
            "timestamp",
            "timestamp(3) with time zone",
            "timestamp without time zone",
            "timestamptz",
            "interval",
            "uuid",
            "uuid[]",
            "jsonb",
            "bytea",
            "INTEGER",
            "integer NOT NULL DEFAULT 0",
            "integer DEFAULT 0 NOT NULL",
            "text COLLATE \"C\"",
            "text DEFAULT 'a' COLLATE \"C\"",
            "text COLLATE pg_catalog.\"C\" NULL",
        ];
        for ty in ok {
            let sql = format!("ALTER TABLE public.t ADD COLUMN x {ty}");
            assert_eq!(lint_expand_only(4, &sql), Vec::<String>::new(), "{sql:?}");
        }
        let bad = [
            ("information_schema.cardinal_number DEFAULT 0", "closed list"),
            ("public.mytype", "closed list"),
            ("pg_catalog.text", "closed list"),
            ("mytype", "closed list"),
            ("\"text\"", "closed list"),
            ("hstore", "closed list"),
            ("citext", "closed list"),
            ("oid", "closed list"),
            ("regclass", "closed list"),
            ("char(3)", "closed list"),
            ("text(5)", "closed list"),
            ("point", "closed list"),
            ("integer[", "closed list"),
            ("boolean DEFAULT true AND current_timestamp IS NOT NULL", "constant"),
            ("integer DEFAULT 0 + 1", "constant"),
            ("integer DEFAULT 0 DEFAULT 1", "DEFAULT"),
            ("integer STORAGE EXTERNAL", "only NOT NULL"),
            ("text COMPRESSION lz4", "only NOT NULL"),
            ("integer DEFAULT 0 GENERATED ALWAYS AS (1) STORED", "generated"),
            ("integer NOT NULL", "needs a DEFAULT"),
            ("text DEFAULT public.hune_secret()", "constant"),
            ("text DEFAULT 'a'::public.mytype", "constant"),
            ("text DEFAULT CAST('a' AS public.mytype)", "constant"),
            ("text DEFAULT mytype 'a'", "constant"),
            ("text DEFAULT 'a' COLLATE \"C\" COLLATE \"C\" WITH", "constant"),
        ];
        for (ty, why) in bad {
            let sql = format!("ALTER TABLE public.t ADD COLUMN x {ty}");
            let v = lint_expand_only(4, &sql);
            assert!(has(&v, why), "{sql:?} must fail with {why:?}: {v:?}");
        }
        // The options and the types follow the same rules without the word COLUMN and with IF NOT EXISTS.
        assert!(!lint_expand_only(4, "ALTER TABLE ONLY public.t ADD x hstore").is_empty());
        assert!(!lint_expand_only(4, "ALTER TABLE IF EXISTS public.t ADD COLUMN IF NOT EXISTS x hstore").is_empty());
        assert!(lint_expand_only(4, "ALTER TABLE IF EXISTS public.t ADD COLUMN IF NOT EXISTS x text").is_empty());
    }
}

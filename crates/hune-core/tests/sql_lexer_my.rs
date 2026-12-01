// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the MySQL lexer (7.61): the vectors, the rules one by one, the refused forms, the seeded random
//! round trips and the unclosed forms.
//!
//! The vectors are `tests/fixtures/sql-lex-vectors-my.json`. Each vector has the text `sql`, the letters
//! `tokens` in the notation of 7.5 and 7.61, the first lexer fault `error` (or null) and a `note`. The letters
//! are written by hand from the rules of 7.61 and from the measure of 2026-11-30 on MySQL and MariaDB. They are
//! not the output of the lexer. One line of `tests/images.lock` holds the SHA-256 of the file, so a silent edit
//! of a vector fails the test `the_vector_file_is_pinned`.
//!
//! The letters are: `_` blank, `L` line comment, `B` and `b` a closed and an open block comment, `W` word, `Q` and
//! `q` a closed and an open quoted name, `S` and `s` a closed and an open string, `X` and `x` a closed and an
//! open prefixed string, `N` number, `P` punctuation, and `!` a refused form.
//!
//! Run one seed again: `HUNE_TEST_SEED=4242 cargo test -p hune-core --locked sql_lexer_my`.
//! The variables `HUNE_TEST_SEEDS` and `HUNE_TEST_CASES` set a longer run.

use hune_core::sql::lexer::token_fault;
use hune_core::sql::{Dialect, LexErrorKind, Token, TokenKind, lex_all, lex_all_for, lex_for};
use serde_json::Value;
use sha2::{Digest, Sha256};

const VECTORS: &str = include_str!("../../../tests/fixtures/sql-lex-vectors-my.json");
const LOCK: &str = include_str!("../../../tests/images.lock");

fn my(src: &str) -> Vec<Token> {
    lex_all_for(Dialect::MySql, src)
}

/// The letters of 7.5 and 7.61 for a token.
fn letter(t: &Token) -> char {
    let (open, shut) = match t.kind {
        TokenKind::Blank => return '_',
        TokenKind::LineComment => return 'L',
        TokenKind::BlockComment => ('b', 'B'),
        TokenKind::Word => return 'W',
        TokenKind::QuotedName => ('q', 'Q'),
        TokenKind::String => ('s', 'S'),
        TokenKind::PrefixedString => ('x', 'X'),
        TokenKind::Number => return 'N',
        TokenKind::Punct => return 'P',
        TokenKind::ExecutableComment | TokenKind::NulByte | TokenKind::IncompleteExponent => return '!',
        other => panic!("the mysql lexer never makes {other:?}"),
    };
    if t.closed { shut } else { open }
}

fn letters(src: &str) -> String {
    my(src).iter().map(letter).collect()
}

fn assert_cover(src: &str, tokens: &[Token]) {
    let mut at = 0;
    for t in tokens {
        assert_eq!(t.start, at, "gap in {src:?}");
        assert!(t.end > t.start, "empty token in {src:?}");
        assert!(src.is_char_boundary(t.start) && src.is_char_boundary(t.end), "split character in {src:?}");
        assert!(!t.text(src).contains('\0') || t.kind == TokenKind::NulByte, "a NUL byte inside a token of {src:?}");
        at = t.end;
    }
    assert_eq!(at, src.len(), "the tokens do not reach the end of {src:?}");
    let joined: String = tokens.iter().map(|t| t.text(src)).collect();
    assert_eq!(joined, src);
}

fn error_name(kind: Option<LexErrorKind>) -> Option<&'static str> {
    kind.map(|k| match k {
        LexErrorKind::UnknownToken => "UnknownToken",
        LexErrorKind::UnclosedBlockComment => "UnclosedBlockComment",
        LexErrorKind::UnclosedString => "UnclosedString",
        LexErrorKind::UnclosedQuotedName => "UnclosedQuotedName",
        LexErrorKind::UnclosedHeredoc => "UnclosedHeredoc",
        LexErrorKind::ExecutableComment => "ExecutableComment",
        LexErrorKind::NulByte => "NulByte",
        LexErrorKind::IncompleteExponent => "IncompleteExponent",
    })
}

// ---- the vectors ----

#[test]
fn the_vectors_of_7_61() {
    let doc: Value = serde_json::from_str(VECTORS).unwrap();
    let list = doc.as_array().unwrap();
    assert!(list.len() >= 250, "{} vectors", list.len());
    for v in list {
        let sql = v["sql"].as_str().unwrap();
        let want = v["tokens"].as_str().unwrap();
        let note = v["note"].as_str().unwrap();
        let tokens = my(sql);
        assert_cover(sql, &tokens);
        assert_eq!(letters(sql), want, "{sql:?}: {note}");
        let got = lex_for(Dialect::MySql, sql).err().map(|e| e.kind);
        assert_eq!(error_name(got), v["error"].as_str(), "error of {sql:?}: {note}");
        if let Some(e) = lex_for(Dialect::MySql, sql).err() {
            // The position is the start of the first faulty token.
            let first = tokens.iter().find(|t| token_fault(t).is_some()).unwrap();
            assert_eq!(e.position.offset, first.start, "{sql:?}");
        }
    }
}

#[test]
fn the_table_of_7_61() {
    // Each row of the table of 7.61, with the letters of the specification.
    let cases: &[(&str, &str)] = &[
        ("SELECT 1", "W_N"),
        ("'a\\'b'", "S"),
        ("'a''b'", "S"),
        ("\"a\"\"b\"", "S"),
        ("1 # x", "N_L"),
        ("1--1", "NPPN"),
        ("1--\tx", "NL"),
        ("1--\u{a0}", "NPPW"),
        ("1 -- x", "N_L"),
        ("1e-- x", "NL"),
        ("`a``b`", "Q"),
        ("`a\\`", "Q"),
        ("X'4F'", "X"),
        ("_utf8mb4'a'", "WS"),
        ("a$b", "W"),
        ("@x", "PW"),
        ("/* a */", "B"),
        ("/* a /* b */", "B"),
        ("/*! 1 */", "!"),
        ("/*+ BKA(t) */", "!"),
        ("1\u{a0}2", "NW"),
        ("'a", "s"),
        ("1.0for", "NW"),
        ("1e5x", "NW"),
        ("1.5e-- x", "!P_W"),
        ("0x1g", "N"),
    ];
    for (src, want) in cases {
        assert_eq!(&letters(src), want, "{src:?}");
    }
}

#[test]
fn the_vector_file_is_pinned() {
    let line = LOCK
        .lines()
        .find(|l| l.starts_with("sql-lex-vectors-my "))
        .expect("images.lock has no line sql-lex-vectors-my");
    let want = line.split("@sha256:").nth(1).and_then(|r| r.split_whitespace().next()).expect("no SHA-256");
    let got: String = Sha256::digest(VECTORS.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(want, got, "tests/fixtures/sql-lex-vectors-my.json changed: update its line in tests/images.lock");
}

// ---- the rules, one by one ----

fn kinds(src: &str) -> Vec<(TokenKind, bool)> {
    my(src).iter().map(|t| (t.kind, t.closed)).collect()
}

#[test]
fn token_kinds_of_the_dialect() {
    assert_eq!(kinds("'a'"), [(TokenKind::String, true)]);
    assert_eq!(kinds("\"a\""), [(TokenKind::String, true)]);
    assert_eq!(kinds("\"a"), [(TokenKind::String, false)]);
    for s in ["B'1'", "b'1'", "X'1'", "x'1'", "N'a'", "n'a'"] {
        assert_eq!(kinds(s), [(TokenKind::PrefixedString, true)], "{s}");
    }
    assert_eq!(kinds("x'a"), [(TokenKind::PrefixedString, false)]);
    // The prefix is part of the token: the token starts at the prefix letter.
    let t = my("x X'a'");
    assert_eq!((t[2].kind, t[2].start, t[2].end), (TokenKind::PrefixedString, 2, 6));
    assert_eq!(kinds("`a`"), [(TokenKind::QuotedName, true)]);
    assert_eq!(kinds("/*!x*/"), [(TokenKind::ExecutableComment, true)]);
    assert_eq!(kinds("/*!x"), [(TokenKind::ExecutableComment, false)]);
    assert_eq!(kinds("\0"), [(TokenKind::NulByte, true)]);
    // No token of another dialect.
    for s in ["$$a$$", "$1", "E'a'", "a#b", "a+b", "U&'a'", "a<-b"] {
        for t in my(s) {
            assert!(
                !matches!(
                    t.kind,
                    TokenKind::Heredoc
                        | TokenKind::EString
                        | TokenKind::Operator
                        | TokenKind::Parameter
                        | TokenKind::Unknown
                ),
                "{s:?}"
            );
        }
    }
}

#[test]
fn the_other_dialects_do_not_change() {
    // The same texts give the old answers with the lexers of 7.5 and 7.20. The new kinds never occur.
    let ch = |s: &str| -> Vec<TokenKind> { lex_all(s).iter().map(|t| t.kind).collect() };
    assert_eq!(ch("1--1"), [TokenKind::Number, TokenKind::LineComment]);
    assert_eq!(ch("/*! a */"), [TokenKind::BlockComment]);
    assert_eq!(ch("`a\\`b`"), [TokenKind::QuotedName]);
    assert_eq!(ch("a\0b"), [TokenKind::Word, TokenKind::Punct, TokenKind::Word]);
    assert!(lex_for(Dialect::ClickHouse, "/*! a */").is_ok());
    assert!(lex_for(Dialect::Postgres, "/*+ a */").is_ok());
    assert!(lex_for(Dialect::Postgres, "a\0b").is_ok());
    for s in ["/*! a */", "/*+ a */", "a\0b", "1--1", "'a\\'b'", "\"a\\\"b\"", "x'41'", "1.5e-- x", "1.e"] {
        for dialect in [Dialect::ClickHouse, Dialect::Postgres] {
            for t in lex_all_for(dialect, s) {
                assert!(
                    !matches!(
                        t.kind,
                        TokenKind::ExecutableComment | TokenKind::NulByte | TokenKind::IncompleteExponent
                    ),
                    "{dialect:?} {s:?}"
                );
            }
        }
    }
}

#[test]
fn the_line_comment_dash_rule_for_each_byte() {
    // `--` starts a comment before 0x01 to 0x20, before 0x7F and at the end of the text. The expected
    // answer comes from the rule of 7.61, not from the lexer.
    for b in 1u8..=0x7F {
        let src = format!("1--{}x", b as char);
        let comment = (1..=0x20).contains(&b) || b == 0x7F;
        if comment {
            // The comment goes to the end of the text, but an LF ends it.
            let want = if b == b'\n' { "NL_W" } else { "NL" };
            assert_eq!(letters(&src), want, "byte 0x{b:02X}");
        } else {
            assert!(letters(&src).starts_with("NPP"), "byte 0x{b:02X}: {}", letters(&src));
        }
    }
    // A byte from 0x80 never starts a comment.
    for c in ['\u{80}', '\u{a0}', '\u{e9}', '\u{3000}', '\u{1f600}'] {
        assert_eq!(letters(&format!("1--{c}")), "NPPW", "U+{:04X}", c as u32);
    }
    assert_eq!(letters("1--"), "NL");
    assert_eq!(letters("--"), "L");
    // A line comment ends before an LF only.
    for end in ["\r", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}"] {
        assert_eq!(letters(&format!("1 -- x{end}2")), "N_L", "{end:?}");
        assert_eq!(letters(&format!("1 # x{end}2")), "N_L", "{end:?}");
    }
    assert_eq!(letters("1 -- x\n2"), "N_L_N");
}

#[test]
fn the_sign_of_a_number_needs_a_digit() {
    // The injection of 7.61: a lexer that read the `-` into `1e-` would see a string where MySQL sees a comment.
    assert_eq!(letters("1e-- x"), "NL");
    assert_eq!(letters("1e+-- x"), "NPL");
    assert_eq!(letters("1e-5"), "N");
    assert_eq!(letters("1e+5"), "N");
    assert_eq!(letters("1e-"), "NP");
    assert_eq!(letters("1e--5"), "NPPN");
    // The multiline form: the line after the comment holds the value, and the text after it opens a string.
    let src = "1e-- '\n$v\n'";
    assert_eq!(letters(src), "NL_W_s");
    assert!(lex_for(Dialect::MySql, src).is_err());
    // A hex number takes no sign, with a digit after it too.
    for s in ["0x1e-5", "0x1e+5", "0X1E-5", "0x1e-- x"] {
        let t = my(s);
        assert_eq!(t[0].text(s), &s[..4], "{s}");
    }
    // The first token of each is the number up to the exponent letter and no more.
    assert_eq!(my("1e-5")[0].text("1e-5"), "1e-5");
    assert_eq!(my("1e-")[0].text("1e-"), "1e");
}

/// The token texts of a text, for the number rules.
fn texts(src: &str) -> Vec<&str> {
    my(src).iter().map(|t| t.text(src)).collect()
}

#[test]
fn a_number_ends_after_a_decimal_part_or_a_complete_exponent() {
    // Measures L7.09, L7.27 and L7.41: the servers end the number there, and the letters after it start a word.
    assert_eq!(texts("1e5x"), ["1e5", "x"]);
    assert_eq!(texts("1.a"), ["1.", "a"]);
    assert_eq!(texts("1e5e"), ["1e5", "e"]);
    // The refused words of 7.65 after a number are words, so the statement check sees them.
    for (src, word) in [
        ("1.0for", "for"),
        (".5for", "for"),
        ("2e0lock", "lock"),
        ("1.0into", "into"),
        ("1.0procedure", "procedure"),
        ("1E+5for", "for"),
        ("1.5e-3for", "for"),
        ("0x1F.5for", "for"),
    ] {
        let t = my(src);
        let last = t.last().unwrap();
        assert_eq!((last.kind, last.text(src)), (TokenKind::Word, word), "{src:?}");
    }
    // A decimal part ends at the next byte that is not a digit: a dot starts a second number.
    assert_eq!(texts("1.5.6"), ["1.5", ".6"]);
    assert_eq!(texts("1..2"), ["1.", ".2"]);
    assert_eq!(texts("1.0_x"), ["1.0", "_x"]);
    assert_eq!(texts("1.0$x"), ["1.0", "$x"]);
    assert_eq!(texts("1e5.5"), ["1e5", ".5"]);
    // Digits and a letter that starts no complete exponent are one name: the servers read `1a`, `1e`, `0x1g` as names.
    for src in ["1a", "1e", "1ex", "1ea", "1ee5", "1_000", "1$x", "0x1g", "0x", "0b", "0b102", "0B10", "0X10", "1x"] {
        assert_eq!(texts(src), [src], "{src:?}");
        assert_eq!(my(src)[0].kind, TokenKind::Number, "{src:?}");
    }
    // A name that starts with a digit ends at a dot or at a sign.
    assert_eq!(texts("1a.5"), ["1a", ".5"]);
    assert_eq!(texts("1ee-5"), ["1ee", "-", "5"]);
    assert_eq!(texts("0b1e-5"), ["0b1e", "-", "5"]);
    // A hex or binary number ends after its digits when no name byte follows them.
    assert_eq!(texts("0x1.5"), ["0x1", ".5"]);
    assert_eq!(texts("0b1.5"), ["0b1", ".5"]);
    assert_eq!(texts("0xAbC+1"), ["0xAbC", "+", "1"]);
}

#[test]
fn a_decimal_with_an_exponent_with_no_digit_is_refused() {
    // Review 3, F1: MySQL drops `1.5e-` and reads the second `-` as code, and MariaDB gives the error 1064. A lexer that
    // read a comment there let the text after it run as code.
    for src in ["1.5e-- 1", ".5e-- 1", "1.e-- 1", "1.5E--\t1", "1.5e--\n1", "SELECT 1.5e-- 1, SLEEP(1)"] {
        let e = lex_for(Dialect::MySql, src).unwrap_err();
        assert_eq!(e.kind, LexErrorKind::IncompleteExponent, "{src:?}");
        assert!(!my(src).iter().any(|t| t.kind == TokenKind::LineComment), "{src:?}");
    }
    // The token holds the `e` and the sign, and no more.
    for (src, first) in [("1.e", "1.e"), ("1.5e+", "1.5e+"), (".5E-x", ".5E-"), ("1.5ex", "1.5e"), ("1.e)", "1.e")] {
        let t = my(src);
        assert_eq!((t[0].kind, t[0].text(src)), (TokenKind::IncompleteExponent, first), "{src:?}");
        assert_cover(src, &t);
    }
    // A complete exponent after a decimal is a number, and an integer with `e` and no digit is a name.
    for src in ["1.5e5", "1.e2", ".5e+2", "1.5E-3"] {
        assert!(lex_for(Dialect::MySql, src).is_ok(), "{src:?}");
    }
    assert_eq!(letters("1e-- 1"), "NL");
    assert!(LexErrorKind::IncompleteExponent.message().contains("exponent"));
}

#[test]
fn a_block_comment_does_not_nest() {
    assert_eq!(letters("/* a /* b */ c */"), "B_W_PP");
    assert_eq!(letters("/* a /* b */ c"), "B_W");
    assert_eq!(letters("/*/"), "b");
    assert_eq!(letters("/*/ */"), "B");
    assert_eq!(letters("/**/"), "B");
    assert_eq!(letters("/* ' \" -- # */"), "B");
    assert_eq!(letters("-- ' \" /*\nx"), "L_W");
    // A block comment mark inside a string or a name is text.
    assert_eq!(letters("'/*' */"), "S_PP");
    assert_eq!(letters("`/*` */"), "Q_PP");
}

#[test]
fn the_refused_forms() {
    let cases: &[(&str, LexErrorKind)] = &[
        ("/*! 1 */", LexErrorKind::ExecutableComment),
        ("/*!50000 x */", LexErrorKind::ExecutableComment),
        ("/*M!100000 x */", LexErrorKind::ExecutableComment),
        ("/*m!100000 x */", LexErrorKind::ExecutableComment),
        ("/*+ BKA(t) */", LexErrorKind::ExecutableComment),
        ("/*+MAX_EXECUTION_TIME(1)*/", LexErrorKind::ExecutableComment),
        ("/*!", LexErrorKind::ExecutableComment),
        ("/*+", LexErrorKind::ExecutableComment),
        ("/*M!", LexErrorKind::ExecutableComment),
        ("SELECT 1 /*! , SLEEP(10) */", LexErrorKind::ExecutableComment),
        ("\0", LexErrorKind::NulByte),
        ("SELECT 1 \0", LexErrorKind::NulByte),
        ("# a\0b", LexErrorKind::NulByte),
        ("1--\0", LexErrorKind::NulByte),
    ];
    for (src, kind) in cases {
        let e = lex_for(Dialect::MySql, src).unwrap_err();
        assert_eq!(e.kind, *kind, "{src:?}");
        assert_cover(src, &my(src));
    }
    // A mark that is not at the start of the comment is text. These texts lex.
    for src in
        ["/* ! */", "/* + */", "/* M! */", "/*M */", "/*m*/", "/**/", "'/*!'", "`/*+`", "# /*!", "-- /*+ x", "/*x!*/"]
    {
        assert!(lex_for(Dialect::MySql, src).is_ok(), "{src:?}");
    }
    // The refused comment ends at the first closing mark: the text after it is read as usual.
    assert_eq!(letters("/*!a*/ b"), "!_W");
    // The position of the NUL byte, in lines and columns.
    let e = lex_for(Dialect::MySql, "select 1\n  from\0").unwrap_err();
    assert_eq!((e.position.line, e.position.column, e.position.offset), (2, 7, 15));
    // The message names the form.
    assert!(LexErrorKind::ExecutableComment.message().contains("/*!"));
    assert!(LexErrorKind::NulByte.message().contains("NUL"));
}

#[test]
fn a_nul_byte_ends_every_token() {
    // No token holds a NUL byte, and the text after it is read alone.
    assert_eq!(letters("a\0b"), "W!W");
    assert_eq!(letters("1\x002"), "N!N");
    assert_eq!(letters("'a\0b'"), "s!x");
    assert_eq!(letters("`a\0b`"), "q!Wq");
    assert_eq!(letters("/*\0*/"), "b!PP");
    assert_eq!(letters("# a\0 b"), "L!_W");
    assert_eq!(letters("\0\0\0"), "!!!");
    // Each NUL byte is a lexer error, and `lex_for` gives the first fault of the tokens.
    for src in ["a\0", "\0a", "'a\0'", "1 -- x\0y"] {
        let tokens = my(src);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::NulByte), "{src:?}");
        assert!(lex_for(Dialect::MySql, src).is_err(), "{src:?}");
    }
}

#[test]
fn string_escape_rules() {
    // A backslash escapes the next byte, and a doubled quote mark is one quote mark, for both quote marks.
    for q in ['\'', '"'] {
        let l = |s: String| letters(&s.replace('Q', &q.to_string()));
        assert_eq!(l("QaQ".into()), "S");
        assert_eq!(l("QQQQ".into()), "S");
        assert_eq!(l("QQQ".into()), "s");
        assert_eq!(l("Q\\QQ".into()), "S");
        assert_eq!(l("Q\\Q".into()), "s");
        assert_eq!(l("Q\\Q Q".into()), "S");
        assert_eq!(l("Q\\\\Q".into()), "S");
        assert_eq!(l("Q\\\\\\QQ".into()), "S");
        assert_eq!(l("Q\\\\\\Q".into()), "s");
        assert_eq!(l("Qa\\".into()), "s");
    }
    // The other quote mark is an ordinary byte.
    assert_eq!(letters("'a\"b'"), "S");
    assert_eq!(letters("\"a'b\""), "S");
    // A backtick name has no backslash escape.
    assert_eq!(letters("`\\`"), "Q");
    assert_eq!(letters("`\\\\`"), "Q");
    assert_eq!(letters("`a``b`"), "Q");
    assert_eq!(letters("`a```"), "Q");
    assert_eq!(letters("`a``"), "q");
    // A string does not continue over a line end.
    assert_eq!(letters("'a'\n'b'"), "S_S");
    assert_eq!(letters("'a' 'b'"), "S_S");
}

#[test]
fn the_prefixes() {
    for p in ["b", "B", "x", "X", "n", "N"] {
        let src = format!("{p}'a''b'");
        let t = my(&src);
        assert_eq!(t.len(), 1, "{src}");
        assert_eq!(t[0].kind, TokenKind::PrefixedString);
        // A backslash escapes the quote mark in a prefixed string, as in a string.
        let src = format!("{p}'a\\'b'");
        assert_eq!(my(&src).len(), 1, "{src}");
    }
    // Only a single quote mark follows a prefix.
    for src in ["X\"a\"", "N\"a\"", "B\"1\""] {
        assert_eq!(letters(src), "WS", "{src}");
    }
    // After a word byte, a digit or a `$`, the prefix is part of the word or of the name that starts with a digit.
    for src in ["ax'x'", "_x'x'", "1x'x'", "$x'x'", "\u{e9}x'x'", "0xx'x'"] {
        let t = my(src);
        assert_eq!(t.len(), 2, "{src:?}");
        assert_eq!(t[1].kind, TokenKind::String, "{src:?}");
    }
    // After a punctuation byte, a blank or a number that ends at a dot, a prefix starts a token.
    for src in ["(x'x'", "=x'x'", ",x'x'", ";x'x'", "-x'x'", " x'x'", "\nx'x'", "1.x'x'", "1.5x'x'"] {
        assert_eq!(my(src).last().unwrap().kind, TokenKind::PrefixedString, "{src:?}");
    }
    // `E`, `U&` and a character set name are no prefix: they are a word and a string.
    assert_eq!(letters("E'a'"), "WS");
    assert_eq!(letters("_utf8mb4'a'"), "WS");
    assert_eq!(letters("_utf8mb4'a'"), letters("_binary'a'"));
}

#[test]
fn unicode_spaces_are_word_bytes() {
    for c in [
        '\u{85}', '\u{a0}', '\u{180e}', '\u{200b}', '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}', '\u{2060}',
        '\u{3000}', '\u{feff}',
    ] {
        assert_eq!(letters(&format!("KILL{c}QUERY")), "W", "U+{:04X}", c as u32);
        assert_eq!(letters(&format!("{c}SELECT")), "W");
    }
    for c in [' ', '\t', '\n', '\r', '\u{c}', '\u{b}'] {
        assert_eq!(letters(&format!("a{c}b")), "W_W", "U+{:04X}", c as u32);
    }
    // The other control bytes are no blank: each one is punctuation.
    for b in (1u8..0x20).chain([0x7F]) {
        let c = b as char;
        if matches!(c, '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') {
            continue;
        }
        assert_eq!(letters(&format!("a{c}b")), "WPW", "byte 0x{b:02X}");
    }
}

#[test]
fn the_dollar_is_a_word_byte() {
    // The dialect has no dollar quote and no parameter token: `$` starts a word, and the words go on with `$`.
    assert_eq!(letters("$$a$$"), "W");
    assert_eq!(letters("$1"), "W");
    assert_eq!(letters("$tag$ 'a' $tag$"), "W_S_W");
    assert_eq!(letters("a$b$c"), "W");
    assert_eq!(letters("${x}"), "WPWP");
    assert_eq!(letters("$__timeFilter(ts)"), "WPWP");
}

#[test]
fn content_ranges() {
    let cases: &[(&str, &str)] = &[
        ("'ab'", "ab"),
        ("\"ab\"", "ab"),
        ("'a''b'", "a''b"),
        ("'a\\'b'", "a\\'b"),
        ("'ab", "ab"),
        ("\"ab", "ab"),
        ("B'01'", "01"),
        ("x'1F'", "1F"),
        ("N'a'", "a"),
        ("n'a", "a"),
        ("`a``b`", "a``b"),
        ("`a", "a"),
        ("''", ""),
        ("``", ""),
    ];
    for (src, want) in cases {
        let t = my(src);
        assert_eq!(t.len(), 1, "{src:?}");
        let (from, to) = t[0].content_range(src).unwrap();
        assert_eq!(&src[from..to], *want, "{src:?}");
    }
    for src in ["a", "1", "$$a$$", "-- c", " ", "/* a */", "@"] {
        assert_eq!(my(src)[0].content_range(src), None, "{src:?}");
    }
}

#[test]
fn unclosed_forms() {
    let cases: &[(&str, LexErrorKind)] = &[
        ("'abc", LexErrorKind::UnclosedString),
        ("\"abc", LexErrorKind::UnclosedString),
        ("select '", LexErrorKind::UnclosedString),
        ("'abc\\", LexErrorKind::UnclosedString),
        ("'abc\\'", LexErrorKind::UnclosedString),
        ("'a''", LexErrorKind::UnclosedString),
        ("B'1", LexErrorKind::UnclosedString),
        ("X'1F", LexErrorKind::UnclosedString),
        ("N'a", LexErrorKind::UnclosedString),
        ("`abc", LexErrorKind::UnclosedQuotedName),
        ("`a``", LexErrorKind::UnclosedQuotedName),
        ("/* a", LexErrorKind::UnclosedBlockComment),
        ("/* a /* b", LexErrorKind::UnclosedBlockComment),
        ("/*", LexErrorKind::UnclosedBlockComment),
        ("/*/", LexErrorKind::UnclosedBlockComment),
    ];
    for (src, kind) in cases {
        let e = lex_for(Dialect::MySql, src).unwrap_err();
        assert_eq!(e.kind, *kind, "{src:?}");
        let tokens = my(src);
        assert!(tokens.iter().any(|t| !t.closed), "{src:?}");
        assert_cover(src, &tokens);
        // An open token runs to the end of the text.
        assert_eq!(tokens.last().unwrap().end, src.len());
    }
    // These closed forms are valid.
    for src in ["''", "\"\"", "``", "/**/", "-- a", "# a", "'a'\n'b'", "X''", "N''", "'''a'", "`a```"] {
        assert!(lex_for(Dialect::MySql, src).is_ok(), "{src:?}");
    }
    // The position of an error is the first byte of the token, in lines and columns.
    let e = lex_for(Dialect::MySql, "select 1\n  from 'abc").unwrap_err();
    assert_eq!((e.position.line, e.position.column, e.position.offset), (2, 8, 16));
}

// ---- seeded random tests ----

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn env_number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn seeds() -> Vec<u64> {
    match env_number("HUNE_TEST_SEED") {
        Some(s) => vec![s],
        None => (1..=env_number("HUNE_TEST_SEEDS").unwrap_or(32)).collect(),
    }
}

fn cases() -> usize {
    env_number("HUNE_TEST_CASES").unwrap_or(2000) as usize
}

/// Hostile bytes of the dialect: every quote, escape, comment and prefix mark, blanks of every kind, Unicode
/// spaces, multibyte characters and a NUL byte.
const SOUP: &[&str] = &[
    "'",
    "''",
    "\"",
    "\"\"",
    "`",
    "``",
    "\\",
    "$",
    "$$",
    "$a",
    "${a}",
    "-",
    "--",
    "-- ",
    "--\t",
    "#",
    "/",
    "*",
    "/*",
    "*/",
    "/*!",
    "/*+",
    "/*M!",
    "/*m!",
    "+",
    "<",
    ">",
    "=",
    "!",
    "@",
    "@@",
    "%",
    "^",
    "&",
    "|",
    "?",
    "~",
    ":",
    ":=",
    ";",
    ",",
    ".",
    "(",
    ")",
    "[",
    "]",
    " ",
    "\n",
    "\r",
    "\t",
    "\u{b}",
    "\u{c}",
    "\u{1}",
    "\u{7f}",
    "\u{a0}",
    "\u{3000}",
    "\u{e9}",
    "\u{1f600}",
    "\0",
    "a",
    "E",
    "X",
    "x",
    "B",
    "b",
    "N",
    "n",
    "X'",
    "b'",
    "N'",
    "_utf8mb4",
    "1",
    "0x",
    "1e",
    "e",
    "e-",
    "e+",
    "0x1e",
    "x",
    "_",
    "0",
    ".5",
    "1.",
    "1.0",
    "1.e",
    "e5",
    "for",
];

fn soup(rng: &mut Rng) -> String {
    let n = 1 + rng.below(24);
    (0..n).map(|_| *rng.pick(SOUP)).collect()
}

#[test]
fn random_soup_round_trips() {
    for seed in seeds() {
        let mut rng = Rng(seed);
        for case in 0..cases() {
            let src = soup(&mut rng);
            let tokens = my(&src);
            assert_cover(&src, &tokens);
            // Each token read alone is the same token. The lexer has no memory between tokens.
            for t in &tokens {
                let text = t.text(&src);
                let alone = my(text);
                assert_eq!(alone.len(), 1, "seed {seed} case {case}: {src:?} token {text:?} alone gives {alone:?}");
                assert_eq!((alone[0].kind, alone[0].closed), (t.kind, t.closed), "seed {seed} case {case}: {text:?}");
            }
            // `lex_for` gives the first fault of the tokens.
            let first = tokens.iter().find_map(token_fault);
            assert_eq!(lex_for(Dialect::MySql, &src).err().map(|e| e.kind), first, "{src:?}");
            // An open token ends the text, or a NUL byte follows it.
            for (i, t) in tokens.iter().enumerate() {
                if !t.closed {
                    assert!(
                        i == tokens.len() - 1 || tokens[i + 1].kind == TokenKind::NulByte,
                        "seed {seed} case {case}: {src:?}"
                    );
                }
            }
        }
    }
}

/// A piece of a generated text, with the letter that the lexer must give.
struct Piece {
    text: String,
    letter: char,
}

fn text_of(rng: &mut Rng, alphabet: &[&str], max: usize) -> String {
    let n = rng.below(max + 1);
    (0..n).map(|_| *rng.pick(alphabet)).collect()
}

const CONTENT: &[&str] = &[
    "a",
    "b",
    " ",
    "\n",
    "\r",
    "\t",
    "\\",
    "--",
    "/*",
    "*/",
    "#",
    "$",
    "{",
    "}",
    "\u{e9}",
    "\u{1f600}",
    "\u{a0}",
    ";",
    "`",
    "$x",
    "X'",
    "/*!",
];

/// Writes `body` as the content of a string with the quote mark `q`: the backslash is doubled and the quote mark
/// is doubled or escaped.
fn escape_body(rng: &mut Rng, body: &str, q: char) -> String {
    let mut out = String::new();
    for c in body.chars() {
        if c == '\\' {
            out.push_str("\\\\");
        } else if c == q {
            if rng.below(2) == 0 {
                out.push(q);
                out.push(q);
            } else {
                out.push('\\');
                out.push(q);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn make_piece(rng: &mut Rng) -> Piece {
    match rng.below(14) {
        0 | 1 => {
            let q = *rng.pick(&['\'', '"']);
            let body = format!("{}{q}{}", text_of(rng, CONTENT, 6), text_of(rng, CONTENT, 6));
            let body = escape_body(rng, &body, q);
            Piece { text: format!("{q}{body}{q}"), letter: 'S' }
        }
        2 => {
            let p = *rng.pick(&["B", "b", "X", "x", "N", "n"]);
            let content = text_of(rng, CONTENT, 8);
            let body = escape_body(rng, &content, '\'');
            Piece { text: format!("{p}'{body}'"), letter: 'X' }
        }
        3 => {
            let body = text_of(rng, CONTENT, 8).replace('`', "``");
            Piece { text: format!("`{body}`"), letter: 'Q' }
        }
        4 => {
            // A block comment: no nesting, and no executable mark at the start.
            // The alphabet has no `*`, so no part of the inner text can make a closing mark.
            let inner = text_of(rng, &["a", " ", "'", "\"", "--", "#", "\n", "\u{e9}", "\\", "/"], 6);
            let inner = format!(" {inner}");
            Piece { text: format!("/*{inner}*/"), letter: 'B' }
        }
        5 => {
            let body = text_of(rng, &["a", " ", "'", "\"", "$", "/*", "\t", "\u{e9}", "\\", "--", "\r", "`"], 6);
            let text = match rng.below(3) {
                0 => format!("#{body}\n"),
                1 => format!("-- {body}\n"),
                _ => format!("--\t{body}\n"),
            };
            Piece { text, letter: 'L' }
        }
        6 => {
            let w = *rng.pick(&[
                "select",
                "a",
                "_x",
                "x1",
                "a$b",
                "$x",
                "$",
                "\u{e9}t\u{e9}",
                "KILL\u{a0}QUERY",
                "E",
                "x$$y",
                "U",
                "\u{3000}",
                "_utf8mb4",
                "e",
                "X",
                "N",
            ]);
            Piece { text: w.to_owned(), letter: 'W' }
        }
        7 | 8 => {
            let n = *rng.pick(&[
                "1", "42", "0x1F", "1e3", "1_000", ".5", "1.e3", "0b101", "1e-5", "1e+5", "1.5", "1abc", "0x1e", "1e",
                "1$x", "12.5e-3", "1.", "1x", "0x1g", "1ee5", "0B1", ".5E+2",
            ]);
            Piece { text: n.to_owned(), letter: 'N' }
        }
        9 => Piece { text: "(".to_owned(), letter: 'P' },
        10 => Piece { text: ".".to_owned(), letter: 'P' },
        11 => Piece { text: rng.pick(&["@", "?", "\\", "=", ":", "-", "+", "*", "<"]).to_string(), letter: 'P' },
        12 => Piece { text: "\u{1}".to_owned(), letter: 'P' },
        _ => Piece { text: ",".to_owned(), letter: 'P' },
    }
}

/// The separators hold a semicolon and a blank, so two pieces never join.
const SEPARATORS: &[&str] = &[";", " ; ", "\n;\n", "\t;", ";\r\n", " ;\u{c}", ";\u{b}"];

#[test]
fn random_texts_from_pieces_give_the_pieces() {
    for seed in seeds() {
        let mut rng = Rng(seed ^ 0x5eed);
        for case in 0..cases() {
            let n = 1 + rng.below(6);
            let pieces: Vec<Piece> = (0..n).map(|_| make_piece(&mut rng)).collect();
            let mut src = String::new();
            for (i, p) in pieces.iter().enumerate() {
                if i > 0 {
                    src.push_str(rng.pick(SEPARATORS));
                }
                src.push_str(&p.text);
            }
            let tokens = my(&src);
            assert_cover(&src, &tokens);
            // Remove the blanks and the separators: the pieces remain, in order.
            let found: Vec<(char, &str)> = tokens
                .iter()
                .filter(|t| !(t.kind == TokenKind::Blank || (t.kind == TokenKind::Punct && t.text(&src) == ";")))
                .map(|t| (letter(t), t.text(&src)))
                .collect();
            // The lexer ends a line comment before the LF.
            let want: Vec<(char, String)> = pieces
                .iter()
                .map(|p| {
                    (p.letter, if p.letter == 'L' { p.text.trim_end_matches('\n').to_owned() } else { p.text.clone() })
                })
                .collect();
            let got: Vec<(char, String)> = found.iter().map(|(l, t)| (*l, (*t).to_owned())).collect();
            assert_eq!(got, want, "seed {seed} case {case}: {src:?}");
            assert!(lex_for(Dialect::MySql, &src).is_ok(), "seed {seed} case {case}: {src:?}");
        }
    }
}

#[test]
fn the_text_of_a_closed_string_decodes_to_the_content() {
    // The decoder here is independent of the lexer: it follows the rules of 7.61 on the content.
    fn decode(token: &str) -> String {
        let q = token.chars().find(|c| matches!(c, '\'' | '"')).unwrap();
        let inner = &token[token.find(q).unwrap() + 1..token.len() - 1];
        let mut out = String::new();
        let mut chars = inner.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                out.push(chars.next().unwrap());
            } else if c == q {
                assert_eq!(chars.next(), Some(q));
                out.push(q);
            } else {
                out.push(c);
            }
        }
        out
    }
    for seed in seeds() {
        let mut rng = Rng(seed ^ 0xdec0de);
        for _ in 0..cases() / 4 {
            let content = text_of(&mut rng, CONTENT, 10);
            for q in ['\'', '"'] {
                // The escape that Hune writes (7.62): a backslash is doubled and the quote mark is doubled.
                let esc = content.replace('\\', "\\\\").replace(q, &format!("{q}{q}"));
                let src = format!("{q}{esc}{q}");
                let t = my(&src);
                assert_eq!(t.len(), 1, "{src:?}");
                assert_eq!(decode(t[0].text(&src)), content);
                // The escape with a backslash before the quote mark gives the same value.
                let alt = content.replace('\\', "\\\\").replace(q, &format!("\\{q}"));
                let src = format!("{q}{alt}{q}");
                let t = my(&src);
                assert_eq!(t.len(), 1, "{src:?}");
                assert_eq!(decode(t[0].text(&src)), content);
            }
        }
    }
}

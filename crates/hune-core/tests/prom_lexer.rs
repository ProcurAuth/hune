// SPDX-License-Identifier: MIT OR Apache-2.0
//! The vectors of the PromQL lexer (7.52, FE-130).
//!
//! The file `tests/fixtures/promql-lex-vectors.json` is an array of rows. Each row has the member `text`, the
//! member `tokens` (one letter for each token, as 7.52 gives) and a `note`. A row can have the member `places`:
//! one letter for each string token in order, `M` for a matcher value and `O` for another place. The editor
//! reads the same file (`web/js/promql_lex.js`).

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use hune_core::prom::lexer::{LexErrorKind, StringPlace, TokenKind, first_error, lex, lex_all, string_places};
use serde_json::Value;

fn rows() -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/promql-lex-vectors.json");
    serde_json::from_str(&fs::read_to_string(path).expect("the vectors file exists")).expect("the vectors are JSON")
}

#[test]
fn each_vector_gives_its_tokens_and_its_places() {
    let rows = rows();
    assert!(rows.len() >= 60, "the file has {} vectors", rows.len());
    for row in &rows {
        let text = row["text"].as_str().expect("text");
        let want = row["tokens"].as_str().expect("tokens");
        let tokens = lex_all(text);
        let got: String = tokens.iter().map(|t| t.kind.letter()).collect();
        assert_eq!(got, want, "tokens of {text:?}");
        // The tokens joined in order give the text again, with no gap.
        let mut at = 0;
        for t in &tokens {
            assert_eq!(t.start, at, "gap in {text:?}");
            assert!(t.end > t.start, "empty token in {text:?}");
            assert!(text.is_char_boundary(t.start) && text.is_char_boundary(t.end), "cut char in {text:?}");
            at = t.end;
        }
        assert_eq!(at, text.len(), "the tokens of {text:?} stop early");
        let joined: String = tokens.iter().map(|t| t.text(text)).collect();
        assert_eq!(joined, text);
        // `lex` fails exactly when a token is an error.
        let has_error = tokens.iter().any(|t| t.kind.is_error());
        assert_eq!(lex(text).is_err(), has_error, "lex of {text:?}");
        assert_eq!(first_error(text, &tokens).is_some(), has_error);
        if let Some(places) = row.get("places").and_then(Value::as_str) {
            let got: String = string_places(text, &tokens)
                .into_iter()
                .flatten()
                .map(|p| if matches!(p, StringPlace::Matcher(_)) { 'M' } else { 'O' })
                .collect();
            assert_eq!(got, places, "places of {text:?}");
        }
    }
}

#[test]
fn the_vectors_cover_each_token_kind_and_each_string_place() {
    let mut letters = BTreeSet::new();
    let mut places = BTreeSet::new();
    for row in rows() {
        letters.extend(row["tokens"].as_str().unwrap().chars());
        if let Some(p) = row.get("places").and_then(Value::as_str) {
            places.extend(p.chars());
        }
    }
    for k in [
        TokenKind::Blank,
        TokenKind::Comment,
        TokenKind::String,
        TokenKind::OpenString,
        TokenKind::RawString,
        TokenKind::OpenRawString,
        TokenKind::Number,
        TokenKind::Word,
        TokenKind::Operator,
        TokenKind::Punct,
        TokenKind::Macro,
        TokenKind::Placeholder,
        TokenKind::Unknown,
    ] {
        assert!(letters.contains(&k.letter()), "no vector for {k:?}");
    }
    assert_eq!(places, BTreeSet::from(['M', 'O']));
}

#[test]
fn the_error_kinds_are_told_apart() {
    let kind = |t: &str| lex(t).unwrap_err().kind;
    assert_eq!(kind("a ;"), LexErrorKind::UnknownByte);
    assert_eq!(kind("a $ b"), LexErrorKind::BareDollar);
    assert_eq!(kind("a ${ b"), LexErrorKind::BadBrace);
    assert_eq!(kind("\"a"), LexErrorKind::OpenString);
    assert_eq!(kind("`a"), LexErrorKind::OpenRawString);
    assert_eq!(lex("a ;\n\"x").unwrap_err().offset, 2);
    assert!(lex("up{job=\"a\"} # \"").is_ok());
}

#[test]
fn timing_a_long_text_lexes_in_linear_time() {
    // A hostile text for a quadratic step: many dollars, braces and quote marks.
    let text = "${a".repeat(100_000) + &"$".repeat(100_000) + &"\"\\".repeat(100_000) + &"`".repeat(3);
    let start = std::time::Instant::now();
    let tokens = lex_all(&text);
    assert!(!tokens.is_empty());
    assert!(start.elapsed().as_secs() < 5);
    let places = string_places(&text, &tokens);
    assert_eq!(places.len(), tokens.len());
}

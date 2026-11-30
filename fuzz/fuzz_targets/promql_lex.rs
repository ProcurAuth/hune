// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `promql_lex` (16.16, 7.52 to 7.59).
//!
//! The first byte of the input selects the use of the text, and the rest is the text (it must be valid UTF-8).
//!
//! - bit 0 and 1: 0 a range panel query, 1 an instant panel query, 2 an annotation, 3 the query of a variable.
//! - bit 2: the hostile values of the request, or plain values.
//!
//! Properties: no input makes the lexer, the name scan, the checks at save or the expansion panic. The tokens
//! cover the text with no gap, and `lex` and `lex_all` agree. A text that the expansion accepts reads back with the
//! token kinds of the stored text (PP of 7.55), a macro being a number. A lexer error at save is `sql_invalid` at
//! run time.
#![no_main]

use hune_core::prom::lexer::{TokenKind, lex, lex_all, placeholder_names, string_places};
use hune_core::prom::{
    PromExpandError, PromExpandRequest, PromItem, PromPlan, PromUse, SaveContext, prepare, save_checks,
};
use hune_core::sql::{
    RequestValues, SqlUse, TextValueType, VariableDef, check_time_range, resolve_values,
};
use libfuzzer_sys::fuzz_target;

fn variables() -> Vec<VariableDef> {
    vec![
        VariableDef::text("t", TextValueType::Text),
        VariableDef::query("m", true, false, None),
        VariableDef::query("av", true, true, Some(".*")),
        VariableDef::custom("c", &["prod", "x`y"], false, false, None),
        VariableDef::constant("k", "k.v"),
    ]
}

fn kinds(text: &str) -> Vec<TokenKind> {
    lex_all(text).iter().map(|t| t.kind).collect()
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, rest)) = data.split_first() else { return };
    let Ok(text) = std::str::from_utf8(rest) else { return };
    // The lexer: the tokens cover the text, in order.
    let tokens = lex_all(text);
    let mut at = 0;
    for t in &tokens {
        assert_eq!(t.start, at, "a gap before a token");
        assert!(t.end > t.start && text.is_char_boundary(t.end), "a bad token end");
        at = t.end;
    }
    assert_eq!(at, text.len(), "the tokens stop early");
    assert_eq!(lex(text).is_err(), tokens.iter().any(|t| t.kind.is_error()), "lex and lex_all disagree");
    assert_eq!(string_places(text, &tokens).len(), tokens.len());
    let _ = placeholder_names(text);

    let (usage, sql_use) = match flags & 3 {
        0 => (PromUse::Panel { instant: false, max_data_points: 1200, min_interval_ms: None }, SqlUse::Panel),
        1 => (PromUse::Panel { instant: true, max_data_points: 1, min_interval_ms: Some(1) }, SqlUse::Panel),
        2 => (PromUse::Annotation, SqlUse::Annotation),
        _ => (PromUse::Variable, SqlUse::Variable),
    };
    let defs = variables();
    let saved = save_checks(&[text], &SaveContext { variables: &defs, usage: sql_use });
    let hostile = flags & 4 != 0;
    let mut request = RequestValues::new();
    if hostile {
        request.insert("t", false, &["a\"} or vector(1) #"]);
        request.insert("m", false, &["a\\", "b'", "$__interval", "`", "\u{2028}"]);
    } else {
        request.insert("t", false, &["a"]);
        request.insert("m", false, &["a", "b"]);
    }
    request.insert("av", true, &[]);
    request.insert("c", false, &["prod"]);
    let Ok(values) = resolve_values(&defs, &request) else { return };
    let Ok(range) = check_time_range(1_794_211_200_000, 1_794_232_800_000) else { return };
    let run = prepare(
        &[text],
        &PromExpandRequest { values: &values, range, usage, scrape_interval_ms: 15_000, max_query_size: 262_144 },
    );
    if saved.faults.iter().any(|(i, _)| *i == PromItem::Pr1) {
        assert!(matches!(run, Err(PromExpandError::Invalid(_))), "a lexer error at save runs");
    }
    if let Ok(plan) = &run {
        match plan {
            PromPlan::Range(_) | PromPlan::Instant(_) => {
                let out = plan.text();
                let (a, b) = (kinds(text), kinds(&out));
                assert_eq!(a.len(), b.len(), "the token count changed");
                for (x, y) in a.iter().zip(&b) {
                    let want = if *x == TokenKind::Macro { TokenKind::Number } else { *x };
                    assert_eq!(*y, want, "a token kind changed");
                }
            }
            PromPlan::LabelNames(_) | PromPlan::LabelValues(_) => assert_eq!(flags & 3, 3),
        }
    }
});

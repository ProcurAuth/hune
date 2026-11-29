// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `kafka_query_parse` (16.16, 7.39 to 7.47, 7.16f).
//!
//! The first byte of the input selects a reader, and the rest is its input.
//!
//! - 0: the text of a query. The parser (7.39), the checks at save (7.47) and the expansion (7.46) read it.
//! - 1: the bytes of the value of a record. The reader of the compact JSON text and the pointer lookup read
//!   them (7.16f, 7.42).
//! - 2: a query text, a NUL byte, then a record: the key, the value and one header, split by the byte 0x01.
//!   When the query expands to a query `messages`, the frame builder reads the record (7.41).
//!
//! Properties: no input makes a reader panic. The checks at save and the expansion agree: a text that the
//! save accepts has no fault of the document at run time. A text T1 reads back to a tree that the writer
//! gives again as the same text. The compact text of a value reads back to itself, and a value that the reader
//! accepts is valid JSON for `serde_json`.
#![no_main]

use hune_core::kafka::{
    FrameCaps, JsonDoc, KafkaExpandError, KafkaExpandRequest, KafkaHeader, KafkaRecord, MessagesFrameBuilder,
    PlanBody, SaveContext, parse_text, prepare, save_checks, to_query_json,
};
use hune_core::sql::{
    RequestValues, SqlUse, TextValueType, VariableDef, check_time_range, resolve_values,
};
use libfuzzer_sys::fuzz_target;

const TOPICS: [&str; 3] = ["orders", "refunds", "audit"];
const GROUPS: [&str; 2] = ["billing", "shipping"];

fn variables() -> Vec<VariableDef> {
    vec![
        VariableDef::text("host", TextValueType::Text),
        VariableDef::text("n", TextValueType::Number),
        VariableDef::query("hosts", true, true, None),
        VariableDef::query("one", false, false, None),
        VariableDef::custom("envs", &["prod", "dev"], true, true, None),
    ]
}

fn query(text: &str) {
    let defs = variables();
    let topics: Vec<String> = TOPICS.iter().map(|s| (*s).to_owned()).collect();
    let groups: Vec<String> = GROUPS.iter().map(|s| (*s).to_owned()).collect();
    let saved = save_checks(
        &[text],
        &SaveContext { variables: &defs, topics: &topics, groups: Some(&groups), usage: SqlUse::Panel },
    );
    let mut request = RequestValues::new();
    request.insert("host", false, &["$__from"]);
    request.insert("n", false, &["12"]);
    request.insert("hosts", false, &["a", "$b"]);
    request.insert("one", false, &["x"]);
    request.insert("envs", false, &["prod"]);
    let Ok(values) = resolve_values(&defs, &request) else { return };
    let Ok(range) = check_time_range(1_794_211_200_000, 1_794_232_800_000) else { return };
    let run = prepare(&[text], &KafkaExpandRequest { values: &values, range, topics: &topics, groups: Some(&groups) });
    if let Err(KafkaExpandError::Invalid(_)) = &run {
        // A text that the save accepts is refused at run time only when a selection decides it.
    }
    if saved.faults.is_empty()
        && let Err(KafkaExpandError::Invalid(i)) = &run
    {
        assert!(
            matches!(i.kind, hune_core::kafka::InvalidKind::Placeholder),
            "the save accepts a text that the run refuses: {i}"
        );
    }
    if let Ok(plan) = &run {
        let t1 = parse_text(&plan.t1_json).expect("T1 does not read back").value;
        assert_eq!(to_query_json(&t1), plan.t1_json, "T1 is not a fixed point of the writer");
    }
}

fn value_bytes(bytes: &[u8]) {
    let Some(doc) = JsonDoc::parse(bytes) else { return };
    let again = JsonDoc::parse(doc.compact().as_bytes()).expect("the compact text does not read back");
    assert_eq!(again, doc, "the compact text is not a fixed point");
    assert!(serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok(), "serde_json refuses a value that the reader takes");
    for steps in [&["a"][..], &["0"], &["a", "b"], &["a", "0", "c"], &[""], &["x/y"], &["01"], &["-"]] {
        if let Some(v) = doc.lookup(steps) {
            let _ = (v.kind(), v.as_string(), v.as_bool(), v.as_f64(), v.as_integer());
            assert!(!v.text().is_empty());
        }
    }
    let _ = doc.root().as_string();
}

fn record(text: &str, rest: &[u8]) {
    let topics: Vec<String> = TOPICS.iter().map(|s| (*s).to_owned()).collect();
    let values = resolve_values(&[], &RequestValues::new()).expect("no variable");
    let Ok(range) = check_time_range(1_794_211_200_000, 1_794_232_800_000) else { return };
    let Ok(plan) = prepare(&[text], &KafkaExpandRequest { values: &values, range, topics: &topics, groups: None }) else {
        return;
    };
    let PlanBody::Messages(messages) = plan.body else { return };
    let mut parts = rest.splitn(3, |b| *b == 1);
    let key = parts.next().map(<[u8]>::to_vec);
    let value = parts.next().map(<[u8]>::to_vec);
    let header = parts.next().map(<[u8]>::to_vec);
    let time = rest.first().map(|b| i64::from(*b) * 1_000_000_000);
    let mut builder = MessagesFrameBuilder::new(&messages, FrameCaps { max_rows: 100, max_result_bytes: 1 << 20 });
    for offset in 0..3i64 {
        let r = KafkaRecord {
            partition: (offset % 2) as i32,
            offset,
            timestamp_ms: time.map(|t| t + offset),
            key: key.clone(),
            value: value.clone(),
            headers: header
                .iter()
                .map(|h| KafkaHeader { name: h.iter().take(4).copied().collect(), value: Some(h.clone()) })
                .collect(),
        };
        if builder.push("orders", r).is_err() {
            return;
        }
    }
    let _ = builder.finish("q".to_owned(), hune_core::frame::FrameStats::default());
}

fuzz_target!(|data: &[u8]| {
    let Some((mode, rest)) = data.split_first() else { return };
    match mode % 3 {
        0 => {
            if let Ok(text) = std::str::from_utf8(rest) {
                query(text);
            }
        }
        1 => value_bytes(rest),
        _ => {
            let (text, rec) = match rest.iter().position(|b| *b == 0) {
                Some(i) => (&rest[..i], &rest[i + 1..]),
                None => (rest, &[][..]),
            };
            if let Ok(text) = std::str::from_utf8(text) {
                record(text, rec);
            }
        }
    }
});

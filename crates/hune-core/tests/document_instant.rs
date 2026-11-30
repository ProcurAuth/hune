// SPDX-License-Identifier: MIT OR Apache-2.0
//! The member `instant` of a query (4.15, 4.15a, 4.38): the reader, the typed value and the canonical form. The member
//! joins format 3 with no new version (4.42). A variable and an annotation have no such member.

use hune_core::document::{PanelData, validate};
use hune_core::error::ErrorCode;
use serde_json::{Value, json};

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/queries.json");

fn base() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}

/// A document whose panel 2 has the given `data`.
fn with_data(data: Value) -> Value {
    let mut v = base();
    v["sections"][0]["panels"][2]["data"] = data;
    v
}

fn query(instant: Option<Value>) -> Value {
    let mut q = json!({
        "source": "prod", "format": "table", "sql": ["SELECT 2"], "min_interval": null, "max_data_points": null
    });
    if let Some(i) = instant {
        q["instant"] = i;
    }
    q
}

fn item(instant: Option<Value>) -> Value {
    let mut q = json!({"ref": "B", "source": "conf", "format": "table", "sql": ["SELECT 1"]});
    if let Some(i) = instant {
        q["instant"] = i;
    }
    q
}

fn canonical(v: &Value) -> String {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    std::str::from_utf8(doc.bytes()).unwrap().to_owned()
}

fn errors(v: &Value) -> Vec<(ErrorCode, String)> {
    validate(&serde_json::to_vec(v).unwrap(), None)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|e| (e.code, e.pointer))
        .collect()
}

/// The typed `instant` flags of the queries of panel 2.
fn flags(v: &Value) -> Vec<bool> {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap();
    let panels: Vec<_> = doc.document().panels().map(|(_, p)| p).collect();
    match &panels[2].data {
        PanelData::Query(q) => q.queries().iter().map(|q| q.instant).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_fixture_has_no_instant_member_and_every_query_is_a_range_query() {
    let doc = validate(FIXTURE, None).unwrap();
    assert!(!std::str::from_utf8(doc.bytes()).unwrap().contains("instant"));
    for (_, p) in doc.document().panels() {
        if let PanelData::Query(q) = &p.data {
            assert!(q.queries().iter().all(|q| !q.instant));
        }
    }
}

#[test]
fn true_and_false_are_valid_in_the_query_and_in_an_item() {
    let t = Value::Bool(true);
    let f = Value::Bool(false);
    let data = |q, i| json!({"query": query(q), "extra_queries": [item(i)]});
    assert_eq!(flags(&with_data(data(Some(t.clone()), None))), [true, false]);
    assert_eq!(flags(&with_data(data(None, Some(t.clone())))), [false, true]);
    assert_eq!(flags(&with_data(data(Some(t.clone()), Some(t.clone())))), [true, true]);
    assert_eq!(flags(&with_data(data(Some(f.clone()), Some(f.clone())))), [false, false]);
    assert_eq!(flags(&with_data(data(None, None))), [false, false]);
}

#[test]
fn the_canonical_form_writes_true_after_hide_and_leaves_out_false() {
    let t = Value::Bool(true);
    // `data.query`: the last member after `ref` and `hide`.
    let mut q = query(Some(t.clone()));
    q["hide"] = json!(true);
    q["ref"] = json!("Z");
    let text = canonical(&with_data(json!({"query": q, "extra_queries": [item(None)]})));
    let at = text.find("\"ref\": \"Z\"").unwrap();
    let tail = &text[at..];
    let hide = tail.find("\"hide\": true").unwrap();
    let instant = tail.find("\"instant\": true").unwrap();
    assert!(hide < instant, "{tail}");
    assert!(tail[instant..].contains("\"extra_queries\""), "instant comes before extra_queries");
    // An item: `ref`, `source`, `format`, `sql`, `hide`, `instant`.
    let mut it = item(Some(t.clone()));
    it["hide"] = json!(true);
    let text = canonical(&with_data(json!({"query": query(None), "extra_queries": [it]})));
    let at = text.find("\"extra_queries\"").unwrap();
    let tail = &text[at..];
    let order: Vec<usize> = ["\"ref\"", "\"source\"", "\"format\"", "\"sql\"", "\"hide\": true", "\"instant\": true"]
        .iter()
        .map(|m| tail.find(m).unwrap_or_else(|| panic!("{m}")))
        .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    // `false` is left out, and the document is idempotent.
    let v = with_data(json!({"query": query(Some(json!(false))), "extra_queries": [item(Some(json!(false)))]}));
    let text = canonical(&v);
    assert!(!text.contains("instant"), "{text}");
    let again = validate(text.as_bytes(), None).unwrap();
    assert_eq!(std::str::from_utf8(again.bytes()).unwrap(), text);
    // `true` survives a second pass.
    let v = with_data(json!({"query": query(Some(t.clone())), "extra_queries": [item(Some(t))]}));
    let text = canonical(&v);
    assert_eq!(text.matches("\"instant\": true").count(), 2);
    let again = validate(text.as_bytes(), None).unwrap();
    assert_eq!(std::str::from_utf8(again.bytes()).unwrap(), text);
}

#[test]
fn a_member_that_is_not_a_boolean_gives_wrong_type_as_hide_does() {
    for bad in [json!("true"), json!(1), json!(0), json!(null), json!([true]), json!({})] {
        let v = with_data(json!({"query": query(Some(bad.clone()))}));
        assert_eq!(errors(&v), [(ErrorCode::WrongType, "/sections/0/panels/2/data/query/instant".to_owned())], "{bad}");
        let v = with_data(json!({"query": query(None), "extra_queries": [item(Some(bad.clone()))]}));
        assert_eq!(
            errors(&v),
            [(ErrorCode::WrongType, "/sections/0/panels/2/data/extra_queries/0/instant".to_owned())],
            "{bad}"
        );
        // `hide` gives the same code at its own pointer.
        let mut q = query(None);
        q["hide"] = bad.clone();
        assert_eq!(
            errors(&with_data(json!({"query": q}))),
            [(ErrorCode::WrongType, "/sections/0/panels/2/data/query/hide".to_owned())],
            "{bad}"
        );
    }
}

#[test]
fn a_duplicate_instant_member_is_refused() {
    let text = String::from_utf8(serde_json::to_vec(&with_data(json!({"query": query(Some(json!(true)))}))).unwrap())
        .unwrap()
        .replace("\"instant\":true", "\"instant\":true,\"instant\":false");
    let got = validate(text.as_bytes(), None).err().unwrap();
    assert!(
        got.iter().any(|e| e.code == ErrorCode::DuplicateMember && e.pointer.ends_with("/query/instant")),
        "{got:?}"
    );
}

#[test]
fn an_annotation_and_a_variable_have_no_member_instant() {
    let mut v = base();
    v["variables"] = json!([{
        "kind": "query", "name": "env", "label": null, "hide": "none", "source": "prod",
        "sql": ["SELECT 1"], "instant": true
    }]);
    let e = errors(&v);
    assert!(e.iter().any(|(c, p)| *c == ErrorCode::UnknownMember && p.ends_with("/instant")), "{e:?}");
    let mut v = base();
    v["annotations"] = json!([{
        "name": "deploys", "source": "prod", "sql": ["SELECT 1"], "color": "red", "instant": true
    }]);
    let e = errors(&v);
    assert!(e.iter().any(|(c, p)| *c == ErrorCode::UnknownMember && p.ends_with("/instant")), "{e:?}");
}

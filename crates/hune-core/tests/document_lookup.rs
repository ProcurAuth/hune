// SPDX-License-Identifier: MIT OR Apache-2.0
//! The member `lookup` of a query (4.25b, D161 to D168): the typed model, the closed schema, the counts, the rule of
//! `repeat`, the canonical form, the texts for the checks at save and the variable names. The tests have the ids LJ01
//! to LJ03, LJ17, LJ18 and LJ20 of 16.3.

use hune_core::document::{DocumentNames, PanelData, PanelType, SqlOwner, validate};
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::limits::{MAX_QUERIES, MAX_QUERIES_PER_PANEL};
use serde_json::{Value, json};

// The pre-pass tests of the server read this fixture too (16.3, LJ21 and LJ22). Its lookup on the item `B` of
// `extra_queries` is in a hidden query.
const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/lookup.json");
const QUERIES: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/queries.json");
const MINIMAL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/minimal.json");
const REPEATS: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/repeats.json");

fn base() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}

fn errors_of(v: &Value) -> Vec<ValidationError> {
    validate(&serde_json::to_vec(v).unwrap(), None).err().unwrap_or_default()
}

fn invalid_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/dashboards/invalid")
}

fn lookup_of(v: &mut Value) -> &mut Value {
    &mut v["sections"][0]["panels"][0]["data"]["query"]["lookup"]
}

// ------------------------------------------------------------------ LJ01

#[test]
fn lj01_the_fixture_reads_with_its_typed_values_and_its_bytes_are_canonical() {
    let doc = validate(FIXTURE, None).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(doc.bytes(), FIXTURE, "the fixture is the canonical form");
    let again = validate(doc.bytes(), None).unwrap();
    assert_eq!((again.bytes(), again.etag()), (doc.bytes(), doc.etag()), "validate(canonical) is the same");

    let panels: Vec<_> = doc.document().panels().map(|(_, p)| p).collect();
    let data = |i: usize| match &panels[i].data {
        PanelData::Query(q) => q,
        other => panic!("{other:?}"),
    };
    // The owner's case: the query of the panel 1 has a lookup, its extra items have none.
    let first = data(0).lookup.as_ref().expect("the table has a lookup");
    assert_eq!(first.source.as_str(), "accounts");
    assert_eq!(first.key, "user_id");
    assert_eq!(first.match_field, "user_id");
    assert_eq!(first.fields, ["email"]);
    assert_eq!(first.sql.len(), 1);
    assert!(first.sql_text().contains("${__keys:json_number}"));
    // The view of the query gives the lookup, so the server finds it with `find_query`.
    let view = data(0).find_query(None).unwrap();
    assert_eq!(view.lookup, data(0).lookup.as_deref());
    // The second panel: two `fields`.
    assert_eq!(data(1).lookup.as_ref().unwrap().fields, ["region_name", "country"]);
    assert_eq!(data(1).lookup.as_ref().unwrap().source.as_str(), "refdata");
    // The third panel: the lookup is on the item `B` of `extra_queries`, not on `data.query`.
    assert!(data(2).lookup.is_none());
    let queries = data(2).queries();
    assert!(queries[0].lookup.is_none());
    assert_eq!(queries[1].lookup.unwrap().key, "sku");
    assert_eq!(data(2).find_query(Some("B")).unwrap().lookup.unwrap().fields, ["label"]);
}

#[test]
fn lj01_the_members_come_in_the_canonical_order_whatever_the_order_of_the_input() {
    // A lookup in a reverse order, after a `hide` that comes before it in the canonical form.
    let mut v = base();
    *lookup_of(&mut v) = json!({"fields": ["email"], "match": "user_id", "key": "user_id",
        "sql": ["SELECT 1 WHERE x IN ($__keys)"], "source": "accounts"});
    v["sections"][0]["panels"][0]["data"]["query"]["hide"] = json!(false);
    let doc = validate(&serde_json::to_vec(&v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let text = std::str::from_utf8(doc.bytes()).unwrap();
    let from = text.find("\"lookup\": {").unwrap();
    let tail = &text[from..];
    let at = |needle: &str| tail.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("\"source\"") < at("\"sql\"") && at("\"sql\"") < at("\"key\""));
    assert!(at("\"key\"") < at("\"match\"") && at("\"match\"") < at("\"fields\""));
    // `lookup` is the last member of `data.query`: nothing but the closing of the object follows `fields`.
    let before = &text[..from];
    assert!(before.trim_end().ends_with(','), "a member comes before `lookup`: {before:?}");
    // The hidden query keeps its lookup, and a `false` `hide` stays out of the bytes (4.38).
    assert!(!text.contains("\"hide\": false"));
    let mut hidden = base();
    hidden["sections"][0]["panels"][0]["data"]["query"]["hide"] = json!(true);
    let doc = validate(&serde_json::to_vec(&hidden).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let text = std::str::from_utf8(doc.bytes()).unwrap();
    assert!(text.find("\"hide\": true").unwrap() < text.find("\"lookup\": {").unwrap(), "`lookup` is after `hide`");
    let PanelData::Query(q) = &doc.document().panels().next().unwrap().1.data else { panic!() };
    assert!(q.hide && q.lookup.is_some(), "a hidden query keeps its lookup (D161)");
    // On an extra item, the order is `ref`, `source`, `format`, `sql`, `hide`, `lookup`.
    let mut v = base();
    v["sections"][0]["panels"][2]["data"]["extra_queries"][0]["hide"] = json!(true);
    let doc = validate(&serde_json::to_vec(&v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let text = std::str::from_utf8(doc.bytes()).unwrap();
    let item = &text[text.find("\"ref\": \"B\"").unwrap()..];
    assert!(item.find("\"hide\": true").unwrap() < item.find("\"lookup\": {").unwrap());
}

#[test]
fn lj01_a_document_with_no_lookup_keeps_its_bytes() {
    for (name, bytes) in [("queries", QUERIES), ("minimal", MINIMAL), ("repeats", REPEATS)] {
        let doc = validate(bytes, None).unwrap_or_else(|e| panic!("{name}: {e:#?}"));
        assert_eq!(doc.bytes(), bytes, "{name}");
        assert!(!std::str::from_utf8(doc.bytes()).unwrap().contains("lookup"), "{name}");
    }
    // A fixture of today gets no `lookup` member in its typed model.
    let doc = validate(QUERIES, None).unwrap();
    for (_, p) in doc.document().panels() {
        if let PanelData::Query(q) = &p.data {
            assert!(q.queries().iter().all(|v| v.lookup.is_none()));
        }
    }
}

#[test]
fn lj01_the_bounds_of_the_members_are_valid() {
    // A name of 1,024 bytes, 16 fields, a one byte name: all valid.
    let mut v = base();
    let l = lookup_of(&mut v);
    l["key"] = json!("k".repeat(1024));
    l["match"] = json!("m");
    l["fields"] = json!((0..16).map(|i| format!("f{i}")).collect::<Vec<_>>());
    assert!(errors_of(&v).is_empty(), "{:#?}", errors_of(&v));
}

#[test]
fn lj01_a_lookup_on_a_one_frame_panel_is_valid() {
    let doc = validate(FIXTURE, None).unwrap();
    let panel = doc.document().panels().map(|(_, p)| p).nth(1).unwrap();
    assert_eq!(panel.panel_type, PanelType::Barchart);
    let PanelData::Query(q) = &panel.data else { panic!() };
    assert!(q.lookup.is_some(), "a barchart accepts a lookup: it is not an extra query (D161)");
    assert!(q.extra_queries.is_empty());
    // A lookup is not an `extra_queries` item: the `extra_queries` of the same panel stay refused (4.15a rule 7).
    let mut v = base();
    v["sections"][0]["panels"][1]["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "events", "format": "table", "sql": ["SELECT 1"]}]);
    let e = errors_of(&v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(
        (e[0].code, e[0].pointer.as_str()),
        (ErrorCode::NotPermitted, "/sections/0/panels/1/data/extra_queries")
    );
}

// ------------------------------------------------------------------ LJ02

/// Each file of `invalid/lj_*.json` has one error: its name, its code and its pointer (4.25b).
const REFUSALS: &[(&str, ErrorCode, &str)] = &[
    ("lj_missing_member", ErrorCode::MissingMember, "/sections/0/panels/0/data/query/lookup"),
    ("lj_unknown_member", ErrorCode::UnknownMember, "/sections/0/panels/0/data/query/lookup/hide"),
    ("lj_unknown_member_ref", ErrorCode::UnknownMember, "/sections/0/panels/0/data/query/lookup/ref"),
    ("lj_nested_lookup", ErrorCode::UnknownMember, "/sections/0/panels/0/data/query/lookup/lookup"),
    ("lj_bad_source_id", ErrorCode::BadFormat, "/sections/0/panels/0/data/query/lookup/source"),
    ("lj_empty_sql", ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup/sql"),
    ("lj_key_1025_bytes", ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup/key"),
    ("lj_key_empty", ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup/key"),
    ("lj_match_wrong_type", ErrorCode::WrongType, "/sections/0/panels/0/data/query/lookup/match"),
    ("lj_fields_wrong_type", ErrorCode::WrongType, "/sections/0/panels/0/data/query/lookup/fields"),
    ("lj_sql_wrong_type", ErrorCode::WrongType, "/sections/0/panels/0/data/query/lookup/sql"),
    ("lj_lookup_null", ErrorCode::WrongType, "/sections/0/panels/0/data/query/lookup"),
    ("lj_match_control_character", ErrorCode::BadFormat, "/sections/0/panels/0/data/query/lookup/match"),
    ("lj_fields_empty", ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup/fields"),
    ("lj_fields_17_names", ErrorCode::TooLarge, "/sections/0/panels/0/data/query/lookup/fields"),
    ("lj_fields_duplicate", ErrorCode::NotUnique, "/sections/0/panels/0/data/query/lookup/fields/1"),
    ("lj_fields_equals_match", ErrorCode::NotPermitted, "/sections/0/panels/0/data/query/lookup/fields/1"),
    ("lj_lookup_in_repeated_panel", ErrorCode::NotPermitted, "/sections/0/panels/0/data/query/lookup"),
    ("lj_lookup_in_repeated_section", ErrorCode::NotPermitted, "/sections/0/panels/0/data/query/lookup"),
    ("lj_ninth_counted_lookup", ErrorCode::OutOfRange, "/sections/0/panels/2/data/extra_queries/6/lookup"),
    ("lj_ninth_counted_query_lookup", ErrorCode::OutOfRange, "/sections/0/panels/2/data/query/lookup"),
    ("lj_variable_lookup", ErrorCode::UnknownMember, "/variables/0/lookup"),
    ("lj_annotation_lookup", ErrorCode::UnknownMember, "/annotations/0/lookup"),
];

#[test]
fn lj02_each_refusal_gives_its_one_error() {
    for (name, code, pointer) in REFUSALS {
        let bytes = std::fs::read(invalid_dir().join(format!("{name}.json"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        let e = validate(&bytes, None).unwrap_err();
        assert_eq!(e.len(), 1, "{name}: {e:#?}");
        assert_eq!((e[0].code, e[0].pointer.as_str()), (*code, *pointer), "{name}");
    }
}

#[test]
fn lj02_no_refusal_file_is_missing_from_the_table() {
    let mut files: Vec<String> = std::fs::read_dir(invalid_dir())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str().map(str::to_owned))
        .filter(|n| n.starts_with("lj_"))
        .collect();
    files.sort();
    let mut names: Vec<String> = REFUSALS.iter().map(|(n, _, _)| format!("{n}.json")).collect();
    names.sort();
    assert_eq!(files, names);
}

#[test]
fn lj02_a_name_of_1026_bytes_and_a_member_of_a_lookup_of_an_extra_item_are_refused() {
    // A name of 1,024 bytes counts bytes: 513 two-byte characters are 1,026 bytes.
    let mut v = base();
    lookup_of(&mut v)["fields"] = json!(["\u{e9}".repeat(513)]);
    let e = errors_of(&v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(
        (e[0].code, e[0].pointer.as_str()),
        (ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup/fields/0")
    );
    // An empty name, a name that is not text and a lookup that is not an object are the files `lj_key_empty`,
    // `lj_match_wrong_type`, `lj_fields_wrong_type`, `lj_sql_wrong_type` and `lj_lookup_null` of `REFUSALS`.
    // A lookup on an extra item has its own pointer.
    let mut v = base();
    v["sections"][0]["panels"][2]["data"]["extra_queries"][0]["lookup"]["extra"] = json!(1);
    let e = errors_of(&v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(
        (e[0].code, e[0].pointer.as_str()),
        (ErrorCode::UnknownMember, "/sections/0/panels/2/data/extra_queries/0/lookup/extra")
    );
}

#[test]
fn lj02_a_lookup_in_a_repeated_panel_names_its_pointer_on_an_extra_item_too() {
    // The rule of `repeat` reads each lookup of the panel, the ones of the extra items too.
    let v = serde_json::from_slice::<Value>(REPEATS).unwrap();
    let panel = v["sections"][0]["panels"][0].clone();
    let host_variable = v["variables"][0].clone();
    let mut p = panel;
    p["data"]["extra_queries"] = json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"],
        "lookup": {"source": "prod", "sql": ["SELECT 1 WHERE k IN ($__keys)"], "key": "k", "match": "k", "fields": ["v"]}}]);
    let mut w = base();
    w["variables"] = json!([host_variable]);
    w["sections"][0]["panels"] = json!([p]);
    let e = errors_of(&w);
    let got: Vec<_> = e.iter().map(|x| (x.code, x.pointer.as_str())).collect();
    // The panel has `extra_queries` and a lookup, and it repeats: the rule 8 of 4.15a gives its error first.
    assert!(got.contains(&(ErrorCode::NotPermitted, "/sections/0/panels/0/data/extra_queries/0/lookup")), "{got:?}");
    assert!(got.contains(&(ErrorCode::NotPermitted, "/sections/0/panels/0/data/extra_queries")), "{got:?}");
}

#[test]
fn lj02_an_adhoc_variable_has_no_lookup() {
    // 4.25b, rule 8: the member is unknown in each of these places. A variable and an annotation are the files
    // `lj_variable_lookup` and `lj_annotation_lookup` of `REFUSALS`.
    let lookup = json!({"source": "a", "sql": ["SELECT $__keys"], "key": "k", "match": "k", "fields": ["v"]});
    let adhoc: Value = serde_json::from_slice(include_bytes!("../../../tests/fixtures/dashboards/adhoc.json")).unwrap();
    let index = adhoc["variables"].as_array().unwrap().iter().position(|x| x["kind"] == "adhoc").unwrap();
    let mut v = adhoc;
    v["variables"][index]["lookup"] = lookup;
    let e = errors_of(&v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].code, e[0].pointer.clone()), (ErrorCode::UnknownMember, format!("/variables/{index}/lookup")));
}

#[test]
fn lj02_a_reuse_panel_has_no_lookup_member() {
    // A `reuse` panel has no query, so `data.reuse` has no member `lookup`.
    let mut v = base();
    v["sections"][0]["panels"][2]["data"] = json!({"reuse": {"panel": 1, "with_transforms": true, "lookup": {}}});
    let e = errors_of(&v);
    assert!(
        e.iter().any(|x| x.code == ErrorCode::UnknownMember && x.pointer.ends_with("/data/reuse/lookup")),
        "{e:#?}"
    );
}

// ------------------------------------------------------------------ LJ03

fn stat_panel(id: u32, y: u32, extra: usize, lookup_on_query: bool) -> Value {
    let lookup = json!({"source": "prod", "sql": ["SELECT 1 WHERE k IN ($__keys)"], "key": "k", "match": "k",
        "fields": ["v"]});
    let mut query = json!({"source": "prod", "format": "table", "sql": ["SELECT 1"],
        "min_interval": null, "max_data_points": null});
    if lookup_on_query {
        query["lookup"] = lookup;
    }
    let mut data = json!({"query": query});
    if extra > 0 {
        let items: Vec<Value> = (0..extra)
            .map(|i| json!({"ref": format!("R{i}"), "source": "prod", "format": "table", "sql": ["SELECT 1"]}))
            .collect();
        data["extra_queries"] = json!(items);
    }
    json!({
        "id": id, "type": "stat", "title": "P", "description": "", "transparent": false,
        "grid": {"x": 0, "y": y, "w": 24, "h": 1}, "data": data, "transforms": [],
        "fields": {"defaults": {}, "overrides": []},
        "options": {"reduce": {"calc": "last_not_null", "fields": null, "values": false}, "color_mode": "value",
            "graph_mode": "none", "text_mode": "auto", "orientation": "auto"},
        "links": []
    })
}

fn with_panels(panels: Vec<Value>) -> Value {
    let mut v: Value = serde_json::from_slice(MINIMAL).unwrap();
    v["sections"][0]["panels"] = json!(panels);
    v
}

/// 49 panels of 8 queries, one panel of 7 (`data.query` with a lookup and 5 items), then one panel `last`.
fn four_hundred(last_has_lookup: bool) -> Value {
    assert_eq!(MAX_QUERIES, 400);
    let mut panels: Vec<Value> = (0..49).map(|i| stat_panel(i + 1, i, 7, false)).collect();
    // `data.query`, its lookup and 5 items: 7 counted queries.
    panels.push(stat_panel(50, 49, 5, true));
    panels.push(stat_panel(51, 50, 0, last_has_lookup));
    with_panels(panels)
}

#[test]
fn lj03_a_lookup_counts_as_a_query_in_the_panel_and_in_the_document() {
    assert_eq!(MAX_QUERIES_PER_PANEL, 8);
    // 49 x 8 + 7 + 1 = 400 counted queries, one lookup among them: valid.
    let v = four_hundred(false);
    assert!(errors_of(&v).is_empty(), "{:#?}", errors_of(&v));
    // One more lookup on the last panel makes 401: `too_large` at /sections, as the cap of 4.15a rule 6 gives.
    let e = errors_of(&four_hundred(true));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::TooLarge, "/sections"));
    // A panel with `data.query`, 6 items and a lookup has 8 counted queries: valid. With a seventh item, the
    // queries fill the cap (8), so the lookup is the ninth: the error is at its pointer (4.25b, rule 4).
    let mut p = stat_panel(1, 0, 6, true);
    assert!(errors_of(&with_panels(vec![p.clone()])).is_empty());
    p["data"]["extra_queries"]
        .as_array_mut()
        .unwrap()
        .push(json!({"ref": "R6", "source": "prod", "format": "table", "sql": ["SELECT 1"]}));
    let e = errors_of(&with_panels(vec![p]));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(
        (e[0].code, e[0].pointer.as_str()),
        (ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup"),
        "the queries count first, so the error is on the lookup"
    );
    assert!(e[0].message.contains("a lookup counts as a query"), "{}", e[0].message);
}

#[test]
fn lj03_the_message_of_the_ninth_counted_query_says_that_a_lookup_counts_as_a_query() {
    let bytes = std::fs::read(invalid_dir().join("lj_ninth_counted_lookup.json")).unwrap();
    let e = validate(&bytes, None).unwrap_err();
    assert!(e[0].message.contains("a lookup counts as a query"), "{}", e[0].message);
    // Each lookup above the cap has its own error, in the order of the queries: the lookup of `data.query` first.
    let mut v: Value = serde_json::from_slice(&bytes).unwrap();
    v["sections"][0]["panels"][2]["data"]["query"]["lookup"] = json!({"source": "a", "sql": ["SELECT $__keys"],
        "key": "k", "match": "k", "fields": ["v"]});
    let got: Vec<_> = errors_of(&v).into_iter().map(|e| (e.code, e.pointer)).collect();
    assert_eq!(
        got,
        [
            (ErrorCode::OutOfRange, "/sections/0/panels/2/data/query/lookup".to_owned()),
            (ErrorCode::OutOfRange, "/sections/0/panels/2/data/extra_queries/6/lookup".to_owned()),
        ]
    );
}

#[test]
fn lj03_the_queries_count_before_the_lookups() {
    // `data.query` and 4 items are 5 queries. Five lookups follow, in the order of their queries. The lookups
    // 1 to 3 are the queries 6 to 8. The lookups 4 and 5 are above the cap: the items 2 and 3.
    // A count in document order would stop at the item 3 itself, not at its lookup.
    let mut p = stat_panel(1, 0, 4, true);
    let lookup = p["data"]["query"]["lookup"].clone();
    for i in 0..4 {
        p["data"]["extra_queries"][i]["lookup"] = lookup.clone();
    }
    let got: Vec<_> = errors_of(&with_panels(vec![p.clone()])).into_iter().map(|e| (e.code, e.pointer)).collect();
    assert_eq!(
        got,
        [
            (ErrorCode::OutOfRange, "/sections/0/panels/0/data/extra_queries/2/lookup".to_owned()),
            (ErrorCode::OutOfRange, "/sections/0/panels/0/data/extra_queries/3/lookup".to_owned()),
        ]
    );
    // Three lookups make 8 queries: valid.
    p["data"]["extra_queries"][2].as_object_mut().unwrap().remove("lookup");
    p["data"]["extra_queries"][3].as_object_mut().unwrap().remove("lookup");
    assert!(errors_of(&with_panels(vec![p])).is_empty());
}

#[test]
fn lj03_a_lookup_of_a_hidden_query_counts() {
    // 4.25b, rule 7: a hidden lookup counts in rule 4. `data.query` and 7 items fill the 8 of the panel.
    let mut p = stat_panel(1, 0, 7, false);
    p["data"]["query"]["hide"] = json!(true);
    assert!(errors_of(&with_panels(vec![p.clone()])).is_empty());
    p["data"]["query"]["lookup"] =
        json!({"source": "prod", "sql": ["SELECT 1 WHERE k IN ($__keys)"], "key": "k", "match": "k", "fields": ["v"]});
    let e = errors_of(&with_panels(vec![p]));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::OutOfRange, "/sections/0/panels/0/data/query/lookup"));
}

// ------------------------------------------------------------------ LJ17

fn names_of(v: &Value) -> DocumentNames {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    DocumentNames::of(doc.document())
}

#[test]
fn lj17_the_variable_names_of_a_query_are_the_union_of_its_text_and_its_lookup_text() {
    let repeats: Value = serde_json::from_slice(REPEATS).unwrap();
    let custom = repeats["variables"][0].clone();
    let variables: Vec<Value> = ["alpha", "beta", "gamma", "delta"]
        .iter()
        .map(|n| {
            let mut x = custom.clone();
            x["name"] = json!(n);
            x
        })
        .collect();
    let mut v = base();
    v["variables"] = json!(variables);
    // A: beta, then alpha. B: the reserved name (no variable has it), gamma, then alpha (a duplicate).
    let q = &mut v["sections"][0]["panels"][0]["data"]["query"];
    q["sql"] = json!(["SELECT user_id, count() AS orders FROM t WHERE a = $beta AND b = $alpha GROUP BY user_id"]);
    q["lookup"]["sql"] =
        json!(["{\"collection\":\"users\",\"find\":{\"filter\":{\"user_id\":{\"$in\":\"${__keys:json_number}\"},\
        \"g\":\"$gamma\",\"a\":\"$alpha\"}}}"]);
    // A name used in B only is in the list of the query. Panel 2 has no use of `delta`, so its list is empty.
    let names = names_of(&v);
    let (id, lists) = &names.panels[0];
    assert_eq!(*id, 1);
    assert_eq!(lists, &[vec!["beta".to_owned(), "alpha".to_owned(), "gamma".to_owned()]]);
    // The member `names` of the answer (6.14) shows the same lists.
    let json = names.to_json();
    assert!(json.contains("\"1\":[[\"beta\",\"alpha\",\"gamma\"]]"), "{json}");
    // A variable that only B uses is a name of the query: the slot is dirty when it changes (9.8d rule 5).
    let mut w = v.clone();
    w["sections"][0]["panels"][0]["data"]["query"]["sql"] = json!(["SELECT user_id, 1 FROM t"]);
    assert_eq!(names_of(&w).panels[0].1, [vec!["gamma".to_owned(), "alpha".to_owned()]]);
    // A lookup on an extra item adds its names to the list of that item, not to the list of `data.query`.
    let mut x = v.clone();
    x["sections"][0]["panels"][2]["data"]["extra_queries"][0]["lookup"]["sql"] =
        json!(["SELECT k, v FROM r WHERE k IN ($__keys) AND d = $delta"]);
    let lists = &names_of(&x).panels[2].1;
    assert_eq!(lists.len(), 2);
    assert!(lists[0].is_empty());
    assert_eq!(lists[1], ["delta"]);
    // Without the lookup, the name of B is not in the list: the check fails on the old code.
    let mut y = v;
    y["sections"][0]["panels"][0]["data"]["query"]["lookup"]["sql"] = json!(["SELECT k FROM r WHERE k IN ($__keys)"]);
    assert_eq!(names_of(&y).panels[0].1, [vec!["beta".to_owned(), "alpha".to_owned()]]);
}

#[test]
fn lj17_a_hidden_query_with_a_lookup_has_its_array_of_names() {
    let mut custom: Value = serde_json::from_slice::<Value>(REPEATS).unwrap()["variables"][0].clone();
    custom["name"] = json!("gamma");
    let mut v = base();
    v["variables"] = json!([custom]);
    let q = &mut v["sections"][0]["panels"][0]["data"]["query"];
    q["hide"] = json!(true);
    q["lookup"]["sql"] = json!(["SELECT k, v FROM r WHERE k IN ($__keys) AND g = $gamma"]);
    // The hidden query does not run, but its array holds the name that only its lookup uses (6.14).
    let names = names_of(&v);
    assert_eq!(names.panels[0], (1, vec![vec!["gamma".to_owned()]]));
}

// ------------------------------------------------------------------ LJ18

#[test]
fn lj18_the_sql_texts_give_the_lookup_text_with_its_owner_pointer_and_source() {
    let doc = validate(FIXTURE, None).unwrap();
    let texts = doc.document().sql_texts();
    let list: Vec<(&str, SqlOwner<'_>, &str, bool)> =
        texts.iter().map(|t| (t.pointer.as_str(), t.owner, t.source.as_str(), t.with_lookup)).collect();
    assert_eq!(
        list,
        [
            ("/sections/0/panels/0/data/query/sql", SqlOwner::Panel { id: 1 }, "events", true),
            ("/sections/0/panels/0/data/query/lookup/sql", SqlOwner::Lookup { id: 1, query: 0 }, "accounts", false),
            ("/sections/0/panels/1/data/query/sql", SqlOwner::Panel { id: 2 }, "events", true),
            ("/sections/0/panels/1/data/query/lookup/sql", SqlOwner::Lookup { id: 2, query: 0 }, "refdata", false),
            ("/sections/0/panels/2/data/query/sql", SqlOwner::Panel { id: 3 }, "events", false),
            ("/sections/0/panels/2/data/extra_queries/0/sql", SqlOwner::Panel { id: 3 }, "events", true),
            (
                "/sections/0/panels/2/data/extra_queries/0/lookup/sql",
                SqlOwner::Lookup { id: 3, query: 1 },
                "refdata",
                false
            ),
        ]
    );
    let lookup_text = &texts[1];
    assert_eq!(lookup_text.line_pointer(0), "/sections/0/panels/0/data/query/lookup/sql/0");
    assert_eq!(
        lookup_text.text(),
        doc.document().panels().next().map_or(String::new(), |(_, p)| match &p.data {
            PanelData::Query(q) => q.lookup.as_ref().unwrap().sql_text(),
            _ => String::new(),
        })
    );
    // A document with no lookup has `with_lookup` false on every text.
    let plain = validate(QUERIES, None).unwrap();
    assert!(plain.document().sql_texts().iter().all(|t| !t.with_lookup));
    // A hidden query keeps its lookup text in the list: a save of a text is the power to run it (D168).
    let mut v = base();
    v["sections"][0]["panels"][0]["data"]["query"]["hide"] = json!(true);
    let doc = validate(&serde_json::to_vec(&v).unwrap(), None).unwrap();
    assert!(doc.document().sql_texts().iter().any(|t| matches!(t.owner, SqlOwner::Lookup { id: 1, query: 0 })));
}

// ------------------------------------------------------------------ LJ20

/// A seeded generator (splitmix64): a seed gives the same documents on each platform (16.4).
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

    fn percent(&mut self, p: u64) -> bool {
        self.next() % 100 < p
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// The pieces of a name or of a line: quote marks, a backslash, blanks, a `$`, and characters of 2, 3 and 4 bytes.
const PIECES: &[&str] =
    &["a", "Z", "_", "0", " ", "\t", "\"", "\\", "/", "$", "{", "}", ".", "\u{e9}", "\u{2028}", "\u{1f600}"];

/// A name of 1 to 1,024 bytes with no control character (4.25b, rule 2).
fn random_name(rng: &mut Rng) -> String {
    if rng.percent(3) {
        return "n".repeat(1024);
    }
    let mut name: String = (0..1 + rng.below(12)).map(|_| rng.pick(PIECES)).filter(|p| *p != "\t").collect();
    if name.is_empty() {
        name.push('k');
    }
    name
}

/// The lines of a text: each line is valid for 4.16, and the text names `$__keys`.
fn random_sql(rng: &mut Rng) -> Value {
    let mut lines: Vec<String> = (0..1 + rng.below(3))
        .map(|_| {
            let tail: String =
                (0..rng.below(20)).map(|_| rng.pick(PIECES)).filter(|p| *p != "$" && *p != "\u{2028}").collect();
            format!("SELECT k, v FROM t WHERE x = '{tail}'")
        })
        .collect();
    lines.push(rng.pick(&["AND k IN ($__keys)", "AND k IN (${__keys:csv})", "\"${__keys:json}\""]).to_owned());
    json!(lines)
}

fn random_lookup(rng: &mut Rng) -> Value {
    let matched = random_name(rng);
    let mut fields: Vec<String> = Vec::new();
    let count = if rng.percent(10) { 16 } else { 1 + rng.below(16) };
    while fields.len() < count {
        let name = random_name(rng);
        if name != matched && !fields.contains(&name) {
            fields.push(name);
        }
    }
    json!({"source": rng.pick(&["accounts", "refdata", "events", "s-2"]), "sql": random_sql(rng),
        "key": random_name(rng), "match": matched, "fields": fields})
}

/// A document with 0 to 8 lookups on 1 panel or more, and the count of its lookups.
fn random_document(rng: &mut Rng) -> (Value, usize) {
    let lookups = rng.below(9);
    // Each panel has `data.query` and 0 to 3 items. A query holds one lookup at most, and a panel of n queries has
    // room for n lookups in its 8 (4.25b, rule 4). More panels come until the room holds the lookups.
    let mut slots: Vec<Vec<bool>> = (0..1 + rng.below(4)).map(|_| vec![false; 1 + rng.below(4)]).collect();
    while slots.iter().map(Vec::len).sum::<usize>() < lookups {
        slots.push(vec![false; 1 + rng.below(4)]);
    }
    let mut placed = 0;
    while placed < lookups {
        let p = rng.below(slots.len());
        let q = rng.below(slots[p].len());
        if !slots[p][q] {
            slots[p][q] = true;
            placed += 1;
        }
    }
    let panels: Vec<Value> = slots
        .iter()
        .enumerate()
        .map(|(i, queries)| {
            let mut panel = stat_panel(i as u32 + 1, i as u32, queries.len() - 1, false);
            for (q, has_lookup) in queries.iter().enumerate() {
                let query =
                    if q == 0 { &mut panel["data"]["query"] } else { &mut panel["data"]["extra_queries"][q - 1] };
                // A hidden query keeps its lookup (4.25b, rule 7). A `false` stays out of the canonical bytes.
                if rng.percent(20) {
                    query["hide"] = json!(true);
                }
                if *has_lookup {
                    query["lookup"] = random_lookup(rng);
                }
            }
            panel
        })
        .collect();
    (with_panels(panels), lookups)
}

/// Writes a text as JSON. A character may be an escape `\uXXXX`, with a pair of surrogates above the plane 0.
fn write_text(rng: &mut Rng, text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str(if rng.percent(50) { "\\\\" } else { "\\u005c" }),
            '/' if rng.percent(50) => out.push_str("\\/"),
            c if (c as u32) < 0x20 || (!c.is_ascii() && rng.percent(50)) => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Writes a value as JSON with the members of each object in a random order and random blanks between the tokens.
fn write_random(rng: &mut Rng, v: &Value, out: &mut String) {
    let blank = |rng: &mut Rng, out: &mut String| out.push_str(rng.pick(&["", "", " ", "\n", "\t", "  \r\n"]));
    match v {
        Value::Object(map) => {
            let mut members: Vec<(&String, &Value)> = map.iter().collect();
            for i in (1..members.len()).rev() {
                members.swap(i, rng.below(i + 1));
            }
            out.push('{');
            for (i, (name, value)) in members.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                blank(rng, out);
                write_text(rng, name, out);
                blank(rng, out);
                out.push(':');
                blank(rng, out);
                write_random(rng, value, out);
                blank(rng, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                blank(rng, out);
                write_random(rng, item, out);
                blank(rng, out);
            }
            out.push(']');
        }
        Value::String(text) => write_text(rng, text, out),
        other => out.push_str(&other.to_string()),
    }
}

fn lookups_of(doc: &hune_core::document::CanonicalDocument) -> usize {
    doc.document()
        .panels()
        .map(|(_, p)| match &p.data {
            PanelData::Query(q) => q.queries().iter().filter(|v| v.lookup.is_some()).count(),
            _ => 0,
        })
        .sum()
}

#[test]
fn lj20_a_second_parse_of_the_canonical_bytes_of_1000_random_documents_gives_the_same_bytes() {
    let mut rng = Rng(0x4C4A_3230);
    let mut counts = [0usize; 9];
    for case in 0..1000 {
        let (value, lookups) = random_document(&mut rng);
        counts[lookups] += 1;
        let mut input = String::new();
        write_random(&mut rng, &value, &mut input);
        let doc = validate(input.as_bytes(), None).unwrap_or_else(|e| panic!("case {case}: {e:#?}\n{input}"));
        let again = validate(doc.bytes(), None).unwrap_or_else(|e| panic!("case {case}: {e:#?}"));
        assert_eq!(again.bytes(), doc.bytes(), "case {case}: a second parse changes the bytes");
        assert_eq!(again.etag(), doc.etag(), "case {case}");
        // The canonical bytes hold the value of the input and each of its lookups.
        let canonical: Value = serde_json::from_slice(doc.bytes()).unwrap();
        assert_eq!(canonical, value, "case {case}");
        assert_eq!((lookups_of(&doc), lookups_of(&again)), (lookups, lookups), "case {case}");
    }
    // Each count of lookups from 0 to 8 occurs.
    assert!(counts.iter().all(|n| *n > 50), "{counts:?}");
}

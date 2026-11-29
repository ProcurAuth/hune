// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel type `treemap` (4.33j): the closed options, their ranges, the canonical order, the frame of one query,
//! the members that are not for this type, and the example of the specification.

use hune_core::document::{PanelOptions, PanelType, TextEnum, TreemapOptions, TreemapTiling, validate};
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::limits::{MAX_LABEL_FIELDS, MAX_VALUE_BYTES};
use serde_json::{Value, json};

const P: &str = "/sections/0/panels/0";
const DOC_FORMAT: &str = include_str!("../../../docs/02-format-and-storage.md");

fn options() -> Value {
    json!({
        "tiling": "squarify", "label_field": null, "size_field": null, "color_field": null, "group_field": null,
        "label_fields": [], "path_separator": null
    })
}

fn treemap_panel(id: u32, options: Value) -> Value {
    json!({
        "id": id, "type": "treemap", "title": "Tiles", "description": "", "transparent": false,
        "grid": {"x": 0, "y": 0, "w": 12, "h": 9},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT name, size FROM t.sizes"], "min_interval": null, "max_data_points": null}},
        "transforms": [], "fields": {"defaults": {}, "overrides": []}, "options": options, "links": []
    })
}

fn table_panel(id: u32, y: u32) -> Value {
    json!({
        "id": id, "type": "table", "title": "Table", "description": "", "transparent": false,
        "grid": {"x": 0, "y": y, "w": 12, "h": 8},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT 1"], "min_interval": null, "max_data_points": null}},
        "transforms": [], "fields": {"defaults": {}, "overrides": []}, "options": {"show_header": true, "sort": []}, "links": []
    })
}

fn doc_of(panels: Vec<Value>) -> Value {
    json!({
        "format_version": 3, "uid": "tree-doc", "title": "Tree", "description": "", "tags": [],
        "time": {"from": "now-6h", "to": "now", "timezone": "utc", "refresh": null},
        "cursor_sync": "off", "links": [], "variables": [],
        "sections": [{"title": null, "collapsed": false, "panels": panels}]
    })
}

fn errors_of(v: &Value) -> Vec<ValidationError> {
    validate(&serde_json::to_vec(v).unwrap(), None).err().unwrap_or_default()
}

fn expect(v: &Value, pointer: &str, code: ErrorCode) {
    let e = errors_of(v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].pointer.as_str(), e[0].code), (pointer, code), "{e:#?}");
}

fn with(member: &str, value: Value) -> Value {
    let mut o = options();
    o[member] = value;
    doc_of(vec![treemap_panel(1, o)])
}

fn typed(v: &Value) -> TreemapOptions {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &doc.document().sections[0].panels[0];
    assert_eq!(p.panel_type, PanelType::Treemap);
    match &p.options {
        PanelOptions::Treemap(o) => o.clone(),
        other => panic!("not a treemap: {other:?}"),
    }
}

#[test]
fn the_new_panel_is_valid_and_keeps_its_values() {
    assert_eq!(PanelType::Treemap.as_str(), "treemap");
    let o = typed(&doc_of(vec![treemap_panel(1, options())]));
    assert_eq!(o.tiling, TreemapTiling::Squarify);
    assert_eq!((o.label_field, o.size_field, o.color_field, o.group_field), (None, None, None, None));
    assert!(o.label_fields.is_empty());
    assert_eq!(o.path_separator, None);
    let full = json!({
        "tiling": "slice_dice", "label_field": "L", "size_field": "S", "color_field": "C", "group_field": "G",
        "label_fields": ["a", "b"], "path_separator": "::"
    });
    let o = typed(&doc_of(vec![treemap_panel(1, full)]));
    assert_eq!(o.tiling, TreemapTiling::SliceDice);
    assert_eq!(o.label_field.as_deref(), Some("L"));
    assert_eq!(o.size_field.as_deref(), Some("S"));
    assert_eq!(o.color_field.as_deref(), Some("C"));
    assert_eq!(o.group_field.as_deref(), Some("G"));
    assert_eq!(o.label_fields, ["a", "b"]);
    assert_eq!(o.path_separator.as_deref(), Some("::"));
}

#[test]
fn the_canonical_form_has_the_order_of_the_table() {
    // An input in another order gives the canonical order of 4.33j.
    let o = json!({
        "path_separator": "/", "label_fields": ["x", "y"], "group_field": "G", "color_field": "C",
        "size_field": "S", "label_field": "L", "tiling": "binary"
    });
    let doc = validate(&serde_json::to_vec(&doc_of(vec![treemap_panel(1, o)])).unwrap(), None).unwrap();
    let text = String::from_utf8(doc.bytes().to_vec()).unwrap();
    let order = [
        "\"tiling\": \"binary\"",
        "\"label_field\": \"L\"",
        "\"size_field\": \"S\"",
        "\"color_field\": \"C\"",
        "\"group_field\": \"G\"",
        "\"label_fields\"",
        "\"x\"",
        "\"y\"",
        "\"path_separator\": \"/\"",
    ];
    let mut from = 0;
    for part in order {
        let at = text[from..].find(part).unwrap_or_else(|| panic!("{part} after {from}: {text}"));
        from += at + part.len();
    }
    // Each member is written, also at its default (rule 1: no omitted default). The bytes are stable (4.38).
    let again = validate(doc.bytes(), None).unwrap();
    assert_eq!(again.bytes(), doc.bytes());
    let new = validate(&serde_json::to_vec(&doc_of(vec![treemap_panel(1, options())])).unwrap(), None).unwrap();
    let new_text = String::from_utf8(new.bytes().to_vec()).unwrap();
    for part in
        ["\"tiling\": \"squarify\"", "\"label_field\": null", "\"label_fields\": []", "\"path_separator\": null"]
    {
        assert!(new_text.contains(part), "{part}: {new_text}");
    }
}

#[test]
fn each_range_has_its_bounds() {
    // The four names: 1 to 1024 bytes, or null.
    let at_limit = "a".repeat(MAX_VALUE_BYTES);
    for member in ["label_field", "size_field", "color_field", "group_field"] {
        assert!(errors_of(&with(member, json!("x"))).is_empty(), "{member}");
        assert!(errors_of(&with(member, json!(at_limit))).is_empty(), "{member}");
        expect(&with(member, json!("")), &format!("{P}/options/{member}"), ErrorCode::OutOfRange);
        expect(
            &with(member, json!("a".repeat(MAX_VALUE_BYTES + 1))),
            &format!("{P}/options/{member}"),
            ErrorCode::OutOfRange,
        );
        expect(&with(member, json!(3)), &format!("{P}/options/{member}"), ErrorCode::WrongType);
    }
    // The separator: 1 to 16 characters, counted as characters and not as bytes.
    for ok in ["/", "::", &"é".repeat(16), &"/".repeat(16)] {
        assert!(errors_of(&with("path_separator", json!(ok))).is_empty(), "{ok}");
    }
    for bad in [json!(""), json!("é".repeat(17)), json!("/".repeat(17))] {
        expect(&with("path_separator", bad), &format!("{P}/options/path_separator"), ErrorCode::OutOfRange);
    }
    expect(&with("path_separator", json!(1)), &format!("{P}/options/path_separator"), ErrorCode::WrongType);
    // The extra labels: 0 to 16 items of 1 to 1024 bytes, no two equal.
    let names = |n: usize| Value::Array((0..n).map(|i| json!(format!("f{i}"))).collect());
    assert_eq!(MAX_LABEL_FIELDS, 16);
    for n in [0, 1, MAX_LABEL_FIELDS] {
        assert!(errors_of(&with("label_fields", names(n))).is_empty(), "{n}");
    }
    expect(
        &with("label_fields", names(MAX_LABEL_FIELDS + 1)),
        &format!("{P}/options/label_fields"),
        ErrorCode::TooLarge,
    );
    expect(&with("label_fields", json!(["a", "b", "a"])), &format!("{P}/options/label_fields/2"), ErrorCode::NotUnique);
    expect(&with("label_fields", json!([""])), &format!("{P}/options/label_fields/0"), ErrorCode::OutOfRange);
    expect(&with("label_fields", json!("a")), &format!("{P}/options/label_fields"), ErrorCode::WrongType);
}

#[test]
fn the_five_tilings_are_valid_and_another_text_is_not() {
    for t in ["squarify", "binary", "slice", "dice", "slice_dice"] {
        assert!(errors_of(&with("tiling", json!(t))).is_empty(), "{t}");
        assert_eq!(typed(&with("tiling", json!(t))).tiling.as_str(), t);
    }
    for bad in ["treemapSquarify", "Squarify", "slicedice", "slice-dice", ""] {
        expect(&with("tiling", json!(bad)), &format!("{P}/options/tiling"), ErrorCode::BadFormat);
    }
    expect(&with("tiling", json!(1)), &format!("{P}/options/tiling"), ErrorCode::WrongType);
}

#[test]
fn the_options_are_closed_and_each_member_is_necessary() {
    for key in ["label", "size_by", "separator", "tooltip", "legend", "padding", "colour_field"] {
        let mut o = options();
        o.as_object_mut().unwrap().insert(key.to_owned(), json!("x"));
        expect(&doc_of(vec![treemap_panel(1, o)]), &format!("{P}/options/{key}"), ErrorCode::UnknownMember);
    }
    for key in ["tiling", "label_field", "size_field", "color_field", "group_field", "label_fields", "path_separator"] {
        let mut o = options();
        o.as_object_mut().unwrap().remove(key);
        expect(&doc_of(vec![treemap_panel(1, o)]), &format!("{P}/options"), ErrorCode::MissingMember);
    }
    // The options of a panel of another type are not for a treemap.
    let e = errors_of(&doc_of(vec![treemap_panel(1, json!({}))]));
    assert_eq!(e.len(), 7, "{e:#?}");
    assert!(e.iter().all(|e| e.code == ErrorCode::MissingMember && e.pointer == format!("{P}/options")), "{e:#?}");
    // A duplicate member is refused at the parse.
    let text = serde_json::to_string(&doc_of(vec![treemap_panel(1, options())])).unwrap();
    let dup = text.replacen("\"tiling\":\"squarify\"", "\"tiling\":\"squarify\",\"tiling\":\"binary\"", 1);
    let e = validate(dup.as_bytes(), None).err().unwrap_or_default();
    assert!(
        e.iter().any(|e| e.code == ErrorCode::DuplicateMember && e.pointer == format!("{P}/options/tiling")),
        "{e:#?}"
    );
}

#[test]
fn a_type_name_with_one_more_letter_is_refused() {
    for name in ["treemaps", "tree_map", "Treemap", "treema"] {
        let mut p = treemap_panel(1, options());
        p["type"] = json!(name);
        let e = errors_of(&doc_of(vec![p]));
        assert!(e.iter().any(|e| e.pointer == format!("{P}/type") && e.code == ErrorCode::BadFormat), "{name}: {e:#?}");
    }
}

#[test]
fn a_treemap_draws_the_frame_of_one_query() {
    let mut p = treemap_panel(1, options());
    p["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "hide": false}]);
    expect(&doc_of(vec![p]), &format!("{P}/data/extra_queries"), ErrorCode::NotPermitted);
    // A reuse names a source with one query (4.15, rule 6).
    let mut source = table_panel(1, 0);
    source["data"]["extra_queries"] = json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 2"]}]);
    let mut reuse = treemap_panel(2, options());
    reuse["grid"]["y"] = json!(8);
    reuse["data"] = json!({"reuse": {"panel": 1, "with_transforms": false}});
    expect(
        &doc_of(vec![source.clone(), reuse.clone()]),
        "/sections/0/panels/1/data/reuse/panel",
        ErrorCode::BadReference,
    );
    source["data"].as_object_mut().unwrap().remove("extra_queries");
    assert!(errors_of(&doc_of(vec![source, reuse])).is_empty());
}

#[test]
fn the_members_of_a_series_and_of_a_table_are_not_for_a_treemap() {
    for (member, value) in [
        ("draw", json!("line")),
        ("line_width", json!(2)),
        ("fill_opacity", json!(10)),
        ("show_points", json!("auto")),
        ("point_size", json!(5)),
        ("line_dash", json!("dash")),
        ("transform", json!("none")),
        ("axis_placement", json!("auto")),
        ("axis_label", json!("x")),
        ("soft_min", json!(0)),
        ("soft_max", json!(1)),
        ("line_dash_array", json!([1, 2])),
        ("axis_width", json!(10)),
        ("axis_color", json!("text")),
        ("axis_centered_zero", json!(true)),
        ("axis_border", json!(true)),
        ("worse_when", json!("high")),
        ("axis_grid", json!(true)),
        ("width", json!(100)),
        ("align", json!("left")),
        ("cell", json!({"type": "auto"})),
        ("filterable", json!(true)),
        ("hidden", json!(true)),
        ("footer", json!({"show": false})),
        ("inspect", json!(true)),
    ] {
        let mut p = treemap_panel(1, options());
        // `draw` and four other members are valid in an override only: use an override for all, to test one place.
        p["fields"]["overrides"] = json!([{"match": {"by": "name", "value": "v"}, "set": {member: value}}]);
        let e = errors_of(&doc_of(vec![p]));
        assert_eq!(e.len(), 1, "{member}: {e:#?}");
        assert_eq!(e[0].code, ErrorCode::NotPermitted, "{member}");
    }
    // The members that every type has are valid.
    let mut p = treemap_panel(1, options());
    p["fields"]["defaults"] = json!({
        "unit": "bytes", "decimals": 1, "min": 0, "max": 10, "color": {"mode": "continuous_blues", "fixed": null},
        "thresholds": {"mode": "absolute", "steps": [{"value": null, "color": "green"}, {"value": 80, "color": "red"}]},
        "mappings": [{"kind": "value", "value": "1", "text": "one", "color": null}], "links": [{"title": "t", "url": "/d/x", "target_blank": false}], "display_name": "n", "no_value": "-"
    });
    let e = errors_of(&doc_of(vec![p]));
    assert!(e.is_empty(), "{e:#?}");
}

#[test]
fn a_treemap_has_the_format_table() {
    let mut p = treemap_panel(1, options());
    p["data"]["query"]["format"] = json!("time_series");
    expect(&doc_of(vec![p]), &format!("{P}/data/query/format"), ErrorCode::NotPermitted);
    let mut p = treemap_panel(1, options());
    p["data"]["query"]["format"] = json!("logs");
    expect(&doc_of(vec![p]), &format!("{P}/data/query/format"), ErrorCode::NotPermitted);
    // Another type keeps the format time_series.
    let mut p = table_panel(1, 0);
    p["data"]["query"]["format"] = json!("time_series");
    assert!(!errors_of(&doc_of(vec![p])).iter().any(|e| e.pointer.ends_with("/data/query/format")));
}

/// The panel of the example of 4.33j.
fn spec_example() -> Value {
    let from = DOC_FORMAT.find("### 4.33j Panel type `treemap`").expect("section 4.33j");
    let rest = &DOC_FORMAT[from..];
    let open = rest.find("```json\n").expect("the example") + "```json\n".len();
    let close = rest[open..].find("\n```").expect("the end of the example");
    serde_json::from_str(&rest[open..open + close]).expect("the example is JSON")
}

#[test]
fn the_example_of_the_specification_is_valid() {
    let doc = doc_of(vec![spec_example()]);
    let o = typed(&doc);
    assert_eq!(o.tiling, TreemapTiling::Squarify);
    assert_eq!(o.label_field.as_deref(), Some("table"));
    assert_eq!(o.size_field.as_deref(), Some("size"));
    assert_eq!(o.color_field.as_deref(), Some("ratio"));
    assert_eq!(o.group_field.as_deref(), Some("database"));
    assert_eq!(o.label_fields, ["ratio"]);
    assert_eq!(o.path_separator, None);
}

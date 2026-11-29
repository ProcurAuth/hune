// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel type `service_graph` (4.33k): the closed options, the names, the canonical order, the format of the
//! query, the frame of one query and the field settings.

use hune_core::document::{PanelOptions, PanelType, ServiceGraphOptions, TextEnum, validate};
use hune_core::error::{ErrorCode, ValidationError};
use serde_json::{Value, json};

const P: &str = "/sections/0/panels/0";

fn options() -> Value {
    json!({"source_field": null, "target_field": null, "color_field": null, "label_field": null})
}

fn graph_panel(options: Value) -> Value {
    json!({
        "id": 1, "type": "service_graph", "title": "Calls", "description": "", "transparent": false,
        "grid": {"x": 0, "y": 0, "w": 12, "h": 9},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT a AS source, b AS target, n FROM calls"], "min_interval": null, "max_data_points": null}},
        "transforms": [], "fields": {"defaults": {}, "overrides": []}, "options": options, "links": []
    })
}

fn doc_of(panel: Value) -> Value {
    json!({
        "format_version": 3, "uid": "graph-doc", "title": "Graph", "description": "", "tags": [],
        "time": {"from": "now-6h", "to": "now", "timezone": "utc", "refresh": null},
        "cursor_sync": "off", "links": [], "variables": [],
        "sections": [{"title": null, "collapsed": false, "panels": [panel]}]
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
    doc_of(graph_panel(o))
}

fn typed(v: &Value) -> ServiceGraphOptions {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &doc.document().sections[0].panels[0];
    assert_eq!(p.panel_type, PanelType::ServiceGraph);
    match &p.options {
        PanelOptions::ServiceGraph(o) => o.clone(),
        other => panic!("not a service graph: {other:?}"),
    }
}

#[test]
fn the_new_panel_is_valid_and_keeps_its_values() {
    assert_eq!(PanelType::ServiceGraph.as_str(), "service_graph");
    assert_eq!(PanelType::parse("service_graph"), Some(PanelType::ServiceGraph));
    let o = typed(&doc_of(graph_panel(options())));
    assert_eq!(o, ServiceGraphOptions { source_field: None, target_field: None, color_field: None, label_field: None });
    let named =
        json!({"source_field": "caller", "target_field": "callee", "color_field": "errors", "label_field": "calls"});
    let o = typed(&doc_of(graph_panel(named)));
    assert_eq!(o.source_field.as_deref(), Some("caller"));
    assert_eq!(o.target_field.as_deref(), Some("callee"));
    assert_eq!(o.color_field.as_deref(), Some("errors"));
    assert_eq!(o.label_field.as_deref(), Some("calls"));
}

#[test]
fn the_canonical_form_has_the_order_of_the_table() {
    // An input in another order gives the canonical order of 4.33k. A null is written, never left out.
    let o = json!({"label_field": "calls", "color_field": null, "target_field": "callee", "source_field": "caller"});
    let doc = validate(&serde_json::to_vec(&doc_of(graph_panel(o))).unwrap(), None).unwrap();
    let text = String::from_utf8(doc.bytes().to_vec()).unwrap();
    let order = [
        "\"source_field\": \"caller\"",
        "\"target_field\": \"callee\"",
        "\"color_field\": null",
        "\"label_field\": \"calls\"",
    ];
    let mut from = 0;
    for part in order {
        let at = text[from..].find(part).unwrap_or_else(|| panic!("{part} after {from}: {text}"));
        from += at + part.len();
    }
    // The canonical bytes validate to the same bytes (4.38).
    let again = validate(doc.bytes(), None).unwrap();
    assert_eq!(again.bytes(), doc.bytes());
}

#[test]
fn the_options_are_closed_and_each_member_is_necessary() {
    for key in ["source_field", "target_field", "color_field", "label_field"] {
        let mut o = options();
        o.as_object_mut().unwrap().remove(key);
        expect(&doc_of(graph_panel(o)), &format!("{P}/options"), ErrorCode::MissingMember);
    }
    // No member for the tooltip, the layout, the size, a nodes query or a colour: the page has one behaviour.
    for key in ["tooltip", "layout", "direction", "nodes_field", "color", "show_zoom", "view"] {
        let mut o = options();
        o.as_object_mut().unwrap().insert(key.to_owned(), json!("details"));
        expect(&doc_of(graph_panel(o)), &format!("{P}/options/{key}"), ErrorCode::UnknownMember);
    }
    expect(&doc_of(graph_panel(json!([]))), &format!("{P}/options"), ErrorCode::WrongType);
}

#[test]
fn a_name_has_one_to_1024_bytes_or_is_null() {
    for key in ["source_field", "target_field", "color_field", "label_field"] {
        assert!(errors_of(&with(key, json!("x"))).is_empty(), "{key}");
        assert!(errors_of(&with(key, json!("a".repeat(1024)))).is_empty(), "{key}");
        assert!(errors_of(&with(key, json!("<b>x</b>"))).is_empty(), "{key}");
        expect(&with(key, json!("")), &format!("{P}/options/{key}"), ErrorCode::OutOfRange);
        expect(&with(key, json!("a".repeat(1025))), &format!("{P}/options/{key}"), ErrorCode::OutOfRange);
        expect(&with(key, json!(1)), &format!("{P}/options/{key}"), ErrorCode::WrongType);
        expect(&with(key, json!(true)), &format!("{P}/options/{key}"), ErrorCode::WrongType);
    }
}

#[test]
fn the_source_and_the_target_name_differ() {
    let same = json!({"source_field": "id", "target_field": "id", "color_field": null, "label_field": null});
    expect(&doc_of(graph_panel(same)), &format!("{P}/options/target_field"), ErrorCode::NotUnique);
    // Two nulls, a null and a name, or two names that differ are valid. The check does not look at the frame.
    let ok = [
        json!({"source_field": null, "target_field": null, "color_field": null, "label_field": null}),
        json!({"source_field": "source", "target_field": null, "color_field": null, "label_field": null}),
        json!({"source_field": "a", "target_field": "b", "color_field": "a", "label_field": "a"}),
        json!({"source_field": "id", "target_field": "ID", "color_field": null, "label_field": null}),
    ];
    for o in ok {
        assert!(errors_of(&doc_of(graph_panel(o.clone()))).is_empty(), "{o}");
    }
}

#[test]
fn a_service_graph_has_the_format_table() {
    let mut p = graph_panel(options());
    p["data"]["query"]["format"] = json!("time_series");
    expect(&doc_of(p), &format!("{P}/data/query/format"), ErrorCode::NotPermitted);
    let mut p = graph_panel(options());
    p["data"]["query"]["format"] = json!("logs");
    expect(&doc_of(p), &format!("{P}/data/query/format"), ErrorCode::NotPermitted);
    // Another type keeps the format time_series.
    let mut p = graph_panel(options());
    p["type"] = json!("table");
    p["options"] = json!({"show_header": true, "footer": null, "sort": [], "wrap": false});
    p["data"]["query"]["format"] = json!("time_series");
    assert!(!errors_of(&doc_of(p)).iter().any(|e| e.pointer.ends_with("/data/query/format")));
}

#[test]
fn a_service_graph_draws_the_frame_of_one_query() {
    let mut p = graph_panel(options());
    p["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "hide": false}]);
    let e = errors_of(&doc_of(p));
    assert!(
        e.iter().any(|e| e.pointer == format!("{P}/data/extra_queries") && e.code == ErrorCode::NotPermitted),
        "{e:#?}"
    );
    // A reuse of a panel with several queries is refused (4.15, rule 6).
    let mut source = graph_panel(options());
    source["id"] = json!(1);
    source["type"] = json!("table");
    source["options"] = json!({"show_header": true, "footer": null, "sort": [], "wrap": false});
    source["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "hide": false}]);
    let mut reuse = graph_panel(options());
    reuse["id"] = json!(2);
    reuse["grid"] = json!({"x": 12, "y": 0, "w": 12, "h": 9});
    reuse["data"] = json!({"reuse": {"panel": 1, "with_transforms": false}});
    let mut doc = doc_of(source);
    doc["sections"][0]["panels"].as_array_mut().unwrap().push(reuse);
    let e = errors_of(&doc);
    assert!(
        e.iter().any(|e| e.pointer == "/sections/0/panels/1/data/reuse/panel" && e.code == ErrorCode::BadReference),
        "{e:#?}"
    );
}

#[test]
fn a_reuse_of_a_time_series_source_is_valid_and_the_page_reports_the_frame() {
    // 4.33k, rule 3: the rule of the format covers the own query only. A reuse takes the frame of its source.
    let mut source = graph_panel(options());
    source["id"] = json!(1);
    source["type"] = json!("table");
    source["options"] = json!({"show_header": true, "sort": [], "wrap": false});
    source["data"]["query"]["format"] = json!("time_series");
    let mut reuse = graph_panel(options());
    reuse["id"] = json!(2);
    reuse["grid"] = json!({"x": 12, "y": 0, "w": 12, "h": 9});
    reuse["data"] = json!({"reuse": {"panel": 1, "with_transforms": false}});
    let mut doc = doc_of(source);
    doc["sections"][0]["panels"].as_array_mut().unwrap().push(reuse);
    let e = errors_of(&doc);
    assert!(e.is_empty(), "{e:#?}");
}

#[test]
fn the_field_settings_apply_and_the_style_members_do_not() {
    // The members of 4.33k, rule 4, are valid in the defaults and in an override.
    let mut p = graph_panel(options());
    p["fields"] = json!({
        "defaults": {
            "unit": "ms", "decimals": 2, "min": 0, "max": 10,
            "color": {"mode": "thresholds", "fixed": null},
            "thresholds": {"mode": "absolute", "steps": [{"value": null, "color": "green"}, {"value": 1, "color": "red"}]},
            "links": [{"title": "Open", "url": "https://example.test/${__value.text}", "target_blank": true}],
            "no_value": "none", "display_name": "x"
        },
        "overrides": [{"match": {"by": "name", "value": "n"}, "set": {"hide_from": {"legend": false, "tooltip": true, "viz": false}}}]
    });
    assert!(errors_of(&doc_of(p)).is_empty());
    let extra = ["line_dash_array", "axis_width", "axis_color", "axis_centered_zero", "axis_border", "worse_when"];
    for member in ["line_width", "draw", "axis_placement", "soft_max", "axis_grid", "line_dash", "transform"]
        .into_iter()
        .chain(extra)
    {
        let mut p = graph_panel(options());
        let v = match member {
            "draw" => json!("line"),
            "axis_placement" => json!("left"),
            "axis_grid" => json!(true),
            "line_dash" => json!("dash"),
            "transform" => json!("none"),
            _ => json!(2),
        };
        p["fields"]["defaults"] = json!({ member: v });
        let e = errors_of(&doc_of(p));
        assert!(e.iter().any(|e| e.code == ErrorCode::NotPermitted), "{member}: {e:#?}");
    }
}

#[test]
fn a_type_name_with_one_more_letter_is_refused() {
    for name in ["service_graphs", "service_graph ", "Service_graph", "servicegraph", "service-graph"] {
        let mut p = graph_panel(options());
        p["type"] = json!(name);
        let e = errors_of(&doc_of(p));
        assert!(e.iter().any(|e| e.pointer == format!("{P}/type") && e.code == ErrorCode::BadFormat), "{name}: {e:#?}");
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel type `status` (4.33h): the closed options, the rule of `reduce.values`, the property `worse_when`
//! (4.18), the canonical order, the queries and the style members.

use hune_core::document::{
    PanelOptions, PanelType, ReduceCalc, StatusOptions, StatusShow, TextEnum, WorseWhen, validate,
};
use hune_core::error::{ErrorCode, ValidationError};
use serde_json::{Value, json};

const P: &str = "/sections/0/panels/0";

fn options() -> Value {
    json!({"reduce": {"calc": "last_not_null", "fields": null, "values": false}, "show": "problems"})
}

fn status_panel(options: Value) -> Value {
    json!({
        "id": 1, "type": "status", "title": "Cluster", "description": "", "transparent": false,
        "grid": {"x": 0, "y": 0, "w": 8, "h": 6},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT 1 AS a, 2 AS b"], "min_interval": null, "max_data_points": null}},
        "transforms": [], "fields": {"defaults": {}, "overrides": []}, "options": options, "links": []
    })
}

fn doc_of(panels: Vec<Value>) -> Value {
    json!({
        "format_version": 3, "uid": "status-doc", "title": "Status", "description": "", "tags": [],
        "time": {"from": "now-6h", "to": "now", "timezone": "utc", "refresh": null},
        "cursor_sync": "off", "links": [], "variables": [],
        "sections": [{"title": null, "collapsed": false, "panels": panels}]
    })
}

fn one(panel: Value) -> Value {
    doc_of(vec![panel])
}

fn errors_of(v: &Value) -> Vec<ValidationError> {
    validate(&serde_json::to_vec(v).unwrap(), None).err().unwrap_or_default()
}

fn expect(v: &Value, pointer: &str, code: ErrorCode) {
    let e = errors_of(v);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].pointer.as_str(), e[0].code), (pointer, code), "{e:#?}");
}

fn with_option(path: &str, value: Value) -> Value {
    let mut o = options();
    *o.pointer_mut(path).unwrap_or_else(|| panic!("{path}")) = value;
    one(status_panel(o))
}

fn with_defaults(defaults: Value) -> Value {
    let mut p = status_panel(options());
    p["fields"]["defaults"] = defaults;
    one(p)
}

fn typed(v: &Value) -> StatusOptions {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &doc.document().sections[0].panels[0];
    assert_eq!(p.panel_type, PanelType::Status);
    match &p.options {
        PanelOptions::Status(o) => o.clone(),
        other => panic!("not a status panel: {other:?}"),
    }
}

fn canonical_text(v: &Value) -> String {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    String::from_utf8(doc.bytes().to_vec()).unwrap()
}

fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = text[from..].find(part).unwrap_or_else(|| panic!("{part} after {from}: {text}"));
        from += at + part.len();
    }
}

#[test]
fn the_panel_is_valid_and_keeps_its_values() {
    assert_eq!(PanelType::Status.as_str(), "status");
    let o = typed(&one(status_panel(options())));
    assert_eq!(o.show, StatusShow::Problems);
    assert_eq!(o.reduce.calc, ReduceCalc::LastNotNull);
    assert!(o.reduce.fields.is_none() && !o.reduce.values);
    let all = typed(&with_option("/show", json!("all")));
    assert_eq!(all.show, StatusShow::All);
}

#[test]
fn the_canonical_form_has_the_order_of_the_table() {
    let o = json!({"show": "all", "reduce": {"values": false, "fields": "/^cpu/", "calc": "max"}});
    let text = canonical_text(&one(status_panel(o)));
    in_order(
        &text,
        &[
            "\"options\"",
            "\"reduce\"",
            "\"calc\": \"max\"",
            "\"fields\": \"/^cpu/\"",
            "\"values\": false",
            "\"show\": \"all\"",
        ],
    );
    let again = validate(text.as_bytes(), None).unwrap();
    assert_eq!(again.bytes(), text.as_bytes());
}

#[test]
fn the_values_of_show_and_the_forms_of_reduce_are_checked() {
    for v in ["problems", "all"] {
        assert!(errors_of(&with_option("/show", json!(v))).is_empty());
    }
    for bad in ["list", "Problems", ""] {
        expect(&with_option("/show", json!(bad)), &format!("{P}/options/show"), ErrorCode::BadFormat);
    }
    expect(&with_option("/show", json!(true)), &format!("{P}/options/show"), ErrorCode::WrongType);
    for calc in ["last", "last_not_null", "first", "first_not_null", "min", "max", "mean", "total", "count", "delta"] {
        assert!(errors_of(&with_option("/reduce/calc", json!(calc))).is_empty(), "{calc}");
    }
    expect(&with_option("/reduce/calc", json!("sum")), &format!("{P}/options/reduce/calc"), ErrorCode::BadFormat);
    assert!(errors_of(&with_option("/reduce/fields", json!("/^a.*$/i"))).is_empty());
    expect(&with_option("/reduce/fields", json!("/(/")), &format!("{P}/options/reduce/fields"), ErrorCode::BadFormat);
}

#[test]
fn reduce_values_must_be_false() {
    assert!(errors_of(&with_option("/reduce/values", json!(false))).is_empty());
    expect(&with_option("/reduce/values", json!(true)), &format!("{P}/options/reduce/values"), ErrorCode::NotPermitted);
    expect(&with_option("/reduce/values", json!("no")), &format!("{P}/options/reduce/values"), ErrorCode::WrongType);
}

#[test]
fn the_options_are_closed_and_every_member_is_necessary() {
    for key in ["color_mode", "text_mode", "orientation", "legend", "tooltip", "format"] {
        let mut o = options();
        o.as_object_mut().unwrap().insert(key.to_owned(), json!("value"));
        expect(&one(status_panel(o)), &format!("{P}/options/{key}"), ErrorCode::UnknownMember);
    }
    for key in ["reduce", "show"] {
        let mut o = options();
        o.as_object_mut().unwrap().remove(key);
        expect(&one(status_panel(o)), &format!("{P}/options"), ErrorCode::MissingMember);
    }
    let mut o = options();
    o["reduce"].as_object_mut().unwrap().remove("values");
    expect(&one(status_panel(o)), &format!("{P}/options/reduce"), ErrorCode::MissingMember);
    let text = serde_json::to_string(&one(status_panel(options()))).unwrap().replacen(
        "\"show\":\"problems\"",
        "\"show\":\"problems\",\"show\":\"all\"",
        1,
    );
    let e = validate(text.as_bytes(), None).err().unwrap();
    assert!(e.iter().any(|e| e.code == ErrorCode::DuplicateMember), "{e:#?}");
}

#[test]
fn worse_when_is_read_in_the_defaults_and_in_an_override() {
    for v in ["high", "low"] {
        assert!(errors_of(&with_defaults(json!({"worse_when": v}))).is_empty(), "{v}");
    }
    let mut p = status_panel(options());
    p["fields"]["overrides"] = json!([{"match": {"by": "query", "value": "B"}, "set": {"worse_when": "low"}}]);
    let doc = validate(&serde_json::to_vec(&one(p)).unwrap(), None).unwrap();
    let set = &doc.document().sections[0].panels[0].fields.overrides[0].set;
    assert_eq!(set.worse_when, Some(WorseWhen::Low));
    assert_eq!(WorseWhen::parse("high"), Some(WorseWhen::High));
    for bad in ["High", "up", "", "low "] {
        expect(
            &with_defaults(json!({"worse_when": bad})),
            &format!("{P}/fields/defaults/worse_when"),
            ErrorCode::BadFormat,
        );
    }
    expect(
        &with_defaults(json!({"worse_when": null})),
        &format!("{P}/fields/defaults/worse_when"),
        ErrorCode::WrongType,
    );
    expect(&with_defaults(json!({"worse_when": 1})), &format!("{P}/fields/defaults/worse_when"), ErrorCode::WrongType);
}

#[test]
fn the_canonical_form_keeps_high_and_puts_worse_when_after_no_value() {
    let d = json!({"worse_when": "high", "no_value": "n/a", "unit": "percent", "display_name": "x"});
    let text = canonical_text(&with_defaults(d));
    in_order(&text, &["\"unit\"", "\"display_name\"", "\"no_value\"", "\"worse_when\": \"high\""]);
    let mut p = status_panel(options());
    p["fields"]["overrides"] = json!([{"match": {"by": "name", "value": "a"}, "set": {"worse_when": "high", "thresholds": {"mode": "absolute", "steps": [{"value": null, "color": "red"}, {"value": 5, "color": "green"}]}}}]);
    let text = canonical_text(&one(p));
    in_order(&text, &["\"thresholds\"", "\"worse_when\": \"high\""]);
    assert_eq!(validate(text.as_bytes(), None).unwrap().bytes(), text.as_bytes());
}

#[test]
fn worse_when_is_for_a_status_panel_only() {
    for ty in ["stat", "gauge", "bargauge", "table", "timeseries"] {
        let mut p = status_panel(options());
        p["type"] = json!(ty);
        p["options"] = match ty {
            "stat" => {
                json!({"reduce": {"calc": "last", "fields": null, "values": false}, "color_mode": "value", "graph_mode": "area", "text_mode": "auto", "orientation": "auto"})
            }
            "gauge" | "bargauge" => json!({"reduce": {"calc": "last", "fields": null, "values": false}}),
            _ => p["options"].clone(),
        };
        if ty == "bargauge" {
            p["options"] = json!({"reduce": {"calc": "last", "fields": null, "values": false}, "orientation": "horizontal", "display_mode": "basic", "show_unfilled": true});
        }
        if ty == "table" {
            p["options"] = json!({"show_header": true, "sort": []});
        }
        if ty == "timeseries" {
            p["options"] = json!({
                "draw": "line", "interpolation": "linear", "line_width": 1, "fill_opacity": 0, "show_points": "auto", "point_size": 5,
                "span_nulls": false, "stacking": "none", "y_scale": "linear",
                "legend": {"show": true, "placement": "bottom", "mode": "list", "values": []},
                "tooltip": {"mode": "single"}
            });
        }
        p["fields"]["defaults"] = json!({"worse_when": "low"});
        let e = errors_of(&one(p.clone()));
        assert!(
            e.iter()
                .any(|e| e.pointer == format!("{P}/fields/defaults/worse_when") && e.code == ErrorCode::NotPermitted),
            "{ty}: {e:#?}"
        );
        p["fields"]["defaults"] = json!({});
        p["fields"]["overrides"] = json!([{"match": {"by": "query", "value": "A"}, "set": {"worse_when": "low"}}]);
        let e = errors_of(&one(p));
        assert!(
            e.iter()
                .any(|e| e.pointer == format!("{P}/fields/overrides/0/set/worse_when")
                    && e.code == ErrorCode::NotPermitted),
            "{ty}: {e:#?}"
        );
    }
}

#[test]
fn a_status_panel_can_have_extra_queries_and_a_reuse() {
    let mut p = status_panel(options());
    let extras: Vec<Value> = (1..8)
        .map(|i| json!({"ref": format!("R{i}"), "source": "prod", "format": "table", "sql": ["SELECT 1"]}))
        .collect();
    p["data"]["extra_queries"] = json!(extras);
    assert!(errors_of(&one(p.clone())).is_empty());
    let mut more = p["data"]["extra_queries"].as_array().unwrap().clone();
    more.push(json!({"ref": "R8", "source": "prod", "format": "table", "sql": ["SELECT 1"]}));
    p["data"]["extra_queries"] = json!(more);
    expect(&one(p), &format!("{P}/data/extra_queries"), ErrorCode::OutOfRange);
    // A reuse of a source with extra queries is valid for a status panel.
    let mut src = status_panel(options());
    src["data"]["extra_queries"] = json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 2"]}]);
    let mut user = status_panel(options());
    user["id"] = json!(2);
    user["grid"] = json!({"x": 8, "y": 0, "w": 8, "h": 6});
    user["data"] = json!({"reuse": {"panel": 1, "with_transforms": false}});
    assert!(errors_of(&doc_of(vec![src, user])).is_empty());
}

#[test]
fn the_style_members_and_the_table_members_are_not_for_a_status_panel() {
    for (key, value) in [
        ("line_width", json!(2)),
        ("axis_label", json!("y")),
        ("axis_grid", json!(false)),
        ("width", json!(100)),
        ("align", json!("left")),
    ] {
        let e = errors_of(&with_defaults(json!({ key: value })));
        assert_eq!(e.len(), 1, "{key}: {e:#?}");
        assert_eq!(
            (e[0].code, e[0].pointer.as_str()),
            (ErrorCode::NotPermitted, format!("{P}/fields/defaults/{key}").as_str())
        );
    }
    // The members that every type has stay valid, also those with no effect on the card.
    let ok = json!({
        "unit": "percent", "decimals": 1, "min": 0, "max": 100, "color": {"mode": "thresholds", "fixed": null},
        "links": [{"title": "t", "url": "/x", "target_blank": false}], "display_name": "n", "no_value": "-",
        "hide_from": {"legend": false, "tooltip": false, "viz": false}
    });
    assert!(errors_of(&with_defaults(ok)).is_empty());
}

#[test]
fn a_type_name_with_one_more_letter_is_refused() {
    for name in ["statuss", "Status", "stat us", "status "] {
        let mut p = status_panel(options());
        p["type"] = json!(name);
        let e = errors_of(&one(p));
        assert!(e.iter().any(|e| e.pointer == format!("{P}/type") && e.code == ErrorCode::BadFormat), "{name}: {e:#?}");
    }
}

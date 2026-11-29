// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel type `xyzchart` (4.33m): the closed necessary options, their ranges, the canonical order, the rule of the
//! three names, the frame of one query and the style members of a series.

use hune_core::document::{PanelOptions, PanelType, TextEnum, XyzchartOptions, validate};
use hune_core::error::{ErrorCode, ValidationError};
use serde_json::{Value, json};

const P: &str = "/sections/0/panels/0";

fn options() -> Value {
    json!({"x_field": null, "y_field": null, "z_field": null, "point_scale": 5, "mouse_wheel_zoom": true})
}

fn xyz_panel(options: Value) -> Value {
    json!({
        "id": 1, "type": "xyzchart", "title": "Cube", "description": "", "transparent": false,
        "grid": {"x": 0, "y": 0, "w": 12, "h": 9},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT a, b, c FROM t.points"], "min_interval": null, "max_data_points": null}},
        "transforms": [], "fields": {"defaults": {}, "overrides": []}, "options": options, "links": []
    })
}

fn doc_of(panel: Value) -> Value {
    json!({
        "format_version": 3, "uid": "xyz-doc", "title": "Xyz", "description": "", "tags": [],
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

fn with(path: &str, value: Value) -> Value {
    let mut o = options();
    *o.pointer_mut(path).unwrap_or_else(|| panic!("{path}")) = value;
    doc_of(xyz_panel(o))
}

fn typed(v: &Value) -> XyzchartOptions {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &doc.document().sections[0].panels[0];
    assert_eq!(p.panel_type, PanelType::Xyzchart);
    match &p.options {
        PanelOptions::Xyzchart(o) => o.clone(),
        other => panic!("not a 3-D chart: {other:?}"),
    }
}

#[test]
fn the_panel_is_valid_and_keeps_its_values() {
    assert_eq!(PanelType::Xyzchart.as_str(), "xyzchart");
    assert_eq!(PanelType::parse("xyzchart"), Some(PanelType::Xyzchart));
    let o = typed(&doc_of(xyz_panel(options())));
    assert_eq!((o.x_field, o.y_field, o.z_field), (None, None, None));
    assert_eq!(o.point_scale, 5);
    assert!(o.mouse_wheel_zoom);
    let named = json!({"x_field": "a", "y_field": "b", "z_field": "c", "point_scale": 20, "mouse_wheel_zoom": false});
    let o = typed(&doc_of(xyz_panel(named)));
    assert_eq!(o.x_field.as_deref(), Some("a"));
    assert_eq!(o.y_field.as_deref(), Some("b"));
    assert_eq!(o.z_field.as_deref(), Some("c"));
    assert_eq!(o.point_scale, 20);
    assert!(!o.mouse_wheel_zoom);
}

#[test]
fn the_canonical_form_has_the_order_of_the_table() {
    // An input in another order gives the canonical order of 4.33m.
    let o = json!({"mouse_wheel_zoom": false, "point_scale": 7, "z_field": "c", "y_field": null, "x_field": "a"});
    let doc = validate(&serde_json::to_vec(&doc_of(xyz_panel(o))).unwrap(), None).unwrap();
    let text = String::from_utf8(doc.bytes().to_vec()).unwrap();
    let order = [
        "\"options\"",
        "\"x_field\": \"a\"",
        "\"y_field\": null",
        "\"z_field\": \"c\"",
        "\"point_scale\": 7",
        "\"mouse_wheel_zoom\": false",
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
fn the_scale_of_a_point_has_its_bounds() {
    for ok in [1, 5, 20] {
        assert!(errors_of(&with("/point_scale", json!(ok))).is_empty(), "{ok}");
    }
    for bad in [0, 21, -1, 100] {
        expect(&with("/point_scale", json!(bad)), &format!("{P}/options/point_scale"), ErrorCode::OutOfRange);
    }
    expect(&with("/point_scale", json!(2.5)), &format!("{P}/options/point_scale"), ErrorCode::WrongType);
    expect(&with("/point_scale", json!("5")), &format!("{P}/options/point_scale"), ErrorCode::WrongType);
    expect(&with("/point_scale", json!(null)), &format!("{P}/options/point_scale"), ErrorCode::WrongType);
    expect(&with("/mouse_wheel_zoom", json!(1)), &format!("{P}/options/mouse_wheel_zoom"), ErrorCode::WrongType);
}

#[test]
fn the_names_have_their_length_and_type() {
    for key in ["x_field", "y_field", "z_field"] {
        let path = format!("/{key}");
        let ptr = format!("{P}/options/{key}");
        assert!(errors_of(&with(&path, json!("a".repeat(1024)))).is_empty(), "{key}");
        assert!(errors_of(&with(&path, json!("<b>x</b>"))).is_empty(), "{key}");
        expect(&with(&path, json!("")), &ptr, ErrorCode::OutOfRange);
        expect(&with(&path, json!("a".repeat(1025))), &ptr, ErrorCode::OutOfRange);
        expect(&with(&path, json!(3)), &ptr, ErrorCode::WrongType);
    }
}

#[test]
fn two_members_with_one_name_are_not_unique() {
    let names = |x: Value, y: Value, z: Value| {
        let mut o = options();
        o["x_field"] = x;
        o["y_field"] = y;
        o["z_field"] = z;
        doc_of(xyz_panel(o))
    };
    // The error is at the later member (4.33m, rule 2).
    expect(&names(json!("a"), json!("a"), json!(null)), &format!("{P}/options/y_field"), ErrorCode::NotUnique);
    expect(&names(json!("a"), json!(null), json!("a")), &format!("{P}/options/z_field"), ErrorCode::NotUnique);
    expect(&names(json!(null), json!("b"), json!("b")), &format!("{P}/options/z_field"), ErrorCode::NotUnique);
    expect(&names(json!("a"), json!("b"), json!("a")), &format!("{P}/options/z_field"), ErrorCode::NotUnique);
    let e = errors_of(&names(json!("a"), json!("a"), json!("a")));
    assert_eq!(e.len(), 2, "{e:#?}");
    assert!(e.iter().all(|e| e.code == ErrorCode::NotUnique));
    // Three names that differ, and `null` members together, are valid. A name differs by its case.
    assert!(errors_of(&names(json!("a"), json!("b"), json!("c"))).is_empty());
    assert!(errors_of(&names(json!("a"), json!("A"), json!(null))).is_empty());
    assert!(errors_of(&names(json!(null), json!(null), json!(null))).is_empty());
    assert!(errors_of(&names(json!("a"), json!(null), json!(null))).is_empty());
}

#[test]
fn the_options_are_closed_and_necessary() {
    for (path, key) in [("", "legend"), ("", "tooltip"), ("", "draw"), ("", "point_size"), ("", "camera"), ("", "view")]
    {
        let mut o = options();
        o.as_object_mut().unwrap().insert(key.to_owned(), json!("x"));
        expect(&doc_of(xyz_panel(o)), &format!("{P}/options{path}/{key}"), ErrorCode::UnknownMember);
    }
    for key in ["x_field", "y_field", "z_field", "point_scale", "mouse_wheel_zoom"] {
        let mut o = options();
        o.as_object_mut().unwrap().remove(key);
        expect(&doc_of(xyz_panel(o)), &format!("{P}/options"), ErrorCode::MissingMember);
    }
    // The options of another type are not the options of this type.
    let xy = json!({"x_field": null, "y_fields": [], "draw": "points", "point_size": 5, "line_width": 1,
        "legend": {"show": true, "placement": "bottom", "mode": "list", "values": []}, "tooltip": {"mode": "single"}});
    let e = errors_of(&doc_of(xyz_panel(xy)));
    assert!(e.iter().any(|e| e.code == ErrorCode::UnknownMember), "{e:#?}");
    // A duplicate member stops the read.
    let text = serde_json::to_string(&doc_of(xyz_panel(options())))
        .unwrap()
        .replace("\"point_scale\":5", "\"point_scale\":5,\"point_scale\":6");
    let e = validate(text.as_bytes(), None).err().unwrap();
    assert!(e.iter().any(|e| e.code == ErrorCode::DuplicateMember), "{e:#?}");
}

#[test]
fn a_type_name_with_one_more_letter_is_refused() {
    let mut p = xyz_panel(options());
    p["type"] = json!("xyzcharts");
    expect(&doc_of(p), &format!("{P}/type"), ErrorCode::BadFormat);
    let mut p = xyz_panel(options());
    p["type"] = json!("xyzchar");
    expect(&doc_of(p), &format!("{P}/type"), ErrorCode::BadFormat);
}

#[test]
fn a_3d_chart_draws_the_frame_of_one_query() {
    let mut p = xyz_panel(options());
    p["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "hide": false}]);
    let e = errors_of(&doc_of(p));
    assert!(
        e.iter().any(|e| e.pointer == format!("{P}/data/extra_queries") && e.code == ErrorCode::NotPermitted),
        "{e:#?}"
    );
    // A reuse of a source with several queries is refused too (4.15, rule 6).
    let mut doc = doc_of(json!({
        "id": 2, "type": "table", "title": "Source", "description": "", "transparent": false,
        "grid": {"x": 0, "y": 0, "w": 12, "h": 9},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT 1"], "min_interval": null, "max_data_points": null},
                 "extra_queries": [{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 2"], "hide": false}]},
        "transforms": [], "fields": {"defaults": {}, "overrides": []},
        "options": {"show_header": true, "wrap": false, "sort": []},
        "links": []
    }));
    let mut reuse = xyz_panel(options());
    reuse["id"] = json!(3);
    reuse["grid"] = json!({"x": 12, "y": 0, "w": 12, "h": 9});
    reuse["data"] = json!({"reuse": {"panel": 2, "with_transforms": false}});
    doc["sections"][0]["panels"].as_array_mut().unwrap().push(reuse);
    let e = errors_of(&doc);
    assert!(
        e.iter().any(|e| e.pointer == "/sections/0/panels/1/data/reuse/panel" && e.code == ErrorCode::BadReference),
        "{e:#?}"
    );
}

#[test]
fn the_style_members_of_a_series_are_not_for_a_3d_chart() {
    let extra = ["line_dash_array", "axis_width", "axis_color", "axis_centered_zero", "axis_border", "worse_when"];
    for member in ["line_width", "fill_opacity", "show_points", "point_size", "axis_placement", "soft_min"]
        .into_iter()
        .chain(extra)
    {
        let value = match member {
            "axis_placement" => json!("left"),
            "show_points" => json!("auto"),
            _ => json!(2),
        };
        let mut p = xyz_panel(options());
        p["fields"]["defaults"] = json!({ member: value });
        let e = errors_of(&doc_of(p));
        assert_eq!(e.len(), 1, "{member}: {e:#?}");
        assert_eq!(e[0].code, ErrorCode::NotPermitted, "{member}");
    }
    // The members that the spec names as applied are valid.
    let mut p = xyz_panel(options());
    p["fields"]["defaults"] =
        json!({"unit": "bytes", "decimals": 2, "display_name": "v", "color": {"mode": "fixed", "fixed": "red"}});
    assert!(errors_of(&doc_of(p)).is_empty());
}

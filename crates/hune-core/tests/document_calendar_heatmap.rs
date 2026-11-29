// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel type `calendar_heatmap` (4.33l): the closed options with every member necessary, their ranges, the canonical
//! order, the colour scale of 4.33c, the reduced tooltip, the frame of one query and the style members of a series.

use hune_core::document::{
    CalendarCalc, CalendarHeatmapOptions, CalendarRange, HeatColorMode, HeatScheme, PanelOptions, PanelType, TextEnum,
    TooltipMode, WeekStart, validate,
};
use hune_core::error::{ErrorCode, ValidationError};
use serde_json::{Value, json};

const P: &str = "/sections/0/panels/0";

fn options() -> Value {
    json!({
        "calc": "total", "range": "panel", "week_start": "sunday",
        "color": {
            "mode": "scheme", "scheme": "greens", "fill": "dark-green", "scale": "exponential", "exponent": 0.5,
            "steps": 4, "reverse": false, "min": 0, "max": null
        },
        "hide_le": 0, "cell_gap": 3, "show_month_labels": true, "show_weekday_labels": true, "show_legend": true,
        "tooltip": {"mode": "single"}
    })
}

fn calendar_panel(options: Value) -> Value {
    json!({
        "id": 1, "type": "calendar_heatmap", "title": "Days", "description": "", "transparent": false,
        "grid": {"x": 0, "y": 0, "w": 24, "h": 8},
        "data": {"query": {"source": "prod", "format": "table", "sql": ["SELECT toStartOfDay(ts) AS day, count() AS n FROM t GROUP BY day"], "min_interval": null, "max_data_points": null}},
        "transforms": [], "fields": {"defaults": {}, "overrides": []}, "options": options, "links": []
    })
}

fn doc_of(panel: Value) -> Value {
    json!({
        "format_version": 3, "uid": "cal-doc", "title": "Calendar", "description": "", "tags": [],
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
    doc_of(calendar_panel(o))
}

fn typed(v: &Value) -> CalendarHeatmapOptions {
    let doc = validate(&serde_json::to_vec(v).unwrap(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &doc.document().sections[0].panels[0];
    assert_eq!(p.panel_type, PanelType::CalendarHeatmap);
    match &p.options {
        PanelOptions::CalendarHeatmap(o) => o.clone(),
        other => panic!("not a calendar: {other:?}"),
    }
}

#[test]
fn the_new_panel_is_valid_and_keeps_its_values() {
    assert_eq!(PanelType::CalendarHeatmap.as_str(), "calendar_heatmap");
    let o = typed(&doc_of(calendar_panel(options())));
    assert_eq!((o.calc, o.range, o.week_start), (CalendarCalc::Total, CalendarRange::Panel, WeekStart::Sunday));
    assert_eq!((o.color.mode, o.color.scheme, o.color.steps), (HeatColorMode::Scheme, HeatScheme::Greens, 4));
    assert_eq!((o.color.min, o.color.max, o.hide_le), (Some(0.0), None, Some(0.0)));
    assert_eq!(o.cell_gap, 3);
    assert!(o.show_month_labels && o.show_weekday_labels && o.show_legend);
    assert_eq!(o.tooltip.mode, TooltipMode::Single);
}

#[test]
fn the_canonical_form_has_the_order_of_the_tables() {
    // An input in another order gives the canonical order of 4.33l.
    let o = json!({
        "tooltip": {"mode": "hidden"}, "show_legend": false, "show_weekday_labels": false, "show_month_labels": false,
        "cell_gap": 0, "hide_le": null,
        "color": {"max": 40, "min": null, "reverse": true, "steps": 10, "exponent": 1.5, "scale": "linear", "fill": "#ff0000", "scheme": "spectral", "mode": "opacity"},
        "week_start": "monday", "range": "data", "calc": "last_not_null"
    });
    let doc = validate(&serde_json::to_vec(&doc_of(calendar_panel(o))).unwrap(), None).unwrap();
    let text = String::from_utf8(doc.bytes().to_vec()).unwrap();
    let order = [
        "\"calc\": \"last_not_null\"",
        "\"range\": \"data\"",
        "\"week_start\": \"monday\"",
        "\"color\"",
        "\"mode\": \"opacity\"",
        "\"scheme\": \"spectral\"",
        "\"fill\": \"#ff0000\"",
        "\"scale\": \"linear\"",
        "\"exponent\": 1.5",
        "\"steps\": 10",
        "\"reverse\": true",
        "\"min\": null",
        "\"max\": 40",
        "\"hide_le\": null",
        "\"cell_gap\": 0",
        "\"show_month_labels\": false",
        "\"show_weekday_labels\": false",
        "\"show_legend\": false",
        "\"tooltip\"",
        "\"mode\": \"hidden\"",
    ];
    let mut from = 0;
    for part in order {
        let at = text[from..].find(part).unwrap_or_else(|| panic!("{part} after {from}: {text}"));
        from += at + part.len();
    }
    // The canonical bytes validate to the same bytes (4.38).
    let again = validate(doc.bytes(), None).unwrap();
    assert_eq!(again.bytes(), doc.bytes());
    // A value that equals its new-panel value stays in the canonical form: no member is left out.
    let full = validate(&serde_json::to_vec(&doc_of(calendar_panel(options()))).unwrap(), None).unwrap();
    let full_text = String::from_utf8(full.bytes().to_vec()).unwrap();
    for key in [
        "calc",
        "range",
        "week_start",
        "color",
        "hide_le",
        "cell_gap",
        "show_month_labels",
        "show_weekday_labels",
        "show_legend",
        "tooltip",
    ] {
        assert!(full_text.contains(&format!("\"{key}\"")), "{key}: {full_text}");
    }
}

#[test]
fn every_member_is_necessary() {
    for key in [
        "calc",
        "range",
        "week_start",
        "color",
        "hide_le",
        "cell_gap",
        "show_month_labels",
        "show_weekday_labels",
        "show_legend",
        "tooltip",
    ] {
        let mut o = options();
        o.as_object_mut().unwrap().remove(key);
        expect(&doc_of(calendar_panel(o)), &format!("{P}/options"), ErrorCode::MissingMember);
    }
    for key in ["mode", "scheme", "fill", "scale", "exponent", "steps", "reverse", "min", "max"] {
        let mut o = options();
        o["color"].as_object_mut().unwrap().remove(key);
        expect(&doc_of(calendar_panel(o)), &format!("{P}/options/color"), ErrorCode::MissingMember);
    }
    let mut o = options();
    o["tooltip"].as_object_mut().unwrap().remove("mode");
    expect(&doc_of(calendar_panel(o)), &format!("{P}/options/tooltip"), ErrorCode::MissingMember);
    // An empty options object gives one error for each of the 10 members.
    let e = errors_of(&doc_of(calendar_panel(json!({}))));
    assert_eq!(e.len(), 10, "{e:#?}");
    assert!(e.iter().all(|e| e.pointer == format!("{P}/options") && e.code == ErrorCode::MissingMember));
}

#[test]
fn the_ranges_and_the_enums_are_checked() {
    for (path, ok, bad) in [
        ("/cell_gap", vec![json!(0), json!(25), json!(3)], vec![json!(-1), json!(26)]),
        ("/color/steps", vec![json!(2), json!(128)], vec![json!(1), json!(129)]),
        ("/color/exponent", vec![json!(0.1), json!(2), json!(1.5)], vec![json!(0.05), json!(2.1), json!(0.55)]),
    ] {
        for v in ok {
            assert!(errors_of(&with(path, v.clone())).is_empty(), "{path} {v}");
        }
        for v in bad {
            expect(&with(path, v.clone()), &format!("{P}/options{path}"), ErrorCode::OutOfRange);
        }
    }
    expect(&with("/cell_gap", json!(1.5)), &format!("{P}/options/cell_gap"), ErrorCode::WrongType);
    expect(&with("/hide_le", json!("0")), &format!("{P}/options/hide_le"), ErrorCode::WrongType);
    assert!(errors_of(&with("/hide_le", json!(null))).is_empty());
    assert!(errors_of(&with("/hide_le", json!(-5.5))).is_empty());
    for (path, bad) in [
        ("/calc", "sum"),
        ("/calc", "last"),
        ("/calc", "first"),
        ("/calc", "median"),
        ("/range", "month"),
        ("/week_start", "tuesday"),
        ("/week_start", "Sunday"),
        ("/color/mode", "gradient"),
        ("/color/scheme", "greens2"),
    ] {
        expect(&with(path, json!(bad)), &format!("{P}/options{path}"), ErrorCode::BadFormat);
    }
    for calc in CalendarCalc::NAMES {
        assert!(errors_of(&with("/calc", json!(calc))).is_empty(), "{calc}");
    }
    expect(&with("/show_legend", json!(1)), &format!("{P}/options/show_legend"), ErrorCode::WrongType);
}

#[test]
fn the_colour_scale_is_the_object_of_the_heatmap() {
    // The rule of 4.33c: min below max, a colour of 4.19 for `fill`.
    let mut o = options();
    o["color"]["min"] = json!(5);
    o["color"]["max"] = json!(5);
    expect(&doc_of(calendar_panel(o.clone())), &format!("{P}/options/color/max"), ErrorCode::OutOfRange);
    o["color"]["max"] = json!(6);
    assert!(errors_of(&doc_of(calendar_panel(o))).is_empty());
    expect(&with("/color/fill", json!("not a colour")), &format!("{P}/options/color/fill"), ErrorCode::BadFormat);
}

#[test]
fn the_tooltip_has_one_card_for_each_day() {
    expect(&with("/tooltip/mode", json!("multi")), &format!("{P}/options/tooltip/mode"), ErrorCode::NotPermitted);
    expect(&with("/tooltip/mode", json!("none")), &format!("{P}/options/tooltip/mode"), ErrorCode::BadFormat);
    assert!(errors_of(&with("/tooltip", json!({"mode": "hidden"}))).is_empty());
    // The members `sort` and `hide_zeros` are absent or have their defaults, as in 4.33c.
    assert!(errors_of(&with("/tooltip", json!({"mode": "single", "sort": "none", "hide_zeros": false}))).is_empty());
    expect(
        &with("/tooltip", json!({"mode": "single", "sort": "asc"})),
        &format!("{P}/options/tooltip/sort"),
        ErrorCode::NotPermitted,
    );
    expect(
        &with("/tooltip", json!({"mode": "single", "hide_zeros": true})),
        &format!("{P}/options/tooltip/hide_zeros"),
        ErrorCode::NotPermitted,
    );
}

#[test]
fn the_options_are_closed() {
    for (path, key) in [
        ("", "cell_size"),
        ("", "month_labels"),
        ("", "weekday_labels"),
        ("", "hide_ge"),
        ("/color", "gradient"),
        ("/tooltip", "extra"),
    ] {
        let mut o = options();
        let at = if path.is_empty() { &mut o } else { o.pointer_mut(path).unwrap() };
        at.as_object_mut().unwrap().insert(key.to_owned(), json!(1));
        expect(&doc_of(calendar_panel(o)), &format!("{P}/options{path}/{key}"), ErrorCode::UnknownMember);
    }
    // A duplicate member is refused by the reader (4.36).
    let text = serde_json::to_string(&doc_of(calendar_panel(options()))).unwrap();
    let dup = text.replacen("\"cell_gap\":3", "\"cell_gap\":3,\"cell_gap\":4", 1);
    assert_ne!(text, dup);
    let e = validate(dup.as_bytes(), None).err().unwrap();
    assert!(e.iter().any(|e| e.code == ErrorCode::DuplicateMember), "{e:#?}");
}

#[test]
fn the_type_name_is_exact() {
    for name in ["calendar_heatmaps", "calendar_heatmap ", "Calendar_heatmap", "calendar-heatmap", "calendar"] {
        let mut p = calendar_panel(options());
        p["type"] = json!(name);
        let e = errors_of(&doc_of(p));
        assert!(e.iter().any(|e| e.pointer == format!("{P}/type") && e.code == ErrorCode::BadFormat), "{name}: {e:#?}");
    }
}

#[test]
fn a_calendar_draws_the_frame_of_one_query() {
    let mut p = calendar_panel(options());
    p["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "hide": false}]);
    let e = errors_of(&doc_of(p));
    assert!(
        e.iter().any(|e| e.pointer == format!("{P}/data/extra_queries") && e.code == ErrorCode::NotPermitted),
        "{e:#?}"
    );
    // A `reuse` of a source with several queries is refused (4.15, rule 6).
    let mut source = calendar_panel(options());
    source["id"] = json!(2);
    source["type"] = json!("table");
    source["options"] = json!({"wrap": false, "sort": [], "show_header": true, "footer": false});
    source["data"]["extra_queries"] =
        json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"], "hide": false}]);
    let mut reuse = calendar_panel(options());
    reuse["id"] = json!(3);
    reuse["data"] = json!({"reuse": {"panel": 2, "with_transforms": false}});
    let mut doc = doc_of(source);
    doc["sections"][0]["panels"].as_array_mut().unwrap().push(reuse);
    doc["sections"][0]["panels"][1]["grid"]["y"] = json!(8);
    let e = errors_of(&doc);
    assert!(
        e.iter().any(|e| e.pointer == "/sections/0/panels/1/data/reuse/panel" && e.code == ErrorCode::BadReference),
        "{e:#?}"
    );
}

#[test]
fn the_style_members_of_a_series_are_not_for_a_calendar() {
    for member in ["line_width", "draw", "axis_placement", "soft_min"] {
        let mut p = calendar_panel(options());
        p["fields"]["defaults"] = json!({member: if member == "draw" { json!("line") } else if member == "axis_placement" { json!("left") } else { json!(2) }});
        let e = errors_of(&doc_of(p));
        assert!(e.iter().any(|e| e.code == ErrorCode::NotPermitted), "{member}: {e:#?}");
    }
    // The members that every type has stay valid.
    let mut p = calendar_panel(options());
    p["fields"]["defaults"] = json!({"unit": "none", "decimals": 1, "no_value": "none", "display_name": "n", "links": [{"title": "t", "url": "/d/x?t=${__value.time}", "target_blank": false}]});
    assert!(errors_of(&doc_of(p)).is_empty());
}

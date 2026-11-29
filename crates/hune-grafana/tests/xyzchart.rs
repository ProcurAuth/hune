// SPDX-License-Identifier: MIT OR Apache-2.0
//! The importer of the plugin panel `grafana-xyzchart-panel` (case I65 of 16.13; 15.6, 4.33m). The forms v1,
//! v2alpha1 and v2beta1.
//!
//! The plugin writes the colours of the theme into its options. It has no field configuration, so the importer drops
//! each member of `fieldConfig`. The colour of the points goes to `fields.defaults.color`.

mod common;

use common::*;
use hune_grafana::{Class, DashboardResult, Fallback, ImportOptions, import_dashboard, parse_acceptance_file};
use serde_json::{Value, json};

const PLUGIN: &str = "grafana-xyzchart-panel";

/// A panel of the plugin with the options `options`, and one query.
fn xyz(options: Value) -> Value {
    let mut p = panel(1, PLUGIN, 0);
    p["targets"] = json!([target("SELECT a, b, c FROM t")]);
    p["options"] = options;
    p["pluginVersion"] = json!("0.1.0");
    p
}

/// The options that the plugin saves for a new panel (measured on Grafana 12.4.2).
fn saved_defaults() -> Value {
    json!({"hudBgColor": "#22252b", "pointColor": "red", "pointSize": 5, "seriesMapping": "auto", "themeColor": "#ffffff"})
}

fn options_of(options: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![xyz(options)], vec![]))))["options"].clone()
}

fn colour_of(options: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![xyz(options)], vec![]))))["fields"]["defaults"]["color"].clone()
}

#[test]
fn a_new_panel_of_the_plugin_imports_with_no_item() {
    let r = run_plain(&dash(vec![xyz(saved_defaults())], vec![]));
    no_items(&r);
    let d = doc(&r);
    let p = first_panel(&d);
    assert_eq!(p["type"], "xyzchart");
    assert_eq!(
        p["options"],
        json!({"x_field": null, "y_field": null, "z_field": null, "point_scale": 5, "mouse_wheel_zoom": true})
    );
    assert_eq!(p["fields"]["defaults"]["color"], json!({"mode": "fixed", "fixed": "red"}));
    assert_eq!(p["fields"]["overrides"], json!([]));
    // A panel with no options gets the same document: `red` and 5 are the defaults of the plugin.
    let r = run_plain(&dash(vec![xyz(json!({}))], vec![]));
    no_items(&r);
    assert_eq!(first_panel(&doc(&r))["options"], p["options"]);
}

#[test]
fn the_auto_mapping_gives_the_x_name_and_the_null_rule() {
    let mut o = saved_defaults();
    o["dims"] = json!({"frame": 0, "x": "age"});
    let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
    no_items(&r);
    let got = options_of(o.clone());
    assert_eq!(
        (got["x_field"].clone(), got["y_field"].clone(), got["z_field"].clone()),
        (json!("age"), json!(null), json!(null))
    );
    // A frame other than 0 has no equal in format 2: `unsupported` with the first frame.
    o["dims"] = json!({"frame": 2, "x": "age"});
    let r = run_plain(&dash(vec![xyz(o)], vec![]));
    let item = one_item(&r, "options.dims.frame");
    assert_eq!(item.class, Class::Unsupported);
    assert_eq!(item.fallback, Some(Fallback::other("the first frame")));
    // The plugin ignores `series` in the auto mapping: the member is `dropped`, and the names are not read.
    let mut o = saved_defaults();
    o["series"] = json!({"x": "a", "y": "b", "z": "c"});
    let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
    assert_eq!(one_item(&r, "options.series").class, Class::Dropped);
    assert_eq!(options_of(o)["y_field"], json!(null));
    // A value other than `manual` acts as `auto` in the plugin.
    let mut o = saved_defaults();
    o["seriesMapping"] = json!("manuel");
    let r = run_plain(&dash(vec![xyz(o)], vec![]));
    assert_eq!(one_item(&r, "options.seriesMapping").class, Class::Changed);
}

#[test]
fn the_manual_mapping_gives_three_names() {
    let mut o = saved_defaults();
    o["seriesMapping"] = json!("manual");
    o["series"] = json!({"x": "a", "y": "b", "z": "c"});
    o["dims"] = json!({"frame": 0, "x": "y"});
    let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
    // `dims` is ignored in the manual mapping: its name is listed, and `frame` 0 is metadata.
    assert_eq!(r.items.len(), 1, "{:#?}", r.items);
    assert_eq!((r.items[0].member.as_str(), r.items[0].class), ("options.dims", Class::Dropped));
    let got = options_of(o.clone());
    assert_eq!(
        (got["x_field"].clone(), got["y_field"].clone(), got["z_field"].clone()),
        (json!("a"), json!("b"), json!("c"))
    );
    // A name that is not named: the plugin shows "Incorrect data", and the document picks the field.
    o["series"] = json!({"x": "a", "y": "b"});
    o.as_object_mut().unwrap().remove("dims");
    let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
    assert_eq!(one_item(&r, "options.series").class, Class::Changed);
    assert_eq!(options_of(o.clone())["z_field"], json!(null));
    // A name that is not a text is `unsupported` with `null`.
    o["series"] = json!({"x": 3, "y": "", "z": "c"});
    let r = run_plain(&dash(vec![xyz(o)], vec![]));
    for m in ["options.series.x", "options.series.y"] {
        let item = one_item(&r, m);
        assert_eq!((item.class, item.fallback.clone()), (Class::Unsupported, Some(Fallback::other("null"))), "{m}");
    }
    // Two equal names cannot be a document (4.33m, rule 2): the later one is `unsupported` with `null`.
    let mut o = saved_defaults();
    o["seriesMapping"] = json!("manual");
    o["series"] = json!({"x": "a", "y": "a", "z": "a"});
    let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
    assert!(r.items.iter().filter(|i| i.class == Class::Unsupported).count() == 2, "{:#?}", r.items);
    let got = options_of(o);
    assert_eq!(
        (got["x_field"].clone(), got["y_field"].clone(), got["z_field"].clone()),
        (json!("a"), json!(null), json!(null))
    );
}

#[test]
fn the_colour_of_the_points_is_the_fixed_colour_of_the_field() {
    // The names of the palette and `#rrggbb` are the colours that the plugin draws.
    for c in ["red", "dark-blue", "super-light-purple", "semi-dark-green", "light-orange", "#00ff00", "#ABCDEF"] {
        let mut o = saved_defaults();
        o["pointColor"] = json!(c);
        let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
        no_items(&r);
        assert_eq!(colour_of(o), json!({"mode": "fixed", "fixed": c}), "{c}");
    }
    // The plugin draws white for these colours. The document keeps the colour that the author typed.
    for c in ["text", "transparent", "#abc", "#00ff0080", "rgb(0, 200, 0)"] {
        let mut o = saved_defaults();
        o["pointColor"] = json!(c);
        let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
        assert_eq!(one_item(&r, "options.pointColor").class, Class::Changed, "{c}");
        assert_eq!(colour_of(o), json!({"mode": "fixed", "fixed": c}), "{c}");
    }
    // A text that is no colour, and a value that is no text: `unsupported`, and white, as the plugin draws.
    for c in [json!("not a colour"), json!("rgb(1,2,3)"), json!(5), json!("")] {
        let mut o = saved_defaults();
        o["pointColor"] = c.clone();
        let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
        assert_eq!(one_item(&r, "options.pointColor").class, Class::Unsupported, "{c}");
        assert_eq!(colour_of(o), json!({"mode": "fixed", "fixed": "#ffffff"}), "{c}");
    }
}

#[test]
fn the_size_of_a_point_maps_as_a_whole_percent_of_the_cube() {
    for v in [1, 5, 12, 20] {
        let mut o = saved_defaults();
        o["pointSize"] = json!(v);
        no_items(&run_plain(&dash(vec![xyz(o.clone())], vec![])));
        assert_eq!(options_of(o)["point_scale"], json!(v));
    }
    for v in [json!(0), json!(21), json!(-3), json!(2.5), json!("5"), json!(1000)] {
        let mut o = saved_defaults();
        o["pointSize"] = v.clone();
        let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
        let item = one_item(&r, "options.pointSize");
        assert_eq!((item.class, item.fallback.clone()), (Class::Unsupported, Some(Fallback::other("5"))), "{v}");
        assert_eq!(options_of(o)["point_scale"], json!(5), "{v}");
    }
}

#[test]
fn the_field_configuration_is_dropped_and_the_options_of_other_panels_are_listed() {
    let mut p = xyz(saved_defaults());
    p["fieldConfig"] = json!({
        "defaults": {"unit": "bytes", "color": {"mode": "palette-classic"}, "decimals": 0, "custom": {}},
        "overrides": [{"matcher": {"id": "byName", "options": "a"}, "properties": [{"id": "unit", "value": "s"}]}]
    });
    p["options"]["legend"] = json!({"showLegend": true});
    p["options"]["tooltip"] = json!({"mode": "single"});
    let r = run(&dash(vec![p.clone()], vec![]));
    for m in ["fieldConfig.defaults.unit", "fieldConfig.defaults.color", "fieldConfig.overrides.0"] {
        let item = one_item(&r, m);
        assert_eq!(item.class, Class::Dropped, "{m}");
        assert!(item.reason.contains("ignored by the plugin"), "{}", item.reason);
    }
    // `decimals` 0 and `custom` {} turn nothing on: metadata. The members of a panel that the plugin has not are unknown.
    assert!(items_with(&r, "fieldConfig.defaults.decimals").is_empty(), "{:#?}", r.items);
    assert!(items_with(&r, "fieldConfig.defaults.custom").is_empty(), "{:#?}", r.items);
    assert_eq!(one_item(&r, "options.legend").class, Class::Unsupported);
    assert_eq!(one_item(&r, "options.tooltip").class, Class::Unsupported);
    // Nothing of it is in the document: the `unit` would change the picture.
    let d = doc(&r);
    let f = &first_panel(&d)["fields"];
    assert_eq!(f["defaults"], json!({"color": {"mode": "fixed", "fixed": "red"}}));
    assert_eq!(f["overrides"], json!([]));
    // An empty configuration gives no item.
    no_items(&run_plain(&dash(vec![xyz(saved_defaults())], vec![])));
}

/// A v2 dashboard with one plugin panel.
fn v2_xyz(form: &str) -> Value {
    let beta = form == "beta1";
    let spec = json!({"rawSql": "SELECT a, b, c FROM app.t", "editorType": "sql", "format": 1});
    let query = if beta {
        json!({"kind": "DataQuery", "group": "grafana-clickhouse-datasource", "version": "v0", "datasource": {"name": "clickhouse"}, "spec": spec})
    } else {
        json!({"kind": "grafana-clickhouse-datasource", "spec": spec})
    };
    let mut panel_query = json!({"kind": "PanelQuery", "spec": {"query": query, "refId": "A", "hidden": false}});
    if !beta {
        panel_query["spec"]["datasource"] = ch();
    }
    let options = json!({"seriesMapping": "manual", "series": {"x": "a", "y": "b", "z": "c"}, "pointColor": "blue", "pointSize": 7, "themeColor": "#000000", "hudBgColor": "#ffffff"});
    let viz = if beta {
        json!({"kind": "VizConfig", "group": PLUGIN, "version": "0.1.0", "spec": {"options": options, "fieldConfig": {"defaults": {}, "overrides": []}}})
    } else {
        json!({"kind": PLUGIN, "spec": {"pluginVersion": "0.1.0", "options": options, "fieldConfig": {"defaults": {}, "overrides": []}}})
    };
    json!({
        "apiVersion": format!("dashboard.grafana.app/v2{form}"),
        "kind": "Dashboard",
        "metadata": {"name": "xyzv2", "namespace": "default", "resourceVersion": "1"},
        "spec": {"title": "V2 xyz", "description": "", "tags": [], "cursorSync": "Off",
            "timeSettings": {"from": "now-6h", "to": "now", "timezone": "utc", "autoRefresh": ""},
            "variables": [],
            "elements": {"panel-1": {"kind": "Panel", "spec": {"id": 1, "title": "Cube", "description": "", "links": [],
                "data": {"kind": "QueryGroup", "spec": {"queries": [panel_query], "transformations": [], "queryOptions": {}}},
                "vizConfig": viz}}},
            "layout": {"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {"x": 0, "y": 0,
                "width": 24, "height": 8, "element": {"kind": "ElementReference", "name": "panel-1"}}}]}}
        }
    })
}

#[test]
fn the_v2_forms_and_the_first_query() {
    for form in ["alpha1", "beta1"] {
        let d = v2_xyz(form);
        let first = import_dashboard(&d, &ImportOptions::with_source_map(&[("clickhouse", "prod")]));
        let mut o = ImportOptions::with_source_map(&[("clickhouse", "prod")]);
        let ids: Vec<String> = first.items.iter().map(|i| i.id.clone()).collect();
        o.accept = parse_acceptance_file(&ids.join("\n")).expect("acceptance");
        let r = import_dashboard(&d, &o);
        assert_eq!(r.result, DashboardResult::WouldWrite, "{form}: {:#?}", r.items);
        assert!(r.items.iter().all(|i| i.class != Class::Unsupported), "{form}: {:#?}", r.items);
        let p = first_panel(&doc(&r)).clone();
        assert_eq!(p["type"], "xyzchart", "{form}");
        assert_eq!(
            p["options"],
            json!({"x_field": "a", "y_field": "b", "z_field": "c", "point_scale": 7, "mouse_wheel_zoom": true}),
            "{form}"
        );
        assert_eq!(p["fields"]["defaults"]["color"], json!({"mode": "fixed", "fixed": "blue"}), "{form}");
    }
    // The panel draws one frame: it keeps the first query only (4.15a, rule 7).
    let mut p = xyz(saved_defaults());
    let mut second = p["targets"][0].clone();
    second["refId"] = json!("B");
    p["targets"].as_array_mut().unwrap().push(second);
    let r = run(&dash(vec![p], vec![]));
    assert_eq!(one_item(&r, "targets.1").class, Class::Unsupported);
    assert!(first_panel(&doc(&r))["data"].get("extra_queries").is_none());
}

#[test]
fn a_control_character_in_a_field_name_is_one_item_and_the_dashboard_imports() {
    for bad in ["a\u{1}", "a\tb", "a\u{7f}"] {
        // The auto mapping reads `dims.x`. The manual mapping reads the three members of `series`.
        let mut o = saved_defaults();
        o["dims"] = json!({"frame": 0, "x": bad});
        let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
        let item = one_item(&r, "options.dims.x");
        assert_eq!((item.class, item.fallback.clone()), (Class::Unsupported, Some(Fallback::other("null"))), "{bad:?}");
        assert_eq!(options_of(o)["x_field"], json!(null), "{bad:?}");
        let mut o = saved_defaults();
        o["seriesMapping"] = json!("manual");
        o["series"] = json!({"x": bad, "y": bad, "z": bad});
        let r = run_plain(&dash(vec![xyz(o.clone())], vec![]));
        for member in ["options.series.x", "options.series.y", "options.series.z"] {
            let item = one_item(&r, member);
            assert_eq!(
                (item.class, item.fallback.clone()),
                (Class::Unsupported, Some(Fallback::other("null"))),
                "{member} {bad:?}"
            );
        }
        let got = options_of(o);
        assert_eq!(
            (got["x_field"].clone(), got["y_field"].clone(), got["z_field"].clone()),
            (json!(null), json!(null), json!(null)),
            "{bad:?}"
        );
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The importer of the Calendar Heatmap panel (15.6, 4.33l, I64). The plugin id maps to the type `calendar_heatmap`.
//! The options of the plugin map to the closed options of 4.33l. The members of the field configuration that the plugin
//! ignores are metadata or `dropped` items.

mod common;

use common::*;
use hune_grafana::{Class, DashboardImport, Fallback, import_dashboard};
use serde_json::{Value, json};

const PLUGIN: &str = "tim012432-calendarheatmap-panel";

/// The options that the plugin saves for a new panel.
fn plugin_defaults() -> Value {
    json!({
        "aggregation": "sum", "autoRectSize": true, "colorScheme": "green", "customColor": "#22c55e", "enableDataLinks": true,
        "gradientColorHigh": "#ef4444", "gradientColorLow": "#3b82f6",
        "monthLabelCustom": "Jan,Feb,Mar,Apr,May,Jun,Jul,Aug,Sep,Oct,Nov,Dec", "monthLabelMode": "default",
        "radius": 2, "rectSize": 11, "showLegend": true, "showMonthLabels": true, "showTooltip": true,
        "showWeekLabels": true, "space": 3, "useTimeRangeOfData": false,
        "weekLabelCustom": "Sun,Mon,Tue,Wed,Thu,Fri,Sat", "weekLabelMode": "default", "weekStart": "sunday"
    })
}

/// The field configuration that Grafana saves for a new panel of the plugin.
fn grafana_field_config() -> Value {
    json!({"defaults": {"mappings": [], "thresholds": {"mode": "absolute", "steps": [{"color": "green", "value": 0}, {"color": "red", "value": 80}]}}, "overrides": []})
}

fn calendar(options: Value, field_config: Value) -> Value {
    let mut p = panel(1, PLUGIN, 0);
    p["targets"] = json!([target("SELECT toStartOfDay(ts) AS time, count() AS value FROM t GROUP BY time")]);
    p["options"] = options;
    p["fieldConfig"] = field_config;
    p
}

fn one(options: Value) -> DashboardImport {
    run_plain(&dash(vec![calendar(options, grafana_field_config())], vec![]))
}

fn opts(o: &Value) -> Value {
    let mut d = plugin_defaults();
    for (k, v) in o.as_object().unwrap() {
        d[k] = v.clone();
    }
    d
}

fn out_options(options: Value, field_config: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![calendar(options, field_config)], vec![]))))["options"].clone()
}

fn out_fields(options: Value, field_config: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![calendar(options, field_config)], vec![]))))["fields"].clone()
}

fn colour_of(scheme: &str) -> Value {
    out_options(opts(&json!({"colorScheme": scheme})), grafana_field_config())["color"].clone()
}

fn colour(mode: &str, scheme: &str, fill: &str, steps: i64) -> Value {
    json!({"mode": mode, "scheme": scheme, "fill": fill, "scale": "exponential", "exponent": 0.5, "steps": steps, "reverse": false, "min": 0, "max": null})
}

#[test]
fn the_default_panel_of_the_plugin_gives_the_new_panel_with_one_item() {
    let r = one(plugin_defaults());
    // The items are the rounding of a day value and the colour scheme: green becomes the scheme `greens` with four steps.
    let members: Vec<_> = r.items.iter().map(|i| (i.member.as_str(), i.class)).collect();
    assert_eq!(
        members,
        [("options.aggregation", Class::Changed), ("options.colorScheme", Class::Changed)],
        "{:#?}",
        r.items
    );
    assert!(r.items[0].reason.contains("2 decimals"), "{}", r.items[0].reason);
    let d = doc(&run(&dash(vec![calendar(plugin_defaults(), grafana_field_config())], vec![])));
    let p = first_panel(&d);
    assert_eq!(p["type"], "calendar_heatmap");
    assert_eq!(
        p["options"],
        json!({
            "calc": "total", "range": "panel", "week_start": "sunday", "color": colour("scheme", "greens", "dark-green", 4),
            "hide_le": 0, "cell_gap": 3, "show_month_labels": true, "show_weekday_labels": true, "show_legend": true,
            "tooltip": {"mode": "single"}
        })
    );
    assert_eq!(p["fields"], json!({"defaults": {}, "overrides": []}));
    // A panel with no options gives the same options, with the item of the default scheme `green`.
    let empty = json!({"defaults": {}, "overrides": []});
    let r = run_plain(&dash(vec![calendar(json!({}), empty.clone())], vec![]));
    let members: Vec<_> = r.items.iter().map(|i| (i.member.as_str(), i.class)).collect();
    assert_eq!(
        members,
        [("options.aggregation", Class::Changed), ("options.colorScheme", Class::Changed)],
        "{:#?}",
        r.items
    );
    assert_eq!(out_options(json!({}), empty), p["options"]);
}

#[test]
fn the_scheme_custom_with_no_colour_takes_the_default_colour_of_the_plugin() {
    let mut o = plugin_defaults();
    o["colorScheme"] = json!("custom");
    o.as_object_mut().unwrap().remove("customColor");
    let r = one(o.clone());
    assert_eq!(r.items.len(), 2, "{:#?}", r.items);
    assert!(r.items.iter().all(|i| i.class == Class::Changed), "{:#?}", r.items);
    let got = out_options(o, grafana_field_config());
    assert_eq!(got["color"], colour("opacity", "greens", "#22c55e", 4));
}

#[test]
fn each_option_maps_to_its_member() {
    for (plugin, hune) in [
        ("sum", "total"),
        ("count", "count"),
        ("avg", "mean"),
        ("max", "max"),
        ("min", "min"),
        ("last", "last_not_null"),
        ("first", "first_not_null"),
    ] {
        let o = out_options(opts(&json!({"aggregation": plugin})), grafana_field_config());
        assert_eq!(o["calc"], hune, "{plugin}");
    }
    for ws in ["sunday", "monday", "saturday"] {
        assert_eq!(out_options(opts(&json!({"weekStart": ws})), grafana_field_config())["week_start"], ws);
    }
    let o = out_options(
        opts(
            &json!({"useTimeRangeOfData": true, "space": 7, "showLegend": false, "showMonthLabels": false, "showWeekLabels": false, "showTooltip": false}),
        ),
        grafana_field_config(),
    );
    assert_eq!(
        (
            o["range"].clone(),
            o["cell_gap"].clone(),
            o["show_legend"].clone(),
            o["show_month_labels"].clone(),
            o["show_weekday_labels"].clone()
        ),
        (json!("data"), json!(7), json!(false), json!(false), json!(false))
    );
    assert_eq!(o["tooltip"], json!({"mode": "hidden"}));
    assert_eq!(o["hide_le"], json!(0));
    // `space` is a whole number from 0 to 25. Another value is `unsupported`, with the gap 3.
    for bad in [json!(26), json!(-1), json!(2.5), json!("3")] {
        let r = one(opts(&json!({"space": bad.clone()})));
        assert!(r.items.iter().any(|i| i.member == "options.space" && i.class == Class::Unsupported), "{bad}");
        assert_eq!(out_options(opts(&json!({"space": bad})), grafana_field_config())["cell_gap"], 3);
    }
    let r = one(opts(&json!({"aggregation": "median"})));
    assert!(r.items.iter().any(|i| i.member == "options.aggregation" && i.class == Class::Unsupported));
    let r = one(opts(&json!({"weekStart": "tuesday"})));
    assert!(r.items.iter().any(|i| i.member == "options.weekStart" && i.class == Class::Unsupported));
}

#[test]
fn the_unit_of_the_plugin_is_the_unit_of_the_field() {
    let f = out_fields(opts(&json!({"conversionUnit": "bytes"})), grafana_field_config());
    assert_eq!(f["defaults"], json!({"unit": "bytes"}));
    // The plugin applies the unit to the tooltip and the legend only: Hune applies it to the card too, so the unit is `changed`.
    let r = one(opts(&json!({"conversionUnit": "bytes"})));
    let item = r.items.iter().find(|i| i.member == "options.conversionUnit").expect("item");
    assert_eq!(item.class, Class::Changed);
    assert!(item.reason.contains("View data"), "{}", item.reason);
    let r = one(opts(&json!({"conversionUnit": ""})));
    assert!(r.items.iter().all(|i| i.member != "options.conversionUnit"), "{:#?}", r.items);
    // The unit of the field configuration is ignored by the plugin: it is `dropped` and writes nothing.
    let fc = json!({"defaults": {"unit": "percent", "decimals": 3}, "overrides": []});
    let r = one_with_fc(plugin_defaults(), fc.clone());
    let ignored: Vec<_> =
        r.items.iter().filter(|i| i.class == Class::Dropped && i.reason == "ignored by the plugin").collect();
    assert_eq!(ignored.len(), 2, "{:#?}", r.items);
    assert_eq!(out_fields(plugin_defaults(), fc), json!({"defaults": {}, "overrides": []}));
    // A unit that Hune does not know is `unsupported`, and the unit is removed.
    let r = one(opts(&json!({"conversionUnit": "lumens_per_banana"})));
    let item = r.items.iter().find(|i| i.member == "options.conversionUnit").expect("item");
    assert_eq!(item.class, Class::Unsupported);
    assert_eq!(item.fallback, Some(Fallback::other("unit removed")));
}

fn one_with_fc(options: Value, fc: Value) -> DashboardImport {
    run_plain(&dash(vec![calendar(options, fc)], vec![]))
}

#[test]
fn the_colour_schemes_become_the_colour_scale() {
    for (plugin, hune) in
        [("green", "greens"), ("blue", "blues"), ("red", "reds"), ("purple", "purples"), ("orange", "oranges")]
    {
        assert_eq!(colour_of(plugin), colour("scheme", hune, "dark-green", 4), "{plugin}");
        let r = one(opts(&json!({"colorScheme": plugin})));
        assert_eq!(one_item(&r, "options.colorScheme").class, Class::Changed);
    }
    assert_eq!(colour_of("yellow"), colour("scheme", "yl_or_rd", "dark-green", 4));
    // The colour `custom` becomes the mode `opacity` with the colour of the plugin.
    let o = out_options(opts(&json!({"colorScheme": "custom", "customColor": "#3366cc"})), grafana_field_config());
    assert_eq!(o["color"], colour("opacity", "greens", "#3366cc", 4));
    let r = one(opts(&json!({"colorScheme": "custom", "customColor": "#3366cc"})));
    assert_eq!(one_item(&r, "options.colorScheme").class, Class::Changed);
    // A colour that 4.19 refuses is `unsupported`; the scale is the default.
    let r = one(opts(&json!({"colorScheme": "custom", "customColor": "notacolor"})));
    assert!(
        r.items.iter().any(|i| i.member == "options.customColor" && i.class == Class::Unsupported),
        "{:#?}",
        r.items
    );
    assert_eq!(
        out_options(opts(&json!({"colorScheme": "custom", "customColor": "notacolor"})), grafana_field_config())["color"],
        colour("scheme", "greens", "dark-green", 4)
    );
    // The gradient between two colours has no equal: the scheme `blues` with 10 steps.
    let r = one(opts(&json!({"colorScheme": "custom-gradient"})));
    let item = one_item(&r, "options.colorScheme");
    assert_eq!(item.class, Class::Unsupported);
    assert_eq!(item.fallback, Some(Fallback::other("the scheme blues with 10 steps")));
    assert_eq!(colour_of("custom-gradient"), colour("scheme", "blues", "dark-green", 10));
    // A name that the plugin does not know is `unsupported`; the scale is the default.
    let r = one(opts(&json!({"colorScheme": "pink"})));
    assert_eq!(one_item(&r, "options.colorScheme").class, Class::Unsupported);
    assert_eq!(colour_of("pink"), colour("scheme", "greens", "dark-green", 4));
}

#[test]
fn the_members_that_have_no_equal_are_listed() {
    // `emptyColor`, `autoRectSize` equal to `false` with `rectSize`, `radius`, the label modes and the custom lists.
    let r = one(opts(&json!({
        "emptyColor": "#e5e7eb", "autoRectSize": false, "rectSize": 20, "radius": 6,
        "monthLabelMode": "number", "weekLabelMode": "custom", "weekLabelCustom": "So,Mo,Di,Mi,Do,Fr,Sa"
    })));
    assert_eq!(one_item(&r, "options.emptyColor").class, Class::Changed);
    assert_eq!(one_item(&r, "options.autoRectSize").class, Class::Changed);
    assert_eq!(one_item(&r, "options.rectSize").class, Class::Dropped);
    assert_eq!(one_item(&r, "options.radius").class, Class::Dropped);
    assert_eq!(one_item(&r, "options.monthLabelMode").class, Class::Changed);
    assert_eq!(one_item(&r, "options.weekLabelMode").class, Class::Changed);
    assert_eq!(one_item(&r, "options.weekLabelCustom").class, Class::Dropped);
    // Metadata: the hidden values of the default panel and an absent empty colour.
    let r = one(opts(&json!({"monthLabelMode": "default", "radius": 2, "autoRectSize": true, "rectSize": 40})));
    assert!(
        r.items.iter().all(|i| i.member == "options.colorScheme" || i.member == "options.aggregation"),
        "{:#?}",
        r.items
    );
    // The panel is importable and its options stay the defaults.
    let o = out_options(
        opts(&json!({"emptyColor": "#e5e7eb", "autoRectSize": false, "radius": 6, "monthLabelMode": "number"})),
        grafana_field_config(),
    );
    assert_eq!(o["cell_gap"], 3);
    assert_eq!(o["show_month_labels"], true);
}

#[test]
fn the_data_links_map_with_their_tokens() {
    let links = json!([{"title": "Day", "url": "/d/abc?d=${__rect.date}&v=${__rect.value}", "targetBlank": true}]);
    let fc = json!({"defaults": {"links": links.clone()}, "overrides": []});
    let r = one_with_fc(plugin_defaults(), fc.clone());
    assert_eq!(one_item(&r, "fieldConfig.defaults.links.0.url").class, Class::Changed);
    let f = out_fields(plugin_defaults(), fc.clone());
    assert_eq!(
        f["defaults"]["links"],
        json!([{"title": "Day", "url": "/d/abc?d=${__value.time}&v=${__value.numeric}", "target_blank": true}])
    );
    // The tokens `__value.time` and `__value.raw` of the plugin name one row of the day: `changed`.
    let fc2 = json!({"defaults": {"links": [{"title": "T", "url": "/x?t=${__value.time}&r=${__value.raw}"}]}, "overrides": []});
    let r = one_with_fc(plugin_defaults(), fc2);
    assert!(
        r.items.iter().any(|i| i.class == Class::Changed && i.member.starts_with("fieldConfig.defaults.links")),
        "{:#?}",
        r.items
    );
    // With `enableDataLinks` equal to `false` the links are not written, and the item is listed.
    let r = one_with_fc(opts(&json!({"enableDataLinks": false})), fc.clone());
    assert_eq!(one_item(&r, "options.enableDataLinks").class, Class::Changed);
    assert_eq!(out_fields(opts(&json!({"enableDataLinks": false})), fc), json!({"defaults": {}, "overrides": []}));
    // A link of an override is `unsupported`; the property is removed.
    let fc3 = json!({"defaults": {}, "overrides": [{"matcher": {"id": "byName", "options": "value"}, "properties": [{"id": "links", "value": links}]}]});
    let r = one_with_fc(plugin_defaults(), fc3.clone());
    assert!(
        r.items.iter().any(|i| i.class == Class::Unsupported && i.fallback == Some(Fallback::PropertyRemoved)),
        "{:#?}",
        r.items
    );
    assert_eq!(out_fields(plugin_defaults(), fc3)["overrides"], json!([]));
}

#[test]
fn the_members_that_the_plugin_ignores_are_metadata_or_dropped() {
    // The defaults of Grafana are metadata.
    let r = one(plugin_defaults());
    assert!(r.items.iter().all(|i| !i.member.starts_with("fieldConfig")), "{:#?}", r.items);
    // Another value is listed with the reason "ignored by the plugin".
    let fc = json!({"defaults": {
        "min": 0, "max": 10, "color": {"mode": "palette-classic"}, "noValue": "none", "displayName": "n",
        "thresholds": {"mode": "absolute", "steps": [{"color": "blue", "value": null}]},
        "mappings": [{"type": "value", "options": {"1": {"text": "one"}}}], "custom": {"hideFrom": {"viz": true}}
    }, "overrides": [{"matcher": {"id": "byName", "options": "value"}, "properties": [{"id": "unit", "value": "bytes"}]}]});
    let r = one_with_fc(plugin_defaults(), fc.clone());
    let dropped: Vec<_> = r.items.iter().filter(|i| i.class == Class::Dropped).collect();
    assert!(dropped.len() >= 8, "{:#?}", r.items);
    assert!(dropped.iter().all(|i| i.reason == "ignored by the plugin"));
    assert_eq!(out_fields(plugin_defaults(), fc), json!({"defaults": {}, "overrides": []}));
}

#[test]
fn a_second_target_is_unsupported_and_removed() {
    let mut p = calendar(plugin_defaults(), grafana_field_config());
    let mut second = target("SELECT 2");
    second["refId"] = json!("B");
    p["targets"] = json!([p["targets"][0].clone(), second]);
    let r = run_plain(&dash(vec![p.clone()], vec![]));
    assert!(r.items.iter().any(|i| i.class == Class::Unsupported && i.member.starts_with("targets")), "{:#?}", r.items);
    // The reason names every type that draws one frame, not one type only (4.15a, rule 7).
    let why = r.items.iter().find(|i| i.member.starts_with("targets")).map(|i| i.reason.clone()).unwrap_or_default();
    assert!(["calendar heatmap", "treemap", "3-D chart", "service graph"].iter().all(|t| why.contains(t)), "{why}");
    let d = doc(&run(&dash(vec![p], vec![])));
    assert!(first_panel(&d)["data"].get("extra_queries").is_none());
}

#[test]
fn the_v2_forms_give_the_same_document() {
    for form in ["alpha1", "beta1"] {
        let viz = if form == "alpha1" {
            json!({"kind": PLUGIN, "spec": {"pluginVersion": "1.2.1", "options": plugin_defaults(), "fieldConfig": grafana_field_config()}})
        } else {
            json!({"kind": "VizConfig", "group": PLUGIN, "version": "1.2.1", "spec": {"options": plugin_defaults(), "fieldConfig": grafana_field_config()}})
        };
        let spec = json!({"rawSql": "SELECT 1", "format": 1, "editorType": "sql", "queryType": "table", "pluginVersion": "4.5.1"});
        let q = if form == "alpha1" {
            json!({"kind": "PanelQuery", "spec": {"query": {"kind": "grafana-clickhouse-datasource", "spec": spec},
                "datasource": {"type": "grafana-clickhouse-datasource", "uid": "clickhouse"}, "refId": "A", "hidden": false}})
        } else {
            json!({"kind": "PanelQuery", "spec": {"query": {"kind": "DataQuery", "group": "grafana-clickhouse-datasource", "version": "v0",
                "datasource": {"name": "clickhouse"}, "spec": spec}, "refId": "A", "hidden": false}})
        };
        let element = json!({"kind": "Panel", "spec": {"id": 1, "title": "Days", "description": "", "links": [],
            "data": {"kind": "QueryGroup", "spec": {"queries": [q], "transformations": [], "queryOptions": {}}}, "vizConfig": viz}});
        let layout = json!({"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {"x": 0, "y": 0, "width": 12, "height": 4, "element": {"kind": "ElementReference", "name": "panel-1"}}}]}});
        let d = json!({
            "apiVersion": format!("dashboard.grafana.app/v2{}", if form == "alpha1" { "alpha1" } else { "beta1" }),
            "kind": "Dashboard",
            "metadata": {"name": "t2", "namespace": "default", "resourceVersion": "1", "annotations": {"grafana.app/folder": "fe1"}},
            "spec": {"title": "V2 test", "description": "", "tags": [], "cursorSync": "Off",
                "timeSettings": {"from": "now-6h", "to": "now", "timezone": "utc", "autoRefresh": ""},
                "variables": [], "elements": {"panel-1": element}, "layout": layout}
        });
        let r = import_dashboard(&d, &base_options());
        let members: Vec<_> = r.items.iter().map(|i| i.member.as_str()).collect();
        assert_eq!(members, ["options.aggregation", "options.colorScheme"], "{form}: {:#?}", r.items);
        let out = doc(&run(&d));
        let p = first_panel(&out);
        assert_eq!(p["type"], "calendar_heatmap", "{form}");
        assert_eq!(p["options"]["color"], colour("scheme", "greens", "dark-green", 4), "{form}");
    }
}

#[test]
fn a_panel_with_every_option_changed_is_importable() {
    let all = json!({
        "aggregation": "avg", "autoRectSize": false, "colorScheme": "custom-gradient", "conversionUnit": "bytes",
        "customColor": "#ff00ff", "emptyColor": "#e5e7eb", "enableDataLinks": false, "gradientColorHigh": "#7e22ce",
        "gradientColorLow": "#fde047", "monthLabelCustom": "J,F,M,A,M,J,J,A,S,O,N,D", "monthLabelMode": "custom", "radius": 6,
        "rectSize": 16, "showLegend": false, "showMonthLabels": false, "showTooltip": false, "showWeekLabels": false, "space": 5,
        "useTimeRangeOfData": true, "weekLabelCustom": "So,Mo,Di,Mi,Do,Fr,Sa", "weekLabelMode": "custom", "weekStart": "monday"
    });
    let fc = json!({"defaults": {"links": [{"title": "Day", "url": "http://example.test/?d=${__rect.date}"}],
        "mappings": [], "thresholds": {"mode": "absolute", "steps": [{"color": "green", "value": 0}, {"color": "red", "value": 80}]}}, "overrides": []});
    let o = out_options(all, fc.clone());
    assert_eq!(
        o,
        json!({
            "calc": "mean", "range": "data", "week_start": "monday", "color": colour("scheme", "blues", "dark-green", 10),
            "hide_le": 0, "cell_gap": 5, "show_month_labels": false, "show_weekday_labels": false, "show_legend": false,
            "tooltip": {"mode": "hidden"}
        })
    );
    let f = out_fields(json!({"enableDataLinks": false, "conversionUnit": "bytes"}), fc);
    assert_eq!(f["defaults"], json!({"unit": "bytes"}));
}

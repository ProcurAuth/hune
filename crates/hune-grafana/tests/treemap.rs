// SPDX-License-Identifier: MIT OR Apache-2.0
//! The importer of the Treemap panel of Grafana (`marcusolsson-treemap-panel`, 15.6, 4.33j, I62): the panel JSON that
//! Grafana saves for a new panel and for a panel with each option changed, each row of 15.6, and the forms v1, v2alpha1
//! and v2beta1. The names of the fields are synthetic.

mod common;

use common::*;
use hune_grafana::{Class, DashboardImport, DashboardResult, ImportOptions, import_dashboard, parse_acceptance_file};
use serde_json::{Value, json};

/// The first words of the item that every dashboard with a treemap has (15.6, the row of the data).
const DIFFERENCES: &str = "the treemap of Hune has its own closed rules for the data";

fn tree(options: Value, defaults: Value) -> Value {
    let mut p = panel(1, "marcusolsson-treemap-panel", 0);
    p["targets"] = json!([target("SELECT g, name, size, val FROM t.sizes")]);
    p["options"] = options;
    p["fieldConfig"] = json!({"defaults": defaults, "overrides": []});
    p
}

fn one(p: Value) -> DashboardImport {
    run_plain(&dash(vec![p], vec![]))
}

fn options_of(p: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![p], vec![]))))["options"].clone()
}

/// The items of an import without the item of the differences of the data.
fn rest(r: &DashboardImport) -> Vec<&hune_grafana::ReportItem> {
    r.items.iter().filter(|i| !i.reason.starts_with(DIFFERENCES)).collect()
}

fn none_but_differences(r: &DashboardImport) {
    assert!(rest(r).is_empty(), "unexpected items: {:#?}", rest(r));
    assert_eq!(r.items.iter().filter(|i| i.reason.starts_with(DIFFERENCES)).count(), 1, "{:#?}", r.items);
}

/// The panel that Grafana 12.4.2 saves for a new treemap, with no change.
fn default_panel() -> Value {
    tree(
        json!({"tiling": "treemapSquarify"}),
        json!({"mappings": [], "thresholds": {"mode": "absolute", "steps": [{"color": "green", "value": 0}, {"color": "red", "value": 80}]}}),
    )
}

/// The panel of the plugin with each option changed, with synthetic names.
fn all_options_panel() -> Value {
    tree(
        json!({"colorByField": "val", "groupByField": "g", "labelFields": ["host", "val"], "sizeField": "size", "textField": "name", "tiling": "treemapBinary"}),
        json!({
            "color": {"mode": "continuous-GrYlRd"}, "custom": {"separator": "/"}, "decimals": 2,
            "links": [{"targetBlank": true, "title": "L1", "url": "https://example.org/${__data.fields.name}"}],
            "mappings": [{"options": {"12": {"text": "twelve"}}, "type": "value"}], "max": 100, "min": 0,
            "thresholds": {"mode": "percentage", "steps": [{"color": "blue", "value": 0}, {"color": "orange", "value": 40}]},
            "unit": "bytes"
        }),
    )
}

#[test]
fn a_new_panel_gets_the_defaults_and_the_type_treemap() {
    let r = one(default_panel());
    none_but_differences(&r);
    let d = doc(&run(&dash(vec![default_panel()], vec![])));
    let p = first_panel(&d);
    assert_eq!(p["type"], "treemap");
    assert_eq!(
        p["options"],
        json!({"tiling": "squarify", "label_field": null, "size_field": null, "color_field": null, "group_field": null, "label_fields": [], "path_separator": null})
    );
    assert_eq!(p["fields"]["defaults"].get("color"), None, "an absent colour keeps the default mode of the type");
    assert_eq!(p["data"]["query"]["format"], "table");
}

#[test]
fn a_panel_with_every_option_changed_maps_each_one() {
    let r = one(all_options_panel());
    none_but_differences(&r);
    let d = doc(&run(&dash(vec![all_options_panel()], vec![])));
    let p = first_panel(&d);
    assert_eq!(
        p["options"],
        json!({"tiling": "binary", "label_field": "name", "size_field": "size", "color_field": "val", "group_field": "g",
               "label_fields": ["host", "val"], "path_separator": "/"})
    );
    let f = &p["fields"]["defaults"];
    assert_eq!(
        (f["unit"].clone(), f["decimals"].clone(), f["min"].clone(), f["max"].clone()),
        (json!("bytes"), json!(2), json!(0), json!(100))
    );
    assert_eq!(f["color"]["mode"], "continuous_gr_yl_rd");
    assert_eq!(f["thresholds"]["mode"], "percentage");
    assert_eq!(f["links"][0]["title"], "L1");
    assert_eq!(f["mappings"][0]["kind"], "value");
}

#[test]
fn each_tiling_maps_and_another_value_is_unsupported() {
    for (from, to) in [
        ("treemapSquarify", "squarify"),
        ("treemapBinary", "binary"),
        ("treemapSlice", "slice"),
        ("treemapDice", "dice"),
        ("treemapSliceDice", "slice_dice"),
    ] {
        let p = tree(json!({"tiling": from}), json!({}));
        none_but_differences(&one(p.clone()));
        assert_eq!(options_of(p)["tiling"], to);
    }
    // An absent member gives `squarify`.
    let p = tree(json!({}), json!({}));
    none_but_differences(&one(p.clone()));
    assert_eq!(options_of(p)["tiling"], "squarify");
    for bad in [json!("squarify"), json!("treemapSquarified"), json!(3)] {
        let p = tree(json!({"tiling": bad.clone()}), json!({}));
        let r = one(p.clone());
        let item = one_item(&r, "options.tiling");
        assert_eq!(
            (item.class, item.fallback.as_ref().map(|f| f.text().to_owned())),
            (Class::Unsupported, Some("squarify".to_owned())),
            "{bad}"
        );
        assert_eq!(options_of(p)["tiling"], "squarify", "{bad}");
    }
}

#[test]
fn the_four_field_names_map_and_an_empty_or_absent_one_is_null() {
    for (member, key) in [
        ("textField", "label_field"),
        ("sizeField", "size_field"),
        ("colorByField", "color_field"),
        ("groupByField", "group_field"),
    ] {
        let p = tree(json!({member: "some name"}), json!({}));
        none_but_differences(&one(p.clone()));
        assert_eq!(options_of(p)[key], "some name", "{member}");
        for empty in [json!(""), json!(null)] {
            let p = tree(json!({member: empty}), json!({}));
            none_but_differences(&one(p.clone()));
            assert_eq!(options_of(p)[key], Value::Null, "{member}");
        }
        let longest = "a".repeat(1024);
        assert_eq!(options_of(tree(json!({member: longest.clone()}), json!({})))[key], json!(longest));
        for bad in [json!("a".repeat(1025)), json!(7)] {
            let p = tree(json!({member: bad.clone()}), json!({}));
            let r = one(p.clone());
            assert_eq!(one_item(&r, &format!("options.{member}")).class, Class::Unsupported, "{member}");
            assert_eq!(options_of(p)[key], Value::Null, "{member}");
        }
    }
}

#[test]
fn the_extra_labels_map_with_the_rules_of_the_row() {
    let names = |n: usize| Value::Array((0..n).map(|i| json!(format!("f{i}"))).collect());
    for (given, want) in [(json!(null), json!([])), (json!([]), json!([])), (json!(["a", "b"]), json!(["a", "b"]))] {
        let p = tree(json!({"labelFields": given.clone()}), json!({}));
        none_but_differences(&one(p.clone()));
        assert_eq!(options_of(p)["label_fields"], want, "{given}");
    }
    assert_eq!(options_of(tree(json!({}), json!({})))["label_fields"], json!([]));
    // 16 names map. The 17th is `unsupported`; its fallback is item removed.
    let p = tree(json!({"labelFields": names(16)}), json!({}));
    none_but_differences(&one(p.clone()));
    assert_eq!(options_of(p)["label_fields"].as_array().map(Vec::len), Some(16));
    let p = tree(json!({"labelFields": names(17)}), json!({}));
    let r = one(p.clone());
    let item = one_item(&r, "options.labelFields.16");
    assert_eq!(
        (item.class, item.fallback.as_ref().map(|f| f.text().to_owned())),
        (Class::Unsupported, Some("item removed".to_owned()))
    );
    assert_eq!(options_of(p)["label_fields"].as_array().map(Vec::len), Some(16));
    // Two equal names are `changed` to one.
    let p = tree(json!({"labelFields": ["a", "b", "a"]}), json!({}));
    let r = one(p.clone());
    assert_eq!(one_item(&r, "options.labelFields.2").class, Class::Changed);
    assert_eq!(options_of(p)["label_fields"], json!(["a", "b"]));
    // An item that is not a name is `unsupported` (item removed). A value that is not an array gives `[]`.
    let p = tree(json!({"labelFields": ["a", 5, "", "b"]}), json!({}));
    let r = one(p.clone());
    assert_eq!(rest(&r).iter().filter(|i| i.class == Class::Unsupported).count(), 2, "{:#?}", r.items);
    assert_eq!(options_of(p)["label_fields"], json!(["a", "b"]));
    let p = tree(json!({"labelFields": "a"}), json!({}));
    assert_eq!(one_item(&one(p.clone()), "options.labelFields").class, Class::Unsupported);
    assert_eq!(options_of(p)["label_fields"], json!([]));
}

#[test]
fn the_separator_maps_from_the_defaults_with_the_rules_of_the_row() {
    for (given, want) in [("/", json!("/")), ("::", json!("::")), (&"é".repeat(16), json!("é".repeat(16)))] {
        let p = tree(json!({}), json!({"custom": {"separator": given}}));
        none_but_differences(&one(p.clone()));
        assert_eq!(options_of(p)["path_separator"], want, "{given}");
    }
    assert_eq!(options_of(tree(json!({}), json!({})))["path_separator"], Value::Null);
    // The empty text is `changed` to null: the plugin splits a label into characters with it.
    let p = tree(json!({}), json!({"custom": {"separator": ""}}));
    let r = one(p.clone());
    assert_eq!(one_item(&r, "fieldConfig.defaults.custom.separator").class, Class::Changed);
    assert_eq!(options_of(p)["path_separator"], Value::Null);
    // A text of 17 characters, and a value that is not a text, are `unsupported`; the fallback is null.
    for bad in [json!("é".repeat(17)), json!(4)] {
        let p = tree(json!({}), json!({"custom": {"separator": bad.clone()}}));
        let r = one(p.clone());
        let item = one_item(&r, "fieldConfig.defaults.custom.separator");
        assert_eq!(
            (item.class, item.fallback.as_ref().map(|f| f.text().to_owned())),
            (Class::Unsupported, Some("null".to_owned())),
            "{bad}"
        );
        assert_eq!(options_of(p)["path_separator"], Value::Null);
    }
    // In an override the separator is `unsupported`: Hune has one separator for the panel.
    let mut p = tree(json!({}), json!({}));
    p["fieldConfig"]["overrides"] = json!([{"matcher": {"id": "byName", "options": "name"}, "properties": [{"id": "custom.separator", "value": "/"}]}]);
    let r = one(p.clone());
    let items: Vec<_> = rest(&r);
    assert_eq!(items.len(), 1, "{:#?}", r.items);
    assert_eq!(items[0].class, Class::Unsupported);
    assert_eq!(options_of(p)["path_separator"], Value::Null);
}

#[test]
fn another_member_is_an_item_of_the_report() {
    let p = tree(json!({"tiling": "treemapSquarify", "legend": {"show": true}}), json!({}));
    let r = one(p);
    assert_eq!(one_item(&r, "options.legend").class, Class::Unsupported);
    // A trivial value is metadata.
    let p = tree(
        json!({"showLabels": false}),
        json!({"custom": {"hideFrom": {"legend": false, "tooltip": false, "viz": false}}}),
    );
    none_but_differences(&one(p));
    // Another member of custom is not an option of the treemap.
    let p = tree(json!({}), json!({"custom": {"lineWidth": 3}}));
    assert_eq!(one_item(&one(p), "fieldConfig.defaults.custom.lineWidth").class, Class::Unsupported);
}

#[test]
fn the_colour_modes_map_as_in_the_rows_of_the_field_properties() {
    for (grafana, hune) in [
        ("thresholds", "thresholds"),
        ("palette-classic", "palette"),
        ("continuous-blues", "continuous_blues"),
        ("continuous-RdYlGr", "continuous_rd_yl_gr"),
    ] {
        let p = tree(json!({}), json!({"color": {"mode": grafana}}));
        let d = doc(&run(&dash(vec![p], vec![])));
        assert_eq!(first_panel(&d)["fields"]["defaults"]["color"]["mode"], hune, "{grafana}");
    }
    let p = tree(json!({}), json!({"color": {"mode": "fixed", "fixedColor": "purple"}}));
    let d = doc(&run(&dash(vec![p], vec![])));
    assert_eq!(first_panel(&d)["fields"]["defaults"]["color"], json!({"mode": "fixed", "fixed": "purple"}));
}

#[test]
fn a_second_query_is_unsupported_and_the_target_is_removed() {
    let mut p = default_panel();
    p["targets"] = json!([target("SELECT 1 AS a"), target("SELECT 2 AS a")]);
    p["targets"][1]["refId"] = json!("B");
    let r = one(p.clone());
    let second: Vec<_> = r.items.iter().filter(|i| i.class == Class::Unsupported).collect();
    assert_eq!(second.len(), 1, "{:#?}", r.items);
    assert!(second[0].pointer.contains("targets/1") || second[0].member.contains("targets.1"), "{:#?}", second[0]);
    let d = doc(&run(&dash(vec![p], vec![])));
    assert!(first_panel(&d)["data"].get("extra_queries").is_none(), "{}", first_panel(&d));
}

#[test]
fn a_query_of_the_format_time_series_becomes_a_table() {
    let mut p = default_panel();
    p["targets"][0]["format"] = json!(0);
    let r = run_plain(&dash(vec![p.clone()], vec![]));
    let it = rest(&r).into_iter().find(|i| i.class == Class::Changed).expect("the format item");
    assert!(it.reason.contains("format of the query becomes table"), "{}", it.reason);
    assert_eq!(first_panel(&doc(&run(&dash(vec![p], vec![]))))["data"]["query"]["format"], "table");
    // A query that has the format table gives no such item.
    let mut p = default_panel();
    p["targets"][0]["format"] = json!(1);
    assert!(rest(&run_plain(&dash(vec![p], vec![]))).is_empty());
}

#[test]
fn the_differences_of_the_data_show_once_for_a_dashboard() {
    let mut second = default_panel();
    second["id"] = json!(2);
    second["gridPos"]["y"] = json!(4);
    let r = run_plain(&dash(vec![default_panel(), second], vec![]));
    let item = r.items.iter().find(|i| i.reason.starts_with(DIFFERENCES)).expect("the item");
    assert_eq!(item.class, Class::Changed);
    assert_eq!(r.items.iter().filter(|i| i.reason.starts_with(DIFFERENCES)).count(), 1, "{:#?}", r.items);
    assert!(item.reason.contains("27 px") && item.reason.contains("4 px"), "{}", item.reason);
    assert!(
        item.reason.contains("matches the name of a field") && item.reason.contains("display name"),
        "{}",
        item.reason
    );
    // A dashboard with no treemap has no such item.
    let plain = run_plain(&dash(vec![panel(1, "stat", 0)], vec![]));
    assert!(plain.items.iter().all(|i| !i.reason.starts_with(DIFFERENCES)), "{:#?}", plain.items);
}

/// A v2 dashboard with one treemap.
fn v2_treemap(form: &str) -> Value {
    let beta = form == "beta1";
    let spec = json!({"rawSql": "SELECT name, size FROM t.sizes", "editorType": "sql", "format": 1});
    let query = if beta {
        json!({"kind": "DataQuery", "group": "grafana-clickhouse-datasource", "version": "v0", "datasource": {"name": "clickhouse"}, "spec": spec})
    } else {
        json!({"kind": "grafana-clickhouse-datasource", "spec": spec})
    };
    let mut panel_query = json!({"kind": "PanelQuery", "spec": {"query": query, "refId": "A", "hidden": false}});
    if !beta {
        panel_query["spec"]["datasource"] = ch();
    }
    let body = json!({"options": {"tiling": "treemapDice", "textField": "name", "labelFields": ["size"]},
        "fieldConfig": {"defaults": {"custom": {"separator": "."}}, "overrides": []}});
    let viz = if beta {
        json!({"kind": "VizConfig", "group": "marcusolsson-treemap-panel", "version": "2.1.1", "spec": body})
    } else {
        let mut b = body;
        b["pluginVersion"] = json!("2.1.1");
        json!({"kind": "marcusolsson-treemap-panel", "spec": b})
    };
    json!({
        "apiVersion": format!("dashboard.grafana.app/v2{form}"),
        "kind": "Dashboard",
        "metadata": {"name": "treev2", "namespace": "default", "resourceVersion": "1"},
        "spec": {"title": "V2 treemap", "description": "", "tags": [], "cursorSync": "Off",
            "timeSettings": {"from": "now-6h", "to": "now", "timezone": "utc", "autoRefresh": ""},
            "variables": [],
            "elements": {"panel-1": {"kind": "Panel", "spec": {"id": 1, "title": "Tree", "description": "", "links": [],
                "data": {"kind": "QueryGroup", "spec": {"queries": [panel_query], "transformations": [], "queryOptions": {}}},
                "vizConfig": viz}}},
            "layout": {"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {"x": 0, "y": 0,
                "width": 12, "height": 8, "element": {"kind": "ElementReference", "name": "panel-1"}}}]}}
        }
    })
}

#[test]
fn the_v2_forms_of_a_treemap() {
    for form in ["alpha1", "beta1"] {
        let d = v2_treemap(form);
        let first = import_dashboard(&d, &ImportOptions::with_source_map(&[("clickhouse", "prod")]));
        let mut o = ImportOptions::with_source_map(&[("clickhouse", "prod")]);
        let ids: Vec<String> = first.items.iter().map(|i| i.id.clone()).collect();
        o.accept = parse_acceptance_file(&ids.join("\n")).expect("acceptance");
        let r = import_dashboard(&d, &o);
        assert_eq!(r.result, DashboardResult::WouldWrite, "{form}: {:#?}", r.items);
        assert!(r.items.iter().all(|i| i.class != Class::Unsupported), "{form}: {:#?}", r.items);
        let p = first_panel(&doc(&r)).clone();
        assert_eq!(p["type"], "treemap", "{form}");
        assert_eq!(
            p["options"],
            json!({"tiling": "dice", "label_field": "name", "size_field": null, "color_field": null, "group_field": null,
                   "label_fields": ["size"], "path_separator": "."}),
            "{form}"
        );
        assert_eq!(p["data"]["query"]["format"], "table", "{form}");
    }
}

#[test]
fn a_control_character_in_a_name_or_the_separator_is_one_item_and_the_dashboard_imports() {
    // The four field names, an extra label and the separator share the rule of 4.33j: no control character.
    for bad in ["a\u{1}", "a\tb", "a\u{7f}", "\n"] {
        let p = tree(
            json!({"textField": bad, "sizeField": bad, "colorByField": bad, "groupByField": bad, "labelFields": ["ok", bad]}),
            json!({"custom": {"separator": bad}}),
        );
        let r = run_plain(&dash(vec![p.clone()], vec![]));
        for (member, fallback) in [
            ("options.textField", "null"),
            ("options.sizeField", "null"),
            ("options.colorByField", "null"),
            ("options.groupByField", "null"),
            ("options.labelFields.1", "item removed"),
            ("fieldConfig.defaults.custom.separator", "null"),
        ] {
            let item = one_item(&r, member);
            assert_eq!(
                (item.class, item.fallback.as_ref().map(|f| f.text().to_owned())),
                (Class::Unsupported, Some(fallback.to_owned())),
                "{member} {bad:?}"
            );
        }
        assert_eq!(rest(&r).len(), 6, "{:#?}", r.items);
        let got = options_of(p);
        assert_eq!(
            got,
            json!({"tiling": "squarify", "label_field": null, "size_field": null, "color_field": null, "group_field": null,
                   "label_fields": ["ok"], "path_separator": null}),
            "{bad:?}"
        );
    }
}

#[test]
fn a_huge_array_of_extra_labels_gives_few_items() {
    let p = tree(json!({"labelFields": (0..5000).collect::<Vec<i32>>()}), json!({}));
    let r = one(p.clone());
    assert!(r.items.len() <= 80, "{} items", r.items.len());
    assert_eq!(options_of(p)["label_fields"], json!([]));
    // Names after the 16th, up to the 64th item, keep one item each.
    let names: Vec<String> = (0..40).map(|i| format!("f{i}")).collect();
    let p = tree(json!({"labelFields": names}), json!({}));
    let r = one(p.clone());
    assert_eq!(items_with(&r, "options.labelFields").len(), 24, "{:#?}", r.items);
    assert_eq!(options_of(p)["label_fields"].as_array().unwrap().len(), 16);
}

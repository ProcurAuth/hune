// SPDX-License-Identifier: MIT OR Apache-2.0
//! Items I60: the importer maps the panel of the Vonage Status plugin to a `status` panel (15.6, 4.33h).
//! The numeric limits become threshold steps and `worse_when`, the members that the plugin ignores are never mapped,
//! and a handler that has no rank is `unsupported`. The forms v1, v2alpha1 and v2beta1.

mod common;

use common::*;
use hune_grafana::{Class, DashboardImport, Fallback};
use serde_json::{Value, json};

const TYPE: &str = "vonage-status-panel";

/// The options that the plugin 2.0.4 writes for a new panel.
fn plugin_options() -> Value {
    json!({
        "clusterName": "", "clusterTargetBlank": false, "clusterUrl": "", "colorMode": "Panel",
        "colors": {"crit": "#F2495C", "disable": "#808080", "ok": "#73BF69", "warn": "#FF9830"},
        "cornerRadius": "0rem", "flipCard": false, "flipTime": 5, "isAutoScrollOnOverflow": false, "isGrayOnNoData": false,
        "isHideAlertsOnDisable": false, "isIgnoreOKColors": false, "maxAlertNumber": -1
    })
}

/// The field configuration that the plugin 2.0.4 writes for a new panel.
fn plugin_defaults() -> Value {
    json!({
        "custom": {
            "aggregation": "last", "dateFormat": "YYYY-MM-DD HH:mm:ss", "displayAliasType": "Warning / Critical",
            "displayType": "Regular", "displayValueWithAlias": "When Alias Displayed", "fontFormat": "Regular",
            "thresholds": {"crit": 90, "valueHandler": "Number Threshold", "warn": 70}, "valueDisplayRegex": ""
        },
        "mappings": [],
        "thresholds": {"mode": "absolute", "steps": [{"color": "green", "value": 0}, {"color": "red", "value": 80}]}
    })
}

fn status(options: Value, defaults: Value, overrides: Vec<Value>) -> Value {
    let mut p = panel(1, TYPE, 0);
    p["options"] = options;
    p["fieldConfig"] = json!({"defaults": defaults, "overrides": overrides});
    p
}

fn one(p: Value) -> DashboardImport {
    run_plain(&dash(vec![p], vec![]))
}

fn with_custom(custom: Value) -> Value {
    let mut d = plugin_defaults();
    for (k, v) in custom.as_object().unwrap() {
        d["custom"][k] = v.clone();
    }
    d
}

fn over(refid: &str, props: Vec<(&str, Value)>) -> Value {
    json!({"matcher": {"id": "byFrameRefID", "options": refid},
        "properties": props.into_iter().map(|(id, value)| json!({"id": id, "value": value})).collect::<Vec<_>>()})
}

fn steps(values: &[(Option<f64>, &str)]) -> Value {
    let num = |v: &Option<f64>| match v {
        Some(x) if x.fract() == 0.0 => json!(*x as i64),
        Some(x) => json!(x),
        None => Value::Null,
    };
    json!({"mode": "absolute", "steps": values.iter().map(|(v, c)| json!({"value": num(v), "color": c})).collect::<Vec<_>>()})
}

const OK: &str = "#73BF69";
const WARN: &str = "#FF9830";
const CRIT: &str = "#F2495C";

#[test]
fn a_new_panel_of_the_plugin_imports_with_no_item() {
    let r = one(status(plugin_options(), plugin_defaults(), vec![]));
    no_items(&r);
    let p = first_panel(&doc(&r)).clone();
    assert_eq!(p["type"], json!("status"));
    assert_eq!(p["options"], json!({"reduce": {"calc": "last", "fields": null, "values": false}, "show": "problems"}));
    assert_eq!(
        p["fields"]["defaults"],
        json!({"thresholds": steps(&[(None, OK), (Some(70.0), WARN), (Some(90.0), CRIT)])})
    );
    assert_eq!(p["title"], json!("Panel 1"));
    assert_eq!(p["links"], json!([]));
    // A panel with no custom member gets the defaults of the plugin: warning 70, critical 90.
    let r = one(status(json!({}), json!({}), vec![]));
    let p = first_panel(&doc(&r)).clone();
    assert_eq!(p["fields"]["defaults"]["thresholds"], steps(&[(None, OK), (Some(70.0), WARN), (Some(90.0), CRIT)]));
}

#[test]
fn the_limits_give_the_steps_and_worse_when() {
    // High values are bad. A limit can be a text of a number: the editor of the plugin saves the text.
    for (warn, crit) in [(json!(50), json!(80)), (json!("50"), json!("80"))] {
        let r = one(status(
            plugin_options(),
            with_custom(json!({"thresholds": {"valueHandler": "Number Threshold", "warn": warn, "crit": crit}})),
            vec![],
        ));
        no_items(&r);
        let d = first_panel(&doc(&r))["fields"]["defaults"].clone();
        assert_eq!(d["thresholds"], steps(&[(None, OK), (Some(50.0), WARN), (Some(80.0), CRIT)]));
        assert!(d.get("worse_when").is_none());
    }
    // Low values are bad: the steps run from the bad colour, and the boundary values differ from the plugin.
    let p = status(
        plugin_options(),
        with_custom(json!({"thresholds": {"valueHandler": "Number Threshold", "warn": 30, "crit": 10}})),
        vec![],
    );
    let r = one(p.clone());
    let item = one_item(&r, "fieldConfig.defaults.custom.thresholds");
    assert_eq!(item.class, Class::Changed);
    let d = first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"]["defaults"].clone();
    assert_eq!(d["thresholds"], steps(&[(None, CRIT), (Some(10.0), WARN), (Some(30.0), OK)]));
    assert_eq!(d["worse_when"], json!("low"));
}

#[test]
fn limits_that_have_no_steps_are_unsupported() {
    for (warn, crit) in
        [(json!(50), json!(50)), (json!(""), json!(90)), (json!("high"), json!(90)), (json!(null), json!(true))]
    {
        let r = one(status(
            plugin_options(),
            with_custom(json!({"thresholds": {"valueHandler": "Number Threshold", "warn": warn, "crit": crit}})),
            vec![],
        ));
        let item = one_item(&r, "fieldConfig.defaults.custom.thresholds");
        assert_eq!(
            (item.class, item.fallback.clone()),
            (Class::Unsupported, Some(Fallback::PropertyRemoved)),
            "{warn} {crit}"
        );
    }
}

#[test]
fn the_handlers_without_a_rank_are_unsupported() {
    for handler in ["String Threshold", "Date Threshold", "Disable Criteria", "Text Only"] {
        let p = status(
            plugin_options(),
            plugin_defaults(),
            vec![over("B", vec![("custom.thresholds", json!({"valueHandler": handler, "warn": "a", "crit": "b"}))])],
        );
        let r = one(p.clone());
        let found = items_with(&r, "fieldConfig.overrides");
        assert_eq!(found.len(), 1, "{handler}: {found:#?}");
        assert_eq!((found[0].class, found[0].fallback.clone()), (Class::Unsupported, Some(Fallback::PropertyRemoved)));
        // The override has no other property, so the override leaves the document.
        let out = first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"]["overrides"].clone();
        assert_eq!(out, json!([]), "{handler}");
    }
}

#[test]
fn an_override_gives_a_matcher_query_and_always_has_worse_when() {
    let p = status(
        plugin_options(),
        with_custom(json!({"thresholds": {"valueHandler": "Number Threshold", "warn": 30, "crit": 10}})),
        vec![
            over(
                "A",
                vec![
                    ("custom.thresholds", json!({"valueHandler": "Number Threshold", "warn": 60, "crit": 95})),
                    ("displayName", json!("CPU")),
                    ("unit", json!("percent")),
                ],
            ),
            over("B", vec![("custom.thresholds", json!({"valueHandler": "Number Threshold", "warn": 5, "crit": 1}))]),
        ],
    );
    let out = first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"].clone();
    let a = &out["overrides"][0];
    assert_eq!(a["match"], json!({"by": "query", "value": "A"}));
    assert_eq!(a["set"]["thresholds"], steps(&[(None, OK), (Some(60.0), WARN), (Some(95.0), CRIT)]));
    // The defaults have `low`: the override of an ascending limit sets `high` against it.
    assert_eq!(a["set"]["worse_when"], json!("high"));
    assert_eq!((a["set"]["display_name"].clone(), a["set"]["unit"].clone()), (json!("CPU"), json!("percent")));
    assert_eq!(out["overrides"][1]["set"]["worse_when"], json!("low"));
    assert_eq!(out["defaults"]["worse_when"], json!("low"));
    // A limit that the override leaves out comes from the defaults.
    let p = status(
        plugin_options(),
        with_custom(json!({"thresholds": {"valueHandler": "Number Threshold", "warn": 20, "crit": 40}})),
        vec![over("A", vec![("custom.thresholds", json!({"valueHandler": "Number Threshold", "crit": 60}))])],
    );
    let out = first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"]["overrides"][0]["set"]["thresholds"].clone();
    assert_eq!(out, steps(&[(None, OK), (Some(20.0), WARN), (Some(60.0), CRIT)]));
}

#[test]
fn the_aggregation_and_the_alias_rule_map_to_options() {
    let cases = [
        ("last", "last"),
        ("first", "first"),
        ("max", "max"),
        ("min", "min"),
        ("sum", "total"),
        ("mean", "mean"),
        ("delta", "delta"),
    ];
    for (plugin, calc) in cases {
        let p =
            status(plugin_options(), with_custom(json!({"aggregation": plugin, "displayAliasType": "Always"})), vec![]);
        let r = one(p);
        no_items(&r);
        let o = first_panel(&doc(&r))["options"].clone();
        assert_eq!(o, json!({"reduce": {"calc": calc, "fields": null, "values": false}, "show": "all"}), "{plugin}");
    }
    let r = one(status(plugin_options(), with_custom(json!({"aggregation": "lastNotNull"})), vec![]));
    assert_eq!(one_item(&r, "fieldConfig.defaults.custom.aggregation").class, Class::Unsupported);
    // In an override the aggregation and the alias rule have one value for the panel: the same value is metadata.
    let p = status(
        plugin_options(),
        plugin_defaults(),
        vec![over(
            "A",
            vec![("custom.aggregation", json!("last")), ("custom.displayAliasType", json!("Warning / Critical"))],
        )],
    );
    no_items(&one(p));
    let p = status(
        plugin_options(),
        plugin_defaults(),
        vec![over("A", vec![("custom.aggregation", json!("max")), ("custom.displayAliasType", json!("Always"))])],
    );
    let r = one(p);
    assert_eq!(r.items.len(), 2, "{:#?}", r.items);
    assert!(r.items.iter().all(|i| i.class == Class::Unsupported && i.fallback == Some(Fallback::PropertyRemoved)));
}

#[test]
fn the_members_that_the_plugin_ignores_are_never_written() {
    let mut d = plugin_defaults();
    d["mappings"] = json!([{"type": "value", "options": {"95": {"text": "BAD"}}}]);
    d["thresholds"] =
        json!({"mode": "absolute", "steps": [{"color": "blue", "value": null}, {"color": "red", "value": 10}]});
    d["color"] = json!({"mode": "fixed", "fixedColor": "red"});
    d["min"] = json!(5);
    d["max"] = json!(100);
    d["noValue"] = json!("n/a");
    let p = status(plugin_options(), d, vec![]);
    let r = one(p.clone());
    for member in ["mappings", "thresholds", "color", "min", "max", "noValue"] {
        let item = one_item(&r, &format!("fieldConfig.defaults.{member}"));
        assert_eq!(item.class, Class::Dropped, "{member}");
        assert_eq!(item.reason, "ignored by the plugin", "{member}");
    }
    let out = first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"]["defaults"].clone();
    assert_eq!(out, json!({"thresholds": steps(&[(None, OK), (Some(70.0), WARN), (Some(90.0), CRIT)])}));
    // The default of Grafana is metadata, with a base step of 0 or null.
    for base in [json!(null), json!(0)] {
        let mut d = plugin_defaults();
        d["thresholds"]["steps"][0]["value"] = base;
        no_items(&one(status(plugin_options(), d, vec![])));
    }
}

#[test]
fn the_options_of_the_plugin_have_their_classes() {
    let mut o = plugin_options();
    o["maxAlertNumber"] = json!(3);
    o["flipCard"] = json!(true);
    o["flipTime"] = json!(9);
    o["isHideAlertsOnDisable"] = json!(true);
    o["isAutoScrollOnOverflow"] = json!(true);
    o["isGrayOnNoData"] = json!(true);
    o["isIgnoreOKColors"] = json!(true);
    o["cornerRadius"] = json!("8px");
    o["colorMode"] = json!("Metric");
    o["colors"] = json!({"crit": "#C4162A", "disable": "#464C54", "ok": "#37872D", "warn": "#E0B400"});
    let p = status(o, plugin_defaults(), vec![]);
    let r = one(p.clone());
    let class = |m: &str| one_item(&r, &format!("options.{m}")).class;
    assert_eq!(class("maxAlertNumber"), Class::Unsupported);
    assert_eq!(class("flipCard"), Class::Unsupported);
    assert_eq!(class("isHideAlertsOnDisable"), Class::Unsupported);
    assert_eq!(class("isAutoScrollOnOverflow"), Class::Dropped);
    assert_eq!(class("cornerRadius"), Class::Dropped);
    assert_eq!(class("isGrayOnNoData"), Class::Changed);
    assert_eq!(class("isIgnoreOKColors"), Class::Changed);
    assert_eq!(class("colorMode"), Class::Changed);
    assert_eq!(class("colors.disable"), Class::Dropped);
    assert!(items_with(&r, "options.flipTime").is_empty());
    let out = first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"]["defaults"].clone();
    // The colours of the options go to the steps, and the good step is transparent.
    assert_eq!(out["thresholds"], steps(&[(None, "transparent"), (Some(70.0), "#E0B400"), (Some(90.0), "#C4162A")]));
    // The colour mode `Disabled` writes the colour `transparent` for the whole panel.
    let mut o = plugin_options();
    o["colorMode"] = json!("Disabled");
    let out = first_panel(&doc(&run(&dash(vec![status(o, plugin_defaults(), vec![])], vec![]))))["fields"]["defaults"]
        .clone();
    assert_eq!(out["color"], json!({"mode": "fixed", "fixed": "transparent"}));
    // The Angular form has its options at the top level: the panel leaves the document.
    let mut angular = status(json!({}), json!({}), vec![]);
    angular["clusterName"] = json!("Old");
    let r = one(angular);
    let item = one_item(&r, "clusterName");
    assert_eq!((item.class, item.fallback.clone()), (Class::Unsupported, Some(Fallback::PanelRemoved)));
}

#[test]
fn the_cluster_name_is_the_title_and_the_url_is_a_panel_link() {
    let mut o = plugin_options();
    o["clusterName"] = json!("Edge $env");
    o["clusterUrl"] = json!("https://wiki.example.org/edge");
    o["clusterTargetBlank"] = json!(true);
    let mut p = status(o.clone(), plugin_defaults(), vec![]);
    p["title"] = json!("");
    let out = first_panel(&doc(&run(&dash(vec![p], vec![]))))["title"].clone();
    assert_eq!(out, json!("Edge $env"));
    let mut p = status(o, plugin_defaults(), vec![]);
    p["title"] = json!("Mine");
    let r = run(&dash(vec![p], vec![]));
    let panel = first_panel(&doc(&r)).clone();
    assert_eq!(panel["title"], json!("Mine"));
    assert_eq!(
        panel["links"],
        json!([{"title": "Edge $env", "url": "https://wiki.example.org/edge", "target_blank": true}])
    );
    assert_eq!(one_item(&r, "options.clusterName").class, Class::Dropped);
    // A URL that breaks the prefix rule of 4.23 is unsupported, and the link is removed.
    let mut o = plugin_options();
    o["clusterUrl"] = json!("javascript:alert(1)");
    let r = one(status(o, plugin_defaults(), vec![]));
    assert!(
        r.items.iter().any(|i| i.class == Class::Unsupported && i.fallback == Some(Fallback::LinkRemoved)),
        "{:#?}",
        r.items
    );
}

#[test]
fn a_status_panel_keeps_eight_queries() {
    let mut p = status(plugin_options(), plugin_defaults(), vec![]);
    p["targets"] = json!(
        (0..9)
            .map(|i| {
                let mut t = target(&format!("SELECT {i} AS v"));
                t["refId"] = json!(format!("R{i}"));
                t
            })
            .collect::<Vec<_>>()
    );
    let r = one(p.clone());
    assert!(r.items.iter().any(|i| i.class == Class::Unsupported), "{:#?}", r.items);
    let out = first_panel(&doc(&run(&dash(vec![p], vec![])))).clone();
    assert_eq!(out["type"], json!("status"));
    assert_eq!(out["data"]["extra_queries"].as_array().unwrap().len(), 7);
}

fn v2_query(form: &str) -> Value {
    let spec = json!({"rawSql": "SELECT 1 AS a", "format": 1, "editorType": "sql", "queryType": "table", "pluginVersion": "4.5.1"});
    if form == "alpha1" {
        json!({"kind": "PanelQuery", "spec": {"query": {"kind": "grafana-clickhouse-datasource", "spec": spec},
            "datasource": {"type": "grafana-clickhouse-datasource", "uid": "clickhouse"}, "refId": "A", "hidden": false}})
    } else {
        json!({"kind": "PanelQuery", "spec": {"query": {"kind": "DataQuery", "group": "grafana-clickhouse-datasource", "version": "v0",
            "datasource": {"name": "clickhouse"}, "spec": spec}, "refId": "A", "hidden": false}})
    }
}

#[test]
fn the_v2_forms_give_the_same_panel() {
    for form in ["alpha1", "beta1"] {
        let cfg = json!({"options": plugin_options(), "fieldConfig": {"defaults": with_custom(json!({"thresholds": {"valueHandler": "Number Threshold", "warn": 30, "crit": 10}})), "overrides": []}});
        let viz = if form == "alpha1" {
            json!({"kind": TYPE, "spec": {"pluginVersion": "2.0.4", "options": cfg["options"], "fieldConfig": cfg["fieldConfig"]}})
        } else {
            json!({"kind": "VizConfig", "group": TYPE, "version": "2.0.4", "spec": {"options": cfg["options"], "fieldConfig": cfg["fieldConfig"]}})
        };
        let element = json!({"kind": "Panel", "spec": {"id": 1, "title": "S", "description": "", "links": [],
            "data": {"kind": "QueryGroup", "spec": {"queries": [v2_query(form)], "transformations": [], "queryOptions": {}}}, "vizConfig": viz}});
        let layout = json!({"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {"x": 0, "y": 0, "width": 12, "height": 4,
            "element": {"kind": "ElementReference", "name": "panel-1"}}}]}});
        let d = json!({
            "apiVersion": format!("dashboard.grafana.app/v2{form}"), "kind": "Dashboard",
            "metadata": {"name": "t2", "namespace": "default", "resourceVersion": "1", "annotations": {"grafana.app/folder": "fe1"}},
            "spec": {"title": "V2 status", "description": "", "tags": [], "cursorSync": "Off",
                "timeSettings": {"from": "now-6h", "to": "now", "timezone": "utc", "autoRefresh": ""},
                "variables": [], "elements": {"panel-1": element}, "layout": layout}
        });
        let r = run(&d);
        let p = first_panel(&doc(&r)).clone();
        assert_eq!(p["type"], json!("status"), "{form}");
        assert_eq!(p["fields"]["defaults"]["worse_when"], json!("low"), "{form}");
        assert_eq!(
            p["fields"]["defaults"]["thresholds"],
            steps(&[(None, CRIT), (Some(10.0), WARN), (Some(30.0), OK)]),
            "{form}"
        );
        assert_eq!(r.items.iter().filter(|i| i.class == Class::Changed).count(), 1, "{form}: {:#?}", r.items);
    }
}

fn fixture(name: &str) -> Value {
    let f = read_json(&repo_root().join(format!("tests/fixtures/grafana/status/{name}.json")));
    let mut p = panel(1, TYPE, 0);
    p["options"] = f["options"].clone();
    p["fieldConfig"] = f["fieldConfig"].clone();
    p["pluginVersion"] = f["pluginVersion"].clone();
    p
}

#[test]
fn the_panels_of_the_probe_import() {
    // The panel that the plugin 2.0.4 saved in Grafana 12.4.2 for a new panel: no item.
    let r = one(fixture("default"));
    no_items(&r);
    // The panel with each option changed: each member has the class of 15.6, and the document is valid.
    let p = fixture("all-options");
    let r = one(p.clone());
    let by = |class: Class| r.items.iter().filter(|i| i.class == class).count();
    assert!(by(Class::Unsupported) >= 5 && by(Class::Changed) >= 4 && by(Class::Dropped) >= 4, "{:#?}", r.items);
    let out = first_panel(&doc(&run(&dash(vec![p], vec![])))).clone();
    assert_eq!(out["type"], json!("status"));
    assert_eq!(out["options"], json!({"reduce": {"calc": "max", "fields": null, "values": false}, "show": "all"}));
    let overrides = out["fields"]["overrides"].as_array().unwrap();
    // Number (inverted) for query A, and the `byName` override: the handlers String, Disable, Text Only and Date leave.
    assert_eq!(overrides.len(), 1, "{overrides:#?}");
    assert_eq!(overrides[0]["match"], json!({"by": "query", "value": "A"}));
    assert_eq!(overrides[0]["set"]["worse_when"], json!("low"));
    assert_eq!(out["fields"]["defaults"]["unit"], json!("percent"));
    assert!(out["fields"]["defaults"].get("mappings").is_none() && out["fields"]["defaults"].get("links").is_none());
}

#[test]
fn an_empty_cluster_name_is_metadata() {
    // 15.6: an empty text counts as one metadata member, as an absent member does not.
    let with = one(status(plugin_options(), plugin_defaults(), vec![]));
    let mut o = plugin_options();
    o.as_object_mut().unwrap().remove("clusterName");
    let without = one(status(o, plugin_defaults(), vec![]));
    no_items(&with);
    assert_eq!(with.metadata, without.metadata + 1);
}

#[test]
fn the_name_prefix_is_dropped_when_it_is_not_trivial() {
    // 15.6: no version of the plugin uses `namePrefix`.
    let mut o = plugin_options();
    o["namePrefix"] = json!("x");
    let r = one(status(o, plugin_defaults(), vec![]));
    assert_eq!(one_item(&r, "options.namePrefix").class, Class::Dropped);
    let mut o = plugin_options();
    o["namePrefix"] = json!("");
    no_items(&one(status(o, plugin_defaults(), vec![])));
}

#[test]
fn a_control_character_in_the_cluster_name_or_url_is_one_item_and_the_dashboard_imports() {
    for bad in ["a\u{1}", "a\tb", "a\u{7f}"] {
        // The cluster name gives the title when the title is empty: a control character is refused, never copied.
        let mut o = plugin_options();
        o["clusterName"] = json!(bad);
        let mut p = status(o, plugin_defaults(), vec![]);
        p["title"] = json!("");
        let r = run_plain(&dash(vec![p.clone()], vec![]));
        let item = one_item(&r, "options.clusterName");
        assert_eq!((item.class, item.fallback.clone()), (Class::Unsupported, Some(Fallback::MemberRemoved)), "{bad:?}");
        assert_eq!(first_panel(&doc(&run(&dash(vec![p], vec![]))))["title"], json!(""), "{bad:?}");
        // A title that is not empty gives the same single item.
        let mut o = plugin_options();
        o["clusterName"] = json!(bad);
        let r = one(status(o, plugin_defaults(), vec![]));
        assert_eq!(items_with(&r, "options.clusterName").len(), 1, "{:#?}", r.items);
        assert_eq!(one_item(&r, "options.clusterName").class, Class::Unsupported, "{bad:?}");
        // The cluster URL is a link of the panel: a control character removes the link.
        let mut o = plugin_options();
        o["clusterUrl"] = json!(format!("https://wiki.example.org/{bad}"));
        let p = status(o, plugin_defaults(), vec![]);
        let r = one(p.clone());
        assert!(
            r.items.iter().any(|i| i.class == Class::Unsupported && i.fallback == Some(Fallback::LinkRemoved)),
            "{bad:?} {:#?}",
            r.items
        );
        let d = doc(&run(&dash(vec![p], vec![])));
        assert!(first_panel(&d).get("links").is_none_or(|l| l == &json!([])), "{bad:?}");
        // The display name of the defaults is a text of 4.18: a control character is refused with its own item.
        let mut d = plugin_defaults();
        d["displayName"] = json!(bad);
        let r = one(status(plugin_options(), d, vec![]));
        let item = one_item(&r, "fieldConfig.defaults.displayName");
        assert_eq!(item.class, Class::Unsupported, "{bad:?}");
        assert!(item.reason.contains("control character"), "{}", item.reason);
    }
}

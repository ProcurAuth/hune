// SPDX-License-Identifier: MIT OR Apache-2.0
//! The importer of the plugin Novatec Service Dependency Graph (case I63 of 16.13; 15.6, 4.33k).
//!
//! The plugin reads rows that name a service and one origin, target or external system. Hune reads one edge list,
//! so the type row is `changed` and the outgoing columns of the plugin give the four names of the options. The
//! forms v1, v2alpha1 and v2beta1.

mod common;

use common::*;
use hune_grafana::{
    Class, DashboardImport, DashboardResult, Fallback, ImportOptions, import_dashboard, parse_acceptance_file,
};
use serde_json::{Value, json};

/// The options that Grafana 12.4.2 saves for a new panel of the plugin 4.2.0.
fn default_options() -> Value {
    json!({
        "dataMapping": {
            "aggregationType": "service", "baselineRtUpper": "threshold", "errorRateColumn": "error-rate",
            "errorRateOutgoingColumn": "error-rate-out", "extOrigin": "external_origin", "extTarget": "external_target",
            "namespaceColumn": "namespace", "namespaceDelimiter": ".", "requestRateColumn": "request-rate",
            "requestRateOutgoingColumn": "request-rate-out", "responseTimeColumn": "response-time",
            "responseTimeOutgoingColumn": "response-time-out", "showDummyData": false, "sourceColumn": "origin_service",
            "targetColumn": "target_service", "type": "type"
        },
        "drillDownLink": "",
        "externalIcons": [
            {"filename": "web", "pattern": "web"}, {"filename": "message", "pattern": "jms"},
            {"filename": "database", "pattern": "jdbc"}, {"filename": "http", "pattern": "http"}
        ],
        "filterEmptyConnections": true,
        "icons": [{"filename": "java", "pattern": "java"}, {"filename": "star_trek", "pattern": "spok|star trek"}],
        "showBaselines": false, "showConnectionStats": true, "showDebugInformation": false,
        "style": {"dangerColor": "rgb(196, 22, 42)", "healthyColor": "rgb(87, 148, 242)", "noDataColor": "rgb(123, 123, 138)"},
        "sumTimings": true, "timeFormat": "m"
    })
}

/// The options with every member changed.
fn changed_options() -> Value {
    json!({
        "dataMapping": {
            "aggregationType": "svc", "baselineRtUpper": "rt_limit", "errorRateColumn": "er_in",
            "errorRateOutgoingColumn": "er_out", "extOrigin": "ext_from", "extTarget": "ext_to",
            "namespaceColumn": "ns", "namespaceDelimiter": "/", "requestRateColumn": "rr_in",
            "requestRateOutgoingColumn": "rr_out", "responseTimeColumn": "rt_in",
            "responseTimeOutgoingColumn": "rt_out", "showDummyData": true, "sourceColumn": "from_svc",
            "targetColumn": "to_svc", "type": "kind"
        },
        "drillDownLink": "https://tracing.example.test/service/{}",
        "externalIcons": [{"filename": "ldap", "pattern": "ldap"}, {"filename": "smtp", "pattern": "smtp"}],
        "filterEmptyConnections": false,
        "icons": [{"filename": "database", "pattern": "^db-"}, {"filename": "balancer", "pattern": "edge"}],
        "showBaselines": true, "showConnectionStats": false, "showDebugInformation": true,
        "style": {"dangerColor": "rgb(255, 0, 0)", "healthyColor": "rgb(0, 200, 0)", "noDataColor": "rgb(10, 10, 10)"},
        "sumTimings": false, "timeFormat": "s"
    })
}

/// A panel of the plugin with the options `options` and one ClickHouse query.
fn graph(options: Value) -> Value {
    let mut p = panel(1, "novatec-sdg-panel", 0);
    p["options"] = options;
    p["pluginVersion"] = json!("4.2.0");
    p
}

fn one(options: Value) -> DashboardImport {
    run_plain(&dash(vec![graph(options)], vec![]))
}

/// The pairs (member, class) of the items, sorted.
fn classes(r: &DashboardImport) -> Vec<(String, Class)> {
    let mut v: Vec<(String, Class)> = r.items.iter().map(|i| (i.member.clone(), i.class)).collect();
    v.sort();
    v
}

fn pair(member: &str, class: Class) -> (String, Class) {
    (member.to_owned(), class)
}

fn options_of(p: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![p], vec![]))))["options"].clone()
}

fn fields_of(p: Value) -> Value {
    first_panel(&doc(&run(&dash(vec![p], vec![]))))["fields"].clone()
}

#[test]
fn a_panel_with_the_default_options_gives_the_four_names_and_five_items() {
    let r = one(default_options());
    assert_eq!(
        classes(&r),
        vec![
            pair("options.dataMapping.errorRateOutgoingColumn", Class::Changed),
            pair("options.filterEmptyConnections", Class::Changed),
            pair("options.showConnectionStats", Class::Changed),
            pair("options.sumTimings", Class::Unsupported),
            pair("type", Class::Changed),
        ],
        "{:#?}",
        r.items
    );
    let d = doc(&run(&dash(vec![graph(default_options())], vec![])));
    let p = first_panel(&d);
    assert_eq!(p["type"], "service_graph");
    assert_eq!(
        p["options"],
        json!({"source_field": "service", "target_field": "target_service", "color_field": "error-rate-out", "label_field": "request-rate-out"})
    );
    assert_eq!(
        p["fields"]["defaults"]["thresholds"],
        json!({"mode": "absolute", "steps": [{"value": null, "color": "rgb(87, 148, 242)"}, {"value": 1, "color": "rgb(196, 22, 42)"}]})
    );
    assert!(p["fields"]["defaults"].get("links").is_none());
    assert_eq!(p["data"]["query"]["format"], "table");
}

#[test]
fn a_panel_with_every_option_changed_gives_the_classes_of_the_rows() {
    let r = one(changed_options());
    let want = vec![
        pair("options.dataMapping.baselineRtUpper", Class::Unsupported),
        pair("options.dataMapping.errorRateColumn", Class::Dropped),
        pair("options.dataMapping.errorRateOutgoingColumn", Class::Changed),
        pair("options.dataMapping.extOrigin", Class::Unsupported),
        pair("options.dataMapping.extTarget", Class::Unsupported),
        pair("options.dataMapping.namespaceColumn", Class::Unsupported),
        pair("options.dataMapping.namespaceDelimiter", Class::Unsupported),
        pair("options.dataMapping.requestRateColumn", Class::Dropped),
        pair("options.dataMapping.requestRateOutgoingColumn", Class::Dropped),
        pair("options.dataMapping.responseTimeColumn", Class::Dropped),
        pair("options.dataMapping.responseTimeOutgoingColumn", Class::Dropped),
        pair("options.dataMapping.showDummyData", Class::Unsupported),
        pair("options.dataMapping.sourceColumn", Class::Unsupported),
        pair("options.dataMapping.type", Class::Unsupported),
        pair("options.drillDownLink", Class::Changed),
        pair("options.externalIcons", Class::Unsupported),
        pair("options.icons", Class::Unsupported),
        pair("options.showBaselines", Class::Unsupported),
        pair("options.showDebugInformation", Class::Unsupported),
        pair("options.style.noDataColor", Class::Dropped),
        pair("options.timeFormat", Class::Changed),
        pair("type", Class::Changed),
    ];
    assert_eq!(classes(&r), want, "{:#?}", r.items);
    for i in r.items.iter().filter(|i| i.class == Class::Unsupported) {
        assert_eq!(i.fallback, Some(Fallback::MemberRemoved), "{}", i.member);
    }
    // Each member that the plugin shows in the text of a node, and that Hune shows in the card, is listed.
    assert!(one_item(&r, "options.dataMapping.errorRateColumn").reason.contains("card"));
    let d = doc(&run(&dash(vec![graph(changed_options())], vec![])));
    let p = first_panel(&d);
    // `showConnectionStats` is false: no label. The two names of the edge and the colour field map.
    assert_eq!(
        p["options"],
        json!({"source_field": "svc", "target_field": "to_svc", "color_field": "er_out", "label_field": null})
    );
    assert_eq!(
        p["fields"]["defaults"]["thresholds"]["steps"],
        json!([{"value": null, "color": "rgb(0, 200, 0)"}, {"value": 1, "color": "rgb(255, 0, 0)"}])
    );
    assert_eq!(
        p["fields"]["defaults"]["links"],
        json!([{"title": "Open", "url": "https://tracing.example.test/service/${__value.text}", "target_blank": true}])
    );
}

#[test]
fn the_drill_down_link_becomes_one_data_link_of_the_source_field() {
    let mut o = default_options();
    o["drillDownLink"] = json!("http://{}/my/awesome/path?n={}");
    let f = fields_of(graph(o));
    assert_eq!(
        f["defaults"]["links"],
        json!([{"title": "Open", "url": "http://${__value.text}/my/awesome/path?n={}", "target_blank": true}])
    );
    // A link that breaks the prefix rule of 4.23 is unsupported, and the link leaves.
    let mut o = default_options();
    o["drillDownLink"] = json!("javascript:alert({})");
    let r = one(o.clone());
    let it = one_item(&r, "options.drillDownLink");
    assert_eq!((it.class, it.fallback.clone()), (Class::Unsupported, Some(Fallback::LinkRemoved)));
    assert!(fields_of(graph(o))["defaults"].get("links").is_none());
    // An empty text is metadata.
    let r = one(default_options());
    assert!(items_with(&r, "options.drillDownLink").is_empty());
    // A link with a variable keeps it (9.18).
    let mut o = default_options();
    o["drillDownLink"] = json!("/d/trace?var-svc={}&$env");
    assert_eq!(fields_of(graph(o))["defaults"]["links"][0]["url"], "/d/trace?var-svc=${__value.text}&$env");
}

#[test]
fn the_health_colours_need_a_colour_field() {
    // An empty outgoing error column gives no colour field: no thresholds, and a colour that is not the default is listed.
    let mut o = default_options();
    o["dataMapping"]["errorRateOutgoingColumn"] = json!("");
    o["style"]["healthyColor"] = json!("rgb(1, 2, 3)");
    let r = one(o.clone());
    assert_eq!(one_item(&r, "options.style.healthyColor").class, Class::Dropped);
    assert!(items_with(&r, "options.style.dangerColor").is_empty());
    assert!(items_with(&r, "options.dataMapping.errorRateOutgoingColumn").is_empty());
    let p = graph(o);
    assert_eq!(options_of(p.clone())["color_field"], Value::Null);
    assert!(fields_of(p)["defaults"].get("thresholds").is_none());
    // A colour text that breaks 4.19 is unsupported, and the thresholds leave.
    let mut o = default_options();
    o["style"]["dangerColor"] = json!("not a colour at all");
    let r = one(o.clone());
    let it = one_item(&r, "options.style.dangerColor");
    assert_eq!(it.class, Class::Unsupported);
    assert!(fields_of(graph(o))["defaults"].get("thresholds").is_none());
}

#[test]
fn the_label_follows_the_statistics_of_the_connections() {
    let mut o = default_options();
    o["dataMapping"]["requestRateOutgoingColumn"] = json!("calls");
    assert_eq!(options_of(graph(o))["label_field"], "calls");
    let mut o = default_options();
    o["showConnectionStats"] = json!(false);
    let r = one(o.clone());
    assert!(items_with(&r, "options.showConnectionStats").is_empty());
    assert_eq!(options_of(graph(o))["label_field"], Value::Null);
    let mut o = default_options();
    o["dataMapping"]["requestRateOutgoingColumn"] = json!("");
    assert_eq!(options_of(graph(o))["label_field"], Value::Null);
    // Two equal names for the source and the target: Hune refuses them (4.33k, rule 2), so the target leaves.
    let mut o = default_options();
    o["dataMapping"]["targetColumn"] = json!("service");
    let r = one(o.clone());
    assert_eq!(one_item(&r, "options.dataMapping.targetColumn").class, Class::Unsupported);
    assert_eq!(options_of(graph(o))["target_field"], Value::Null);
}

#[test]
fn a_query_of_the_format_time_series_becomes_a_table_and_a_second_target_leaves() {
    let mut p = graph(default_options());
    p["targets"][0]["format"] = json!(0);
    let r = run_plain(&dash(vec![p.clone()], vec![]));
    let it = items_with(&r, "targets").into_iter().find(|i| i.class == Class::Changed).expect("the format item");
    assert!(it.reason.contains("format of the query becomes table"), "{}", it.reason);
    assert_eq!(first_panel(&doc(&run(&dash(vec![p.clone()], vec![]))))["data"]["query"]["format"], "table");
    let mut second = target("SELECT 2 AS a");
    second["refId"] = json!("B");
    p["targets"].as_array_mut().unwrap().push(second);
    let r = run(&dash(vec![p], vec![]));
    let it = one_item(&r, "targets.1");
    assert_eq!(it.class, Class::Unsupported);
    assert!(first_panel(&doc(&r))["data"].get("extra_queries").is_none());
}

#[test]
fn the_field_config_and_the_unknown_members_follow_the_default_rules() {
    // The plugin ignores `fieldConfig`: an empty one is metadata, another one is listed.
    let r = one(default_options());
    assert!(items_with(&r, "fieldConfig").is_empty());
    let mut p = graph(default_options());
    p["fieldConfig"] = json!({"defaults": {"unit": "ms", "decimals": 2}, "overrides": []});
    let r = run_plain(&dash(vec![p.clone()], vec![]));
    let it = one_item(&r, "fieldConfig");
    assert_eq!(it.class, Class::Dropped);
    assert_eq!(it.reason, "ignored by the plugin");
    let f = fields_of(p);
    assert!(f["defaults"].get("unit").is_none() && f["defaults"].get("decimals").is_none());
    // The member `settings` of a panel before 4.0.0, and a member that no row names.
    let mut p = graph(default_options());
    p["settings"] = json!({"animate": true});
    let r = run_plain(&dash(vec![p], vec![]));
    let it = one_item(&r, "settings");
    assert_eq!((it.class, it.reason.as_str()), (Class::Unsupported, "unknown member"));
    let mut o = default_options();
    o["zzz"] = json!(1);
    o["zzz0"] = json!(false);
    let r = one(o);
    assert_eq!(one_item(&r, "options.zzz").class, Class::Unsupported);
    assert!(items_with(&r, "options.zzz0").is_empty());
    // A list of icons that is not the default is unsupported, and the default list is metadata.
    let mut o = default_options();
    o["icons"] = json!([{"pattern": "x", "filename": "java"}]);
    assert_eq!(one_item(&one(o), "options.icons").class, Class::Unsupported);
}

#[test]
fn a_service_graph_cannot_reuse_a_panel_with_several_queries() {
    let mut source = panel(1, "table", 0);
    let mut second = target("SELECT 2 AS a");
    second["refId"] = json!("B");
    source["targets"].as_array_mut().unwrap().push(second);
    let mut reuse = graph(default_options());
    reuse["id"] = json!(2);
    reuse["gridPos"] = json!({"h": 4, "w": 12, "x": 12, "y": 0});
    reuse["datasource"] = json!({"type": "datasource", "uid": "-- Dashboard --"});
    reuse["targets"] =
        json!([{"datasource": {"type": "datasource", "uid": "-- Dashboard --"}, "panelId": 1, "refId": "A"}]);
    let r = run_plain(&dash(vec![source, reuse], vec![]));
    let it = r.items.iter().find(|i| i.reason.contains("draw one frame")).unwrap_or_else(|| panic!("{:#?}", r.items));
    assert_eq!((it.class, it.fallback.clone()), (Class::Unsupported, Some(Fallback::PanelRemoved)));
}

/// A v2 dashboard with one panel of the plugin.
fn v2_graph(form: &str) -> Value {
    let beta = form == "beta1";
    let spec =
        json!({"rawSql": "SELECT a AS service, b AS target_service FROM calls", "editorType": "sql", "format": 1});
    let query = if beta {
        json!({"kind": "DataQuery", "group": "grafana-clickhouse-datasource", "version": "v0", "datasource": {"name": "clickhouse"}, "spec": spec})
    } else {
        json!({"kind": "grafana-clickhouse-datasource", "spec": spec})
    };
    let mut panel_query = json!({"kind": "PanelQuery", "spec": {"query": query, "refId": "A", "hidden": false}});
    if !beta {
        panel_query["spec"]["datasource"] = ch();
    }
    let viz = if beta {
        json!({"kind": "VizConfig", "group": "novatec-sdg-panel", "version": "4.2.0", "spec": {"options": default_options(), "fieldConfig": {"defaults": {}, "overrides": []}}})
    } else {
        json!({"kind": "novatec-sdg-panel", "spec": {"pluginVersion": "4.2.0", "options": default_options(), "fieldConfig": {"defaults": {}, "overrides": []}}})
    };
    json!({
        "apiVersion": format!("dashboard.grafana.app/v2{form}"),
        "kind": "Dashboard",
        "metadata": {"name": "graphv2", "namespace": "default", "resourceVersion": "1"},
        "spec": {"title": "V2 graph", "description": "", "tags": [], "cursorSync": "Off",
            "timeSettings": {"from": "now-6h", "to": "now", "timezone": "utc", "autoRefresh": ""},
            "variables": [],
            "elements": {"panel-1": {"kind": "Panel", "spec": {"id": 1, "title": "Graph", "description": "", "links": [],
                "data": {"kind": "QueryGroup", "spec": {"queries": [panel_query], "transformations": [], "queryOptions": {}}},
                "vizConfig": viz}}},
            "layout": {"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {"x": 0, "y": 0,
                "width": 24, "height": 8, "element": {"kind": "ElementReference", "name": "panel-1"}}}]}}
        }
    })
}

#[test]
fn the_v2_forms_of_a_panel_of_the_plugin() {
    for form in ["alpha1", "beta1"] {
        let d = v2_graph(form);
        let first = import_dashboard(&d, &ImportOptions::with_source_map(&[("clickhouse", "prod")]));
        let mut want: Vec<String> = first.items.iter().map(|i| i.member.clone()).collect();
        want.sort();
        assert!(want.iter().any(|m| m.ends_with("sumTimings")), "{form}: {want:?}");
        assert!(first.items.iter().any(|i| i.class == Class::Changed && i.reason.contains("one edge list")), "{form}");
        let mut o = ImportOptions::with_source_map(&[("clickhouse", "prod")]);
        let ids: Vec<String> = first.items.iter().map(|i| i.id.clone()).collect();
        o.accept = parse_acceptance_file(&ids.join("\n")).expect("acceptance");
        let r = import_dashboard(&d, &o);
        assert_eq!(r.result, DashboardResult::WouldWrite, "{form}: {:#?}", r.items);
        let p = first_panel(&doc(&r)).clone();
        assert_eq!(p["type"], "service_graph", "{form}");
        assert_eq!(
            p["options"],
            json!({"source_field": "service", "target_field": "target_service", "color_field": "error-rate-out", "label_field": "request-rate-out"}),
            "{form}"
        );
        assert_eq!(p["data"]["query"]["format"], "table", "{form}");
    }
}

#[test]
fn a_control_character_in_a_column_name_or_the_link_is_one_item_and_the_dashboard_imports() {
    for bad in ["a\u{1}", "a\tb", "a\u{7f}"] {
        let mut o = default_options();
        o["dataMapping"]["aggregationType"] = json!(bad);
        o["dataMapping"]["targetColumn"] = json!(bad);
        o["dataMapping"]["errorRateOutgoingColumn"] = json!(bad);
        o["dataMapping"]["requestRateOutgoingColumn"] = json!(bad);
        o["drillDownLink"] = json!(format!("https://example.test/{bad}/{{}}"));
        let r = one(o.clone());
        for member in [
            "options.dataMapping.aggregationType",
            "options.dataMapping.targetColumn",
            "options.dataMapping.errorRateOutgoingColumn",
            "options.dataMapping.requestRateOutgoingColumn",
        ] {
            let item = one_item(&r, member);
            assert_eq!(
                (item.class, item.fallback.clone()),
                (Class::Unsupported, Some(Fallback::other("no field name (null)"))),
                "{member} {bad:?}"
            );
        }
        let item = one_item(&r, "options.drillDownLink");
        assert_eq!((item.class, item.fallback.clone()), (Class::Unsupported, Some(Fallback::LinkRemoved)), "{bad:?}");
        let d = doc(&run(&dash(vec![graph(o)], vec![])));
        let p = first_panel(&d);
        assert_eq!(
            p["options"],
            json!({"source_field": null, "target_field": null, "color_field": null, "label_field": null}),
            "{bad:?}"
        );
        assert!(p["fields"]["defaults"].get("links").is_none(), "{bad:?}");
    }
}

#[test]
fn an_absent_option_takes_the_plugin_default_and_gives_the_item_of_that_default() {
    let want = classes(&one(default_options()));
    assert!(want.contains(&pair("options.sumTimings", Class::Unsupported)), "{want:?}");
    // No member, an empty object, and a `dataMapping` and a `style` with one member each.
    let mut none = graph(json!({}));
    none.as_object_mut().unwrap().remove("options");
    let mut partial = default_options();
    partial["dataMapping"] = json!({"aggregationType": "service"});
    partial["style"] = json!({"healthyColor": "rgb(87, 148, 242)"});
    for p in [none, graph(json!({})), graph(partial)] {
        let r = run_plain(&dash(vec![p.clone()], vec![]));
        assert_eq!(classes(&r), want, "{:#?}", r.items);
        assert_eq!(doc(&run(&dash(vec![p], vec![]))), doc(&run(&dash(vec![graph(default_options())], vec![]))));
    }
}

/// Imports a dashboard with the link prefix `/grafana/` to `/dashboards/` and the dashboard `abc` as `hune-abc`.
fn run_with_prefix(d: &Value) -> DashboardImport {
    let mut o = base_options();
    o.uid_map.insert("abc".to_owned(), "hune-abc".to_owned());
    o.link_prefix = Some(hune_grafana::LinkPrefix::new("/grafana/", "/dashboards/").expect("prefix"));
    let first = import_dashboard(d, &o);
    let ids: Vec<String> = first.items.iter().map(|i| i.id.clone()).collect();
    o.accept = parse_acceptance_file(&ids.join("\n")).expect("acceptance");
    import_dashboard(d, &o)
}

#[test]
fn the_drill_down_link_follows_the_token_rule_and_the_link_prefix_of_the_other_links() {
    // A token outside 9.18 is unsupported, and the link leaves.
    let mut o = default_options();
    o["drillDownLink"] = json!("/x/{}?a=${__foo}");
    let r = one(o.clone());
    let it = one_item(&r, "options.drillDownLink");
    assert_eq!((it.class, it.fallback.clone()), (Class::Unsupported, Some(Fallback::LinkRemoved)));
    assert!(fields_of(graph(o))["defaults"].get("links").is_none());
    // A link to a Grafana dashboard takes the Hune uid with the prefix.
    let mut o = default_options();
    o["drillDownLink"] = json!("/grafana/d/abc/trace?svc={}");
    let d = doc(&run_with_prefix(&dash(vec![graph(o)], vec![])));
    assert_eq!(
        first_panel(&d)["fields"]["defaults"]["links"][0]["url"],
        json!("/dashboards/d/hune-abc/trace?svc=${__value.text}")
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The profile "alert" of the query checks (23.3, 23.4): one validator and one query format for a panel and an alert.
//! Each kind of source refuses the placeholder of warning 1 (A2), keeps its other warnings (A3), and the panel keeps
//! its rules: the whole suite of `hune-core` checks the panel.

use hune_core::alert::message::ChannelType;
use hune_core::alert::{AlertConfig, ChannelFacts, ChannelRole, SourceChecks, validate_alert};
use hune_core::error::ErrorCode;
use hune_core::redis::KeyLists;
use hune_core::redis::pattern::{KeyPattern, PatternUse};
use hune_core::sql::{AdhocSave, Dialect, SqlUse, save_checks_adhoc};
use serde_json::{Value, json};

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/alerts/api-errors.alert.json");

const MONGO: &str = r#"{"collection":"hosts","aggregate":[{"$match":{"a":"${cpu}"}}]}"#;
const KAFKA: &str = r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text","filter":{"key":{"eq":"${cpu}"}}}}"#;
const REDIS: &str = r#"{"get":{"keys":["hb:${cpu}"],"columns":["key"]}}"#;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn redis_lists() -> KeyLists {
    KeyLists::new(vec![KeyPattern::parse("hb:*", PatternUse::Keys).unwrap()], Vec::new())
}

/// A configuration with one source of each kind of section 8, with the id of its kind.
struct AllKinds {
    collections: Vec<String>,
    databases: Vec<String>,
    topics: Vec<String>,
    redis: KeyLists,
}

impl AllKinds {
    fn new() -> AllKinds {
        AllKinds {
            collections: strings(&["hosts"]),
            databases: strings(&["metrics"]),
            topics: strings(&["orders"]),
            redis: redis_lists(),
        }
    }
}

impl AlertConfig for AllKinds {
    fn source(&self, id: &str) -> Option<SourceChecks<'_>> {
        match id {
            "clickhouse" => Some(SourceChecks::Sql(Dialect::ClickHouse)),
            "postgres" => Some(SourceChecks::Sql(Dialect::Postgres)),
            "mysql" => Some(SourceChecks::Sql(Dialect::MySql)),
            "prometheus" => Some(SourceChecks::Prometheus),
            "mongodb" => Some(SourceChecks::MongoDb { collections: &self.collections, databases: &self.databases }),
            "kafka" => Some(SourceChecks::Kafka { topics: &self.topics, groups: None }),
            "redis" => Some(SourceChecks::Redis { lists: &self.redis }),
            _ => None,
        }
    }

    fn channel(&self, _: &str) -> Option<ChannelFacts> {
        Some(ChannelFacts { kind: ChannelType::Webhook, role: ChannelRole::Fixed })
    }

    fn min_interval_ms(&self) -> u64 {
        1_000
    }
}

/// The worked example with the query A on the source `source` and the text `sql`. The query B reads the source
/// `prometheus`.
fn alert_with(source: &str, sql: &str) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(FIXTURE).unwrap();
    v["queries"][1]["source"] = json!("prometheus");
    v["queries"][0]["source"] = json!(source);
    v["queries"][0]["sql"] = json!([sql]);
    serde_json::to_vec(&v).unwrap()
}

fn alert_errors(source: &str, sql: &str) -> Vec<(ErrorCode, String)> {
    match validate_alert(&alert_with(source, sql), None, &AllKinds::new()) {
        Ok(_) => Vec::new(),
        Err(e) => e.into_iter().map(|e| (e.code, e.pointer)).collect(),
    }
}

#[test]
fn a2_each_kind_refuses_the_placeholder_of_warning_1() {
    let at = |p: &str| vec![(ErrorCode::NotPermitted, p.to_owned())];
    let cases = [
        ("clickhouse", "SELECT now() AS t, 1 AS v WHERE x = '$cpu'"),
        ("clickhouse", "SELECT now() AS t, ${cpu} AS v"),
        ("postgres", "SELECT now() AS t, 1 AS v WHERE x = '${cpu}'"),
        ("mysql", "SELECT now() AS t, 1 AS v WHERE x = '$cpu'"),
        ("prometheus", "up{job=\"$cpu\"}"),
        ("mongodb", MONGO),
        ("kafka", KAFKA),
        ("redis", REDIS),
    ];
    for (source, sql) in cases {
        assert_eq!(alert_errors(source, sql), at("/queries/0/sql/0"), "{source}: {sql}");
    }
}

#[test]
fn a2_the_forms_that_stay_text() {
    // A placeholder in a comment, a `$name` field path of MongoDB, a `$name` in a Kafka or Redis string, and a `$1` of
    // PromQL stay text (the table of 23.4).
    let cases = [
        ("clickhouse", "SELECT now() AS t, 1 AS v -- $cpu"),
        ("mongodb", r#"{"collection":"hosts","aggregate":[{"$match":{"a":"$cpu"}}]}"#),
        (
            "kafka",
            r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text","filter":{"key":{"eq":"$cpu"}}}}"#,
        ),
        ("redis", r#"{"get":{"keys":["hb:$cpu"],"columns":["key"]}}"#),
        ("prometheus", "label_replace(up, \"d\", \"$1\", \"s\", \"(.*)\")"),
    ];
    for (source, sql) in cases {
        assert_eq!(alert_errors(source, sql), [], "{source}: {sql}");
    }
}

#[test]
fn a1_the_rules_of_a_variable_give_their_fault() {
    // A query parameter names no variable (item 12 of 7.18), `$__conditionalAll` has no variable (item 4), and
    // `$__adhocFilters` has no adhoc variable (item 19).
    let cases = [
        ("SELECT now() AS t, 1 AS v WHERE x = {cpu:String}", ErrorCode::BadReference),
        ("SELECT now() AS t, 1 AS v WHERE $__conditionalAll(x = 1, $cpu)", ErrorCode::BadFormat),
        ("SELECT now() AS t, 1 AS v WHERE $__adhocFilters", ErrorCode::NotPermitted),
        ("SELECT now() AS t, 1 AS v WHERE x IN ($__keys)", ErrorCode::NotPermitted),
    ];
    for (sql, code) in cases {
        let got = alert_errors("clickhouse", sql);
        assert!(got.contains(&(code, "/queries/0/sql/0".to_owned())), "{sql}: {got:?}");
    }
}

#[test]
fn a4_the_macros_of_the_interval_stay() {
    // An alert query has the interval of a panel: the macros of 7.10 are valid.
    let sql = "SELECT $__timeInterval(ts) AS t, count() AS v FROM x WHERE $__timeFilter(ts) GROUP BY t";
    assert_eq!(alert_errors("clickhouse", sql), []);
}

#[test]
fn the_profile_alert_changes_warning_1_only() {
    // The same text and no variable: the panel gets a warning, the alert a fault at the same place.
    let text = "SELECT 1 FROM t WHERE a = '$cpu' FINAL";
    let panel = save_checks_adhoc(Dialect::ClickHouse, text, SqlUse::Panel, &[], AdhocSave::default());
    let alert = save_checks_adhoc(Dialect::ClickHouse, text, SqlUse::Alert, &[], AdhocSave::default());
    assert!(panel.faults.is_empty());
    assert_eq!(panel.warnings.len(), 2);
    assert_eq!(alert.faults.len(), 1);
    assert_eq!(alert.faults[0].code, ErrorCode::NotPermitted);
    assert_eq!(
        (alert.faults[0].line_index, alert.faults[0].column),
        (panel.warnings[0].line_index, panel.warnings[0].column)
    );
    // A3: the warning FINAL stays a warning.
    assert_eq!(alert.warnings.len(), 1);
    assert_eq!(alert.warnings[0].kind, hune_core::sql::WarningKind::FinalOrSettings);
}

#[test]
fn the_profile_alert_of_each_other_kind_changes_warning_1_only() {
    let (c, d, t, r) = (strings(&["hosts"]), strings(&["metrics"]), strings(&["orders"]), redis_lists());
    for usage in [SqlUse::Panel, SqlUse::Alert] {
        let alert = usage == SqlUse::Alert;
        let m = hune_core::mongo::save_checks(
            &[MONGO],
            &hune_core::mongo::SaveContext { variables: &[], collections: &c, databases: &d, usage },
        );
        let k = hune_core::kafka::save_checks(
            &[KAFKA],
            &hune_core::kafka::SaveContext { variables: &[], topics: &t, groups: None, usage },
        );
        let rd = hune_core::redis::save_checks(
            &[REDIS],
            &hune_core::redis::SaveContext { variables: &[], lists: &r, usage },
        );
        let p =
            hune_core::prom::save_checks(&["up{a=\"$cpu\"}"], &hune_core::prom::SaveContext { variables: &[], usage });
        let counts = [
            (m.faults.len(), m.warnings.len()),
            (k.faults.len(), k.warnings.len()),
            (rd.faults.len(), rd.warnings.len()),
            (p.faults.len(), p.warnings.len()),
        ];
        let want = if alert { (1, 0) } else { (0, 1) };
        assert_eq!(counts, [want; 4], "{usage:?}");
        if alert {
            for (code, message) in [
                (m.faults[0].code, &m.faults[0].message),
                (k.faults[0].code, &k.faults[0].message),
                (rd.faults[0].code, &rd.faults[0].message),
                (p.faults[0].1.code, &p.faults[0].1.message),
            ] {
                assert_eq!(code, ErrorCode::NotPermitted);
                assert!(message.contains("an alert has no variable (23.4)"), "{message}");
            }
        }
    }
}

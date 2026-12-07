// SPDX-License-Identifier: MIT OR Apache-2.0
//! The MySQL source in the API with the real client and a real server: the case MY20 of 16.9d.
//!
//! The test is `#[ignore]`: `tests/ci/mysqlsource.sh` starts the servers and sets the variables `HUNE_TEST_MYS_*`, and
//! then it runs the ignored tests of this binary whose name starts with `my` and two digits. The server under test is a
//! `Harness` of this crate, and its block has the account `hune_ro` of the fixture with TLS (8e.4, 8e.14).

use super::api::{JSON, etag_of, fill, key, post_body};
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::server::limits::Timing;
use hune_core::ids::SourceId;
use hune_source::{MySqlAuthPlugin, MySqlSourceConfig, MySqlTlsMode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

/// The value of a variable of the script. A missing variable stops the test with its name.
fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: run tests/ci/mysqlsource.sh"))
}

/// The block of `hune_ro` with `verify-full`. The plugin of the account follows the product (16.9d).
fn block(id: &str) -> MySqlSourceConfig {
    let plugin = match env("HUNE_TEST_MYS_PRODUCT").as_str() {
        "mysql" => MySqlAuthPlugin::CachingSha2Password,
        _ => MySqlAuthPlugin::MysqlNativePassword,
    };
    let ca = std::fs::read(env("HUNE_TEST_MYS_CA_FILE")).expect("the CA file of the script");
    MySqlSourceConfig {
        id: SourceId::parse(id).unwrap(),
        label: "Shop".to_owned(),
        host: env("HUNE_TEST_MYS_HOST"),
        port: env("HUNE_TEST_MYS_PORT").parse().expect("a port"),
        database: env("HUNE_TEST_MYS_DATABASE"),
        user: env("HUNE_TEST_MYS_RO_USER"),
        password: env("HUNE_TEST_MYS_RO_PASSWORD"),
        auth_plugin: plugin,
        tls_mode: MySqlTlsMode::VerifyFull,
        tls_ca_pem: Some(ca),
        max_query_size: 1_048_576,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(10),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 100_000,
            max_result_bytes: 33_554_432,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(5),
            max_concurrent_per_subject: None,
        },
    }
}

async fn wait_state(h: &Harness, id: &str, state: &str, within: Duration) {
    let start = Instant::now();
    loop {
        let r = get(h.ops, "/readyz").await;
        if r.json()["sources"][id] == state {
            return;
        }
        assert!(start.elapsed() < within, "the source {id} did not get the state {state}: {}", r.text());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn lines(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn runs(h: &Harness) -> Vec<Value> {
    lines(h).into_iter().filter(|v| v["event"] == "query.run").collect()
}

fn kinds(j: &Value) -> Vec<&str> {
    j["columns"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect()
}

/// The panel of 7.63 with no variable: one row for each 20 s of the range of 7.3 (1,081 rows).
const PANEL: [&str; 5] = [
    "SELECT $__timeGroupAlias(created_at, $__interval), AVG(`load`) AS `load`",
    "FROM shop.node_load",
    "WHERE $__timeFilter(created_at)",
    "GROUP BY 1",
    "ORDER BY 1",
];

/// The final SQL of `PANEL` for the range of 7.3 and `max_data_points = 1200` (`G = 20`).
const PANEL_FINAL: &str = "SELECT UNIX_TIMESTAMP(created_at) DIV 20 * 20 AS \"time\", AVG(`load`) AS `load`\n\
                           FROM shop.node_load\n\
                           WHERE created_at BETWEEN FROM_UNIXTIME(1794211200) AND FROM_UNIXTIME(1794232800)\n\
                           GROUP BY 1\n\
                           ORDER BY 1";

/// MY20: the server path with the real client. An options query, a preview, an annotation query and a panel query
/// run on a `mysql` source. With `server.query_inspect = true`, the inspect text is the final SQL. The line
/// `query.run` has `source_kind` `mysql`, the field `mysql_code` and the SHA-256 of the SQL.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/mysqlsource.sh"]
async fn my20_the_four_routes_run_on_a_real_mysql_source_with_the_inspect_text_and_the_log_line() {
    // The annotation: one mark for each sample of `c3` whose load is 1.0 (44 samples, one each 500 s).
    let annotation = "SELECT created_at AS time, host AS title, env AS text FROM shop.node_load \
                      WHERE $__timeFilter(created_at) AND host = 'c3' AND `load` = 1.0 ORDER BY 1";
    let options = "SELECT DISTINCT host FROM shop.node_load ORDER BY 1";
    let mut doc: Value = serde_json::from_str(&doc_on("my20dash", "my20", "time_series", &PANEL)).unwrap();
    doc["variables"] = json!([{
        "kind": "query", "name": "host", "label": null, "hide": "none", "source": "my20",
        "sql": [options], "multi": false, "include_all": false, "all_value": null, "refresh": "load",
        "sort": "alpha_asc", "regex": null, "default": ["a1"]
    }]);
    doc["annotations"] = json!([{"name": "Low load", "source": "my20", "color": "red", "sql": [annotation]}]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let h = Harness::start_with(
        Timing { probe_sources: true, ..test_timing() },
        |root| {
            fill(root);
            std::fs::write(root.join("transit/my20dash.json"), &stored).unwrap();
        },
        |c| {
            c.server.query_inspect = true;
            c.mysql_sources.push(block("my20"));
        },
    )
    .await;
    wait_state(&h, "my20", "up", Duration::from_secs(60)).await;
    let etag = etag_of(&get(h.addr, "/api/dashboards/my20dash").await);
    let range = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64});
    let host = json!({"host": {"all": false, "values": ["a1"]}});

    // The panel query: the rule of 7.68 gives the kind `time` to the column `time`.
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/my20dash/panels/1/query",
        &[JSON],
        &panel_body(&etag, json!({"variables": host})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 1081);
    assert_eq!(kinds(&j), ["time", "number"]);
    assert_eq!(j["values"][0][0], json!(1_794_211_200_u64));
    assert_eq!(j["values"][0][1080], json!(1_794_232_800_u64));
    // The inspect text is the final SQL, and the line `query.run` holds its SHA-256.
    let shown = j["sql"].as_str().expect("the member sql").to_owned();
    assert_eq!(shown, PANEL_FINAL);
    let want: String = Sha256::digest(shown.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let panel_line = runs(&h).into_iter().find(|l| l["kind"] == "panel").expect("the line of the panel query");
    assert_eq!((panel_line["source_kind"].as_str(), panel_line["outcome"].as_str()), (Some("mysql"), Some("ok")));
    assert_eq!(panel_line["sql_sha256"], want);
    assert_eq!(panel_line["rows"], 1081);
    assert!(panel_line.get("mysql_code").is_some_and(Value::is_null), "{panel_line}");
    for other in ["clickhouse_code", "sqlstate", "mongo_code", "kafka_code", "prometheus_error_type", "redis_code"] {
        assert!(panel_line[other].is_null(), "{other}");
    }

    // A preview of the same draft panel gives the same rows and the same final SQL.
    let mut panel = draft_panel("x");
    panel["data"]["query"]["source"] = json!("my20");
    panel["data"]["query"]["format"] = json!("time_series");
    panel["data"]["query"]["sql"] = json!(PANEL);
    let r = post_preview(&h, "my20", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!((r.json()["rows"].as_u64(), r.json()["sql"].as_str()), (Some(1081), Some(PANEL_FINAL)));

    // The options of the saved variable: the hosts of the fixture, with the quote mark of `b'2`.
    let mut body = range.clone();
    body["variables"] = host.clone();
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/my20dash/variables/host/options",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let answer = r.json();
    let values: Vec<&str> =
        answer["options"].as_array().unwrap().iter().map(|o| o["value"].as_str().unwrap()).collect();
    assert_eq!(values, ["a1", "b'2", "c3"]);

    // The annotation query.
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/my20dash/annotations/0/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 44);
    assert_eq!(j["annotations"][0], json!([1_794_211_200_000_i64, null, "c3", "dev", []]));
    assert_eq!(j["annotations"][1][0], json!(1_794_211_700_000_i64));

    // An unknown table: `422 query_error` with `mysql_code` 1146, in the answer and in the line.
    let doc = doc_on("my20err", "my20", "table", &["SELECT n FROM shop.no_such_table"]);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let e = etag_of(&r);
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/my20err/panels/1/query",
        &[JSON],
        &panel_body(&e, json!({"variables": {}})),
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert_eq!(r.json()["error"]["mysql_code"], 1146);
    let last = runs(&h).pop().unwrap();
    assert_eq!((last["mysql_code"].as_i64(), last["outcome"].as_str()), (Some(1146), Some("sql_error")));

    // Each route wrote a line of the kind `mysql`, and no line holds the text of a query, a value or a secret.
    let kinds_seen: Vec<String> = runs(&h).iter().map(|l| l["kind"].as_str().unwrap().to_owned()).collect();
    for kind in ["panel", "preview", "options", "annotation"] {
        assert!(kinds_seen.iter().any(|k| k == kind), "no line of the kind {kind}: {kinds_seen:?}");
    }
    assert!(runs(&h).iter().all(|l| l["source_kind"] == "mysql"));
    let all = h.logger.memory_lines().join("\n");
    for needle in ["node_load", "no_such_table", "FROM_UNIXTIME", "b'2", "\"dev\""] {
        assert!(!all.contains(needle), "the log holds {needle}");
    }
    assert!(!all.contains(&env("HUNE_TEST_MYS_RO_PASSWORD")), "the log holds the password");
    // The line `source.up` has the kind. The list of the sources holds no port and no account (MY22).
    let up = lines(&h).into_iter().find(|l| l["event"] == "source.up" && l["source"] == "my20").expect("source.up");
    assert_eq!(up["source_kind"], "mysql");
    let listed = get(h.addr, "/api/sources").await.text();
    for hidden in [env("HUNE_TEST_MYS_PORT"), env("HUNE_TEST_MYS_RO_USER")] {
        assert!(!listed.contains(&hidden), "{hidden}: {listed}");
    }
}

/// MY19: an annotation query gives its marks by 7.69. A time column gives the marks at its times. The macro `$__time`
/// gives a column `time_sec`, which is not a role of 7.37: `annotation_invalid` with the reason `no_time`. A column
/// `time` of Unix seconds is read as epoch milliseconds: marks in January 1970.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/mysqlsource.sh"]
async fn my19_an_annotation_query_gives_marks_and_time_gives_january_1970() {
    let filter = "FROM shop.node_load WHERE $__timeFilter(created_at) AND host = 'c3' AND `load` = 1.0 ORDER BY 1";
    let at_time = format!("SELECT created_at AS time, host AS title, env AS text {filter}");
    let in_seconds = format!("SELECT UNIX_TIMESTAMP(created_at) AS time, host AS title, env AS text {filter}");
    let macro_time = format!("SELECT $__time(created_at), host AS title, env AS text {filter}");
    let mut doc: Value = serde_json::from_str(&doc_on("my19dash", "my19", "table", &["SELECT 1 AS n"])).unwrap();
    doc["annotations"] = json!([
        {"name": "At the time", "source": "my19", "color": "red", "sql": [at_time]},
        {"name": "In seconds", "source": "my19", "color": "blue", "sql": [in_seconds]},
        {"name": "Macro", "source": "my19", "color": "green", "sql": [macro_time]}
    ]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let h = Harness::start_with(
        Timing { probe_sources: true, ..test_timing() },
        |root| {
            fill(root);
            std::fs::write(root.join("transit/my19dash.json"), &stored).unwrap();
        },
        |c| c.mysql_sources.push(block("my19")),
    )
    .await;
    wait_state(&h, "my19", "up", Duration::from_secs(60)).await;
    let etag = etag_of(&get(h.addr, "/api/dashboards/my19dash").await);
    let body = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64, "variables": {}});
    let mut marks = Vec::new();
    for index in 0..2 {
        let r = call(
            h.addr,
            "POST",
            &format!("/api/dashboards/my19dash/annotations/{index}/query"),
            &[JSON],
            &serde_json::to_vec(&body).unwrap(),
        )
        .await;
        assert_eq!(r.status, 200, "{}", r.text());
        marks.push(r.json());
    }
    assert_eq!(marks[0]["rows"], 44);
    assert_eq!(marks[0]["annotations"][0][0], json!(1_794_211_200_000_i64));
    // The same rows in seconds: the first mark is 1,794,211,200 ms after the epoch, on 1970-01-21.
    assert_eq!(marks[1]["rows"], 44);
    assert_eq!(marks[1]["annotations"][0][0], json!(1_794_211_200_i64));
    assert_eq!(marks[1]["annotations"][0][2], "c3");
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/my19dash/annotations/2/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "annotation_invalid"), "{}", r.text());
    assert_eq!(r.json()["error"]["reason"], "no_time");
}

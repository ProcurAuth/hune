// SPDX-License-Identifier: MIT OR Apache-2.0
//! The MySQL source in the API: the cases MY21 to MY25 of 16.9d, the dispatch by the kind of the source, the error
//! map of 8e.9, the log lines of 14.7 and the stop of 14.13.
//!
//! The tests use the fake server of `hune-source` (`FakeMySql`). Each block points at the port of a fake, with no TLS
//! and the plugin `mysql_native_password`, so the tests need no MySQL server. The test with the real client is the
//! ignored case MY20 in `mysql_real.rs`.

use super::api::{JSON, etag_of, fill, key, post_body, put};
use super::authzen_pdp::*;
use super::harness::*;
use super::pg_source::doc_on;
use super::query::{draft_panel, panel_body, post_preview, preview_body};
use crate::config::Config;
use crate::server::limits::Timing;
use hune_core::ids::SourceId;
use hune_source::{
    FakeMySql, FakeMySqlAnswer as Answer, FakeMySqlColumn as Column, FakeMySqlScript as Script, FakeMySqlSeen as Seen,
    FakeMySqlValue as V, MySqlAuthPlugin, MySqlSourceConfig, MySqlTlsMode,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

/// The password of the fake servers: the fake checks the scramble of `mysql_native_password` with it.
pub(super) const PASSWORD: &str = "my-password-marker";

/// The settings of a `mysql` block on the fake server at `port`.
pub(super) fn mysql_block(id: &str, label: &str, port: u16) -> MySqlSourceConfig {
    MySqlSourceConfig {
        id: SourceId::parse(id).unwrap(),
        label: label.to_owned(),
        host: "127.0.0.1".to_owned(),
        port,
        database: "my_database_marker".to_owned(),
        user: "my-user-marker".to_owned(),
        password: PASSWORD.to_owned(),
        auth_plugin: MySqlAuthPlugin::MysqlNativePassword,
        tls_mode: MySqlTlsMode::Disable,
        tls_ca_pem: None,
        max_query_size: 1_048_576,
        limits: hune_source::SourceLimits {
            connect_timeout: Duration::from_secs(2),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 50_000,
            max_result_bytes: 33_554_432,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(1),
            max_concurrent_per_subject: None,
        },
    }
}

/// A result of two rows with five types of 7.67.
pub(super) fn five_types() -> Answer {
    Answer::Rows {
        columns: vec![
            Column::datetime("time"),
            Column::double("v"),
            Column::text("host"),
            Column::bigint("n"),
            Column::decimal("d"),
        ],
        rows: vec![
            vec![
                V::DateTime(2026, 11, 9, 8, 0, 0, 125_000),
                V::Double(1.5),
                V::Text("node-a".to_owned()),
                V::Int(7),
                V::Text("12.500000000".to_owned()),
            ],
            vec![
                V::DateTime(2026, 11, 9, 8, 1, 0, 0),
                V::Null,
                V::Text("node-b".to_owned()),
                V::Int(-8),
                V::Text("0.1".to_owned()),
            ],
        ],
    }
}

fn probing() -> Timing {
    Timing { probe_sources: true, ..test_timing() }
}

/// Starts a fake with the script, and a server with a block `id` on it. `files` fills the volume after `fill`. The
/// probe runs at once, and the function waits for the state `up`.
async fn start_mysql(
    id: &str,
    script: Script,
    files: impl FnOnce(&Path),
    edit: impl FnOnce(&mut Config),
) -> (Harness, FakeMySql) {
    let fake = FakeMySql::start(script).await;
    let block = mysql_block(id, "Shop", fake.port());
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            files(root);
        },
        |c| {
            c.mysql_sources.push(block);
            edit(c);
        },
    )
    .await;
    wait_state(&h, id, "up").await;
    (h, fake)
}

async fn wait_state(h: &Harness, id: &str, state: &str) {
    for _ in 0..200 {
        if get(h.ops, "/readyz").await.json()["sources"][id] == state {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the source {id} never got the state {state}");
}

async fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..400 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timeout while waiting for: {what}");
}

fn log(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn runs(h: &Harness) -> Vec<Value> {
    log(h).into_iter().filter(|v| v["event"] == "query.run").collect()
}

/// Creates a dashboard with one panel on `source` and gives its etag.
async fn create(h: &Harness, uid: &str, source: &str, format: &str, sql: &[&str]) -> String {
    let doc = doc_on(uid, source, format, sql);
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &key())], &post_body("transit", &doc))
        .await;
    assert_eq!(r.status, 201, "{uid}: {}", r.text());
    etag_of(&r)
}

async fn run_panel(h: &Harness, uid: &str, etag: &str) -> Resp {
    let url = format!("/api/dashboards/{uid}/panels/1/query");
    call(h.addr, "POST", &url, &[JSON], &panel_body(etag, json!({"variables": {}}))).await
}

fn pointers(r: &Resp) -> Vec<(String, String)> {
    r.json()["error"]["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| (e["pointer"].as_str().unwrap().to_owned(), e["code"].as_str().unwrap().to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

fn strings(v: &Value, member: &str) -> Vec<String> {
    v["columns"].as_array().unwrap().iter().map(|c| c[member].as_str().unwrap().to_owned()).collect()
}

fn prepared(fake: &FakeMySql) -> Vec<String> {
    fake.seen()
        .into_iter()
        .filter_map(|s| match s {
            Seen::Prepare(_, text) => Some(text),
            _ => None,
        })
        .collect()
}

fn executed(fake: &FakeMySql) -> Vec<u32> {
    fake.seen()
        .into_iter()
        .filter_map(|s| match s {
            Seen::Execute(conn) => Some(conn),
            _ => None,
        })
        .collect()
}

fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The fields of the seven source codes of a line: only `mysql_code` can be other than `null` (14.7).
fn assert_only_mysql_code(line: &Value) {
    for other in ["clickhouse_code", "sqlstate", "mongo_code", "kafka_code", "prometheus_error_type", "redis_code"] {
        assert!(line[other].is_null(), "{other}: {line}");
    }
    assert!(line.get("mysql_code").is_some(), "{line}");
}

#[tokio::test]
async fn my21_a_panel_query_gives_the_frame_of_7_67_and_runs_the_final_sql_of_the_dialect_mysql() {
    let script = Script::mysql(PASSWORD).rule("FROM metrics.node_load", five_types());
    let (h, fake) = start_mysql("shop21", script, |_| {}, |c| c.server.query_inspect = true).await;
    let sql = ["SELECT created_at AS time, v, host, n, d", "FROM metrics.node_load", "WHERE $__timeFilter(created_at)"];
    let etag = create(&h, "my21", "shop21", "table", &sql).await;
    let r = run_panel(&h, "my21", &etag).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["rows"], 2);
    assert_eq!(strings(&j, "name"), ["time", "v", "host", "n", "d"]);
    assert_eq!(strings(&j, "type"), ["datetime", "double", "varchar", "bigint", "decimal"]);
    assert_eq!(strings(&j, "kind"), ["time", "number", "text", "number_text", "number_text"]);
    assert_eq!(j["values"][0], json!([1_794_211_200.125, 1_794_211_260_u64]));
    assert_eq!(j["values"][1], json!([1.5, null]));
    assert_eq!(j["values"][2], json!(["node-a", "node-b"]));
    assert_eq!(j["values"][3], json!(["7", "-8"]));
    assert_eq!(j["values"][4], json!(["12.500000000", "0.1"]));
    // The server gives no summary: `read_rows` and `read_bytes` are null (7.67).
    assert!(j["stats"]["read_rows"].is_null() && j["stats"]["read_bytes"].is_null(), "{}", j["stats"]);
    assert!(j["stats"]["result_bytes"].as_u64().is_some_and(|b| b > 0), "{}", j["stats"]);
    // The inspect text is the final SQL, with the macro of 7.63 (7.2 step 12).
    let shown = j["sql"].as_str().expect("the member sql").to_owned();
    assert_eq!(
        shown,
        "SELECT created_at AS time, v, host, n, d\nFROM metrics.node_load\n\
         WHERE created_at BETWEEN FROM_UNIXTIME(1794211200) AND FROM_UNIXTIME(1794232800)"
    );
    // One COM_STMT_PREPARE holds the attribution comment, a line end and the final SQL (8e.6 step 6, 8e.12).
    let texts = prepared(&fake);
    assert_eq!(texts.len(), 1, "{texts:?}");
    let (comment, rest) = texts[0].split_once('\n').expect("a line end after the comment");
    assert!(comment.starts_with("/*hune {") && comment.ends_with("}*/"), "{comment}");
    assert!(comment.contains(r#""kind":"panel""#) && comment.contains(r#""uid":"my21""#), "{comment}");
    assert_eq!(rest, shown);
    // The line `query.run`: the kind, the field `mysql_code` and the SHA-256 of the final SQL without the comment.
    let lines = runs(&h);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert_eq!((line["source_kind"].as_str(), line["outcome"].as_str()), (Some("mysql"), Some("ok")));
    assert_eq!((line["rows"].as_u64(), line["status"].as_u64()), (Some(2), Some(200)));
    assert_only_mysql_code(line);
    assert!(line["mysql_code"].is_null());
    assert_eq!(line["sql_sha256"], sha256(&shown));
}

#[tokio::test]
async fn my21_the_rule_of_7_68_gives_the_kind_time_to_a_first_column_time_sec_of_a_time_series() {
    let epoch = || Answer::Rows {
        columns: vec![Column::bigint("time_sec"), Column::double("v")],
        rows: vec![vec![V::Int(1_794_211_200), V::Double(1.0)], vec![V::Int(1_794_211_220), V::Double(2.0)]],
    };
    let named_time = Answer::Rows {
        columns: vec![Column::int("time"), Column::double("v")],
        rows: vec![vec![V::Int(1_794_211_200), V::Double(3.0)]],
    };
    let other = Answer::Rows {
        columns: vec![Column::bigint("t"), Column::double("v")],
        rows: vec![vec![V::Int(1_794_211_200), V::Double(4.0)]],
    };
    let script = Script::mysql(PASSWORD)
        .rule("FROM epoch_table", epoch())
        .rule("FROM named_table", named_time)
        .rule("FROM other_table", other);
    let (h, _fake) = start_mysql("shop21t", script, |_| {}, |_| {}).await;
    let sql = |table: &str| format!("SELECT $__time(created_at), v FROM {table} ORDER BY 1");
    let kinds = |r: &Resp| strings(&r.json(), "kind");
    // The format `time_series`: the first column `time_sec` of Unix seconds gets the kind `time`.
    let e = create(&h, "my21ts", "shop21t", "time_series", &[sql("epoch_table").as_str()]).await;
    let r = run_panel(&h, "my21ts", &e).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(kinds(&r), ["time", "number"]);
    assert_eq!(r.json()["values"][0], json!([1_794_211_200_u64, 1_794_211_220_u64]));
    // The name `time` has the same rule, also for an `int`.
    let e = create(&h, "my21name", "shop21t", "time_series", &[sql("named_table").as_str()]).await;
    assert_eq!(kinds(&run_panel(&h, "my21name", &e).await), ["time", "number"]);
    // Another name keeps the kind of 7.67.
    let e = create(&h, "my21other", "shop21t", "time_series", &[sql("other_table").as_str()]).await;
    assert_eq!(kinds(&run_panel(&h, "my21other", &e).await), ["number_text", "number"]);
    // The format `table` keeps the kind of 7.67.
    let e = create(&h, "my21table", "shop21t", "table", &[sql("epoch_table").as_str()]).await;
    assert_eq!(kinds(&run_panel(&h, "my21table", &e).await), ["number_text", "number"]);
    // The preview applies the rule to the format of the draft panel (6.22).
    let mut panel = draft_panel(&sql("epoch_table"));
    panel["data"]["query"]["source"] = json!("shop21t");
    panel["data"]["query"]["format"] = json!("time_series");
    let r = post_preview(&h, "shop21t", &preview_body(json!({"panel": panel.clone()}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(kinds(&r), ["time", "number"]);
    panel["data"]["query"]["format"] = json!("table");
    let r = post_preview(&h, "shop21t", &preview_body(json!({"panel": panel}))).await;
    assert_eq!(kinds(&r), ["number_text", "number"]);
}

#[tokio::test]
async fn my21_a_dashboard_with_one_panel_on_each_kind_of_source_runs_each_panel() {
    use super::fake_ch::{FRAME_BODY, Fake};
    use super::query::queries;
    use hune_source::{FakeKafka, FakeMongo, FakeMongoReply, KafkaConnector, KafkaError};
    let ch = Fake::start(queries(FRAME_BODY)).await;
    let my = FakeMySql::start(Script::mysql(PASSWORD).rule("FROM orders", five_types())).await;
    let mongo_block = super::mongo_source::mongo_block("docs21", "Docs");
    let mongo = FakeMongo::for_config(&mongo_block);
    crate::server::sources::test_connectors::put("docs21", mongo.connector());
    let kafka = super::kafka_source::healthy();
    let shared = kafka.clone();
    crate::server::sources::test_connectors::put_kafka(
        "events21",
        KafkaConnector::from_fn(move |_options| {
            let f = shared.clone();
            async move { Ok::<FakeKafka, KafkaError>(f) }
        }),
    );
    let my_block = mysql_block("shop21k", "Shop", my.port());
    let h = start_with_fake(&ch, fill, |c| {
        c.postgres_sources.push(super::pg_source::pg_block("metrics", "Metrics"));
        c.mongo_sources.push(mongo_block);
        c.kafka_sources.push(super::kafka_source::kafka_block("events21", "Events"));
        c.mysql_sources.push(my_block);
        // A prometheus block and a redis block that no server serves.
        super::seven_kinds::add_other_kinds(c, "21");
    })
    .await;
    for id in ["prod", "docs21", "events21", "shop21k"] {
        wait_state(&h, id, "up").await;
    }
    let mongo_text = r#"{"collection":"orders","aggregate":[{"$match":{"ts":{"$gte":"$__timeFrom","$lte":"$__timeTo"}}},{"$project":{"_id":0,"host":1,"load":1}}]}"#;
    let kafka_text =
        r#"{"messages":{"topic":"orders","partitions":[0],"from":"earliest","until":"end","limit":10,"value":"text"}}"#;
    let panels = [
        ("prod", "SELECT 1 AS n"),
        ("metrics", "SELECT 1 AS n"),
        ("docs21", mongo_text),
        ("events21", kafka_text),
        ("shop21k", "SELECT created_at AS time, v, host, n, d FROM orders"),
        ("pm21", super::seven_kinds::text_of("prometheus")),
        ("rd21", super::seven_kinds::text_of("redis")),
    ];
    let mut doc: Value = serde_json::from_str(&doc_on("mykinds", "prod", "table", &["SELECT 1 AS n"])).unwrap();
    doc["sections"][0]["panels"] = json!([]);
    for (id, (source, sql)) in (90_u32..).zip(panels) {
        let raw: Value = serde_json::from_str(&doc_on("x", source, "table", &[sql])).unwrap();
        let mut panel = raw["sections"][0]["panels"][0].clone();
        panel["id"] = json!(id);
        panel["grid"]["y"] = json!(id * 10);
        doc["sections"][0]["panels"].as_array_mut().unwrap().push(panel);
    }
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards",
        &[JSON, ("Idempotency-Key", &key())],
        &post_body("transit", &serde_json::to_string(&doc).unwrap()),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    let etag = etag_of(&r);
    mongo.push_read(FakeMongoReply::docs(&[r#"{"host":"node-a","load":1.5}"#]));
    super::kafka_source::offsets_answer_for_spans(&kafka);
    super::kafka_source::push_fetch_for_spans(&kafka, b"alpha".to_vec());
    // The PostgreSQL, Prometheus and Redis blocks have no server: each panel reaches its source and gets `503 source_unavailable`.
    let want = [
        (200, "clickhouse"),
        (503, "postgres"),
        (200, "mongodb"),
        (200, "kafka"),
        (200, "mysql"),
        (503, "prometheus"),
        (503, "redis"),
    ];
    for (id, (status, kind)) in (90_u32..).zip(want) {
        let url = format!("/api/dashboards/mykinds/panels/{id}/query");
        let r = call(h.addr, "POST", &url, &[JSON], &panel_body(&etag, json!({"variables": {}}))).await;
        assert_eq!(r.status, status, "{kind}: {}", r.text());
        let lines = runs(&h);
        let line = lines.last().expect("a line query.run");
        assert_eq!((line["source_kind"].as_str(), line["panel"].as_u64()), (Some(kind), Some(u64::from(id))));
    }
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/mykinds/panels/94/query",
        &[JSON],
        &panel_body(&etag, json!({"variables": {}})),
    )
    .await;
    assert_eq!(r.json()["rows"], 2, "{}", r.text());
    assert_eq!(prepared(&my).len(), 2, "the two MySQL panel queries reached the MySQL fake only");
}

#[tokio::test]
async fn my21_the_errors_of_the_server_map_to_the_codes_of_8e_9_with_mysql_code() {
    let script = Script::mysql(PASSWORD)
        .rule("FROM missing", Answer::PrepareError(1146, "Table 'shop.missing' doesn't exist\nsecond line".to_owned()))
        .rule("FROM hidden", Answer::PrepareError(1142, "SELECT command denied to user".to_owned()))
        .rule("FROM blobs", Answer::Rows { columns: vec![Column::blob("b")], rows: vec![] })
        .rule(
            "FROM definer_view",
            Answer::ExecuteError(1792, "Cannot execute statement in a READ ONLY transaction".to_owned()),
        )
        .rule(
            "FROM slow_table",
            Answer::ExecuteError(
                3024,
                "Query execution was interrupted, maximum statement execution time exceeded".to_owned(),
            ),
        )
        .rule("FROM big_sort", Answer::PrepareError(1038, "Out of sort memory".to_owned()));
    let (h, fake) = start_mysql("shop21e", script, |_| {}, |_| {}).await;
    // Each case: the table, the status, the code, and the member `mysql_code` (`None`: no member).
    let cases: [(&str, u16, &str, Option<Value>); 6] = [
        ("missing", 422, "query_error", Some(json!(1146))),
        ("hidden", 502, "source_access_denied", None),
        ("blobs", 422, "query_error", Some(Value::Null)),
        ("definer_view", 422, "query_error", Some(json!(1792))),
        ("slow_table", 504, "query_timeout", None),
        ("big_sort", 422, "query_memory_limit", None),
    ];
    for (table, status, code, mysql_code) in cases {
        let uid = format!("my21{}", table.replace('_', ""));
        let etag = create(&h, &uid, "shop21e", "table", &[format!("SELECT * FROM {table}").as_str()]).await;
        let r = run_panel(&h, &uid, &etag).await;
        assert_eq!((r.status, r.code().as_str()), (status, code), "{table}: {}", r.text());
        let err = r.json()["error"].clone();
        for other in ["clickhouse_code", "sqlstate", "mongo_code", "kafka_code", "prometheus_error_type", "redis_code"]
        {
            assert!(err.get(other).is_none(), "{table}: {other}");
        }
        assert_eq!(err.get("mysql_code").cloned(), mysql_code, "{table}");
        if code != "query_memory_limit" {
            assert_eq!(err["source"], "shop21e", "{table}");
        }
        if code == "query_error" {
            assert!(err["query_id"].is_string(), "{table}");
        }
    }
    // The message of `query_error` is the first line of the message of the server (8e.9).
    let etag = etag_of(&get(h.addr, "/api/dashboards/my21missing").await);
    let r = run_panel(&h, "my21missing", &etag).await;
    assert_eq!(r.json()["error"]["message"], "Table 'shop.missing' doesn't exist");
    // A refused type stops the query before the execute (8e.6 step 7).
    let blobs = prepared(&fake).iter().position(|t| t.contains("FROM blobs")).unwrap();
    assert!(prepared(&fake).len() > blobs);
    // The log lines: the outcome and the field `mysql_code`. No line holds a message of the server.
    let lines = runs(&h);
    let by_code: Vec<(Option<&str>, Option<i64>)> =
        lines.iter().map(|l| (l["outcome"].as_str(), l["mysql_code"].as_i64())).collect();
    assert_eq!(
        &by_code[..6],
        [
            (Some("sql_error"), Some(1146)),
            (Some("sql_error"), None),
            (Some("sql_error"), None),
            (Some("sql_error"), Some(1792)),
            (Some("timeout"), None),
            (Some("limit"), None),
        ]
    );
    for line in &lines {
        assert_only_mysql_code(line);
    }
    let all = h.logger.memory_lines().join("\n");
    for needle in ["doesn't exist", "command denied", "READ ONLY", "sort memory", "FROM missing"] {
        assert!(!all.contains(needle), "the log holds {needle}");
    }
}

#[tokio::test]
async fn my22_the_sources_list_has_the_kind_mysql_and_its_state_and_no_host_user_database_or_secret() {
    let (h, fake) = start_mysql("shop22", Script::mysql(PASSWORD), |_| {}, |_| {}).await;
    let r = get(h.addr, "/api/sources").await;
    assert_eq!(r.status, 200);
    let items = r.json()["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 2, "{items}");
    assert_eq!((items[0]["id"].as_str(), items[0]["kind"].as_str()), (Some("prod"), Some("clickhouse")));
    assert_eq!(items[1], json!({"id": "shop22", "label": "Shop", "kind": "mysql", "state": "up"}));
    let text = r.text();
    for secret in [
        "127.0.0.1",
        &fake.port().to_string(),
        "my_database_marker",
        "my-user-marker",
        "my-password-marker",
        "MariaDB",
        "8.4.3",
    ] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert_eq!(get(h.ops, "/readyz").await.json()["sources"]["shop22"], "up");
}

#[tokio::test]
async fn my22_a_mysql_source_stays_unknown_until_its_first_probe() {
    // The probe loop is off and no query ran: the start opens no connection to the server (14.12 step 4).
    let fake = FakeMySql::start(Script::mysql(PASSWORD)).await;
    let block = mysql_block("shop22u", "Shop", fake.port());
    let h = Harness::start_with(test_timing(), fill, |c| c.mysql_sources.push(block)).await;
    let listed = get(h.addr, "/api/sources").await.json();
    let item = listed["items"].as_array().unwrap().iter().find(|i| i["id"] == "shop22u").unwrap().clone();
    assert_eq!((item["kind"].as_str(), item["state"].as_str()), (Some("mysql"), Some("unknown")));
    assert!(fake.seen().is_empty(), "{:?}", fake.seen());
}

/// The texts of 16.9d (MY23) that 7.61 or 7.65 refuse. The fault is on the second line of each text.
fn refused_set() -> [(&'static str, [&'static str; 2]); 9] {
    [
        ("an executable comment", ["SELECT 1 AS n", "FROM t /*! , SLEEP(1) */"]),
        ("an executable comment of MariaDB", ["SELECT 1 AS n", "FROM t /*M! , SLEEP(1) */"]),
        ("a hint", ["SELECT 1 AS n", "FROM t /*+ BKA(t) */"]),
        ("a user variable", ["SELECT 1 AS n", "FROM t WHERE a = @x"]),
        ("an assignment", ["SELECT 1 AS n", "FROM t WHERE a = (b := 1)"]),
        ("INTO OUTFILE", ["SELECT * FROM t", "INTO OUTFILE '/tmp/x'"]),
        ("FOR UPDATE", ["SELECT * FROM t", "FOR UPDATE"]),
        ("SLEEP", ["SELECT 1 AS n", "FROM t WHERE SLEEP(10) = 0"]),
        ("an introducer", ["SELECT 1 AS n", "FROM t WHERE a = _latin1'a'"]),
    ]
}

#[tokio::test]
async fn my23_save_create_and_preview_refuse_the_texts_that_break_7_61_or_7_65_with_the_pointer_of_the_line() {
    let (h, fake) = start_mysql("shop23", Script::mysql(PASSWORD), |_| {}, |_| {}).await;
    let e0 = etag_of(&get(h.addr, "/api/dashboards/nodes").await);
    for (name, sql) in refused_set() {
        // The save: 422 with the pointer of the second line.
        let doc = doc_on("nodes", "shop23", "table", &sql);
        let r = put(&h, "nodes", &e0, &doc, &key()).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        let list = pointers(&r);
        assert!(list.iter().any(|(p, _)| p == "/sections/0/panels/0/data/query/sql/1"), "{name}: {list:?}");
        // The create, with `validate_only`.
        let doc = doc_on("created", "shop23", "table", &sql);
        let r = call(h.addr, "POST", "/api/dashboards?validate_only=true", &[JSON], &post_body("transit", &doc)).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        // The preview: the pointer is in the body.
        let mut panel = draft_panel("x");
        panel["data"]["query"]["source"] = json!("shop23");
        panel["data"]["query"]["format"] = json!("table");
        panel["data"]["query"]["sql"] = json!(sql);
        let r = post_preview(&h, "shop23", &preview_body(json!({"panel": panel}))).await;
        assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{name}: {}", r.text());
        assert_eq!(r.json()["error"]["errors"][0]["pointer"], "/panel/data/query/sql/1", "{name}");
    }
    // No refused text reached the server.
    assert!(prepared(&fake).is_empty(), "{:?}", prepared(&fake));
    // A text with the macros of 7.63 is saved on the source.
    let ok = doc_on(
        "nodes",
        "shop23",
        "time_series",
        &[
            "SELECT $__timeGroupAlias(created_at, $__interval), AVG(`load`) AS `load`",
            "FROM metrics.node_load WHERE $__timeFilter(created_at) GROUP BY 1 ORDER BY 1",
        ],
    );
    let r = put(&h, "nodes", &e0, &ok, &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // A macro of the dialect `clickhouse` is not a macro of the dialect `mysql` (7.66, item 3).
    let e1 = etag_of(&r);
    let r = put(&h, "nodes", &e1, &doc_on("nodes", "shop23", "table", &["SELECT $__timeInterval(ts) FROM t"]), &key())
        .await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
}

#[tokio::test]
async fn my23_a_restore_refuses_a_version_that_breaks_7_65_with_the_pointer_of_the_line() {
    let bad = doc_on("myrestore", "shop23r", "table", &["SELECT 1 AS n", "FROM t WHERE SLEEP(10) = 0"]);
    let (h, _fake) = start_mysql(
        "shop23r",
        Script::mysql(PASSWORD),
        |root| std::fs::write(root.join("transit/myrestore.json"), &bad).unwrap(),
        |_| {},
    )
    .await;
    // Version 1 is the file. A good save makes version 2.
    let e0 = etag_of(&get(h.addr, "/api/dashboards/myrestore").await);
    let good = doc_on("myrestore", "shop23r", "table", &["SELECT 1 AS n", "FROM t"]);
    let r = put(&h, "myrestore", &e0, &good, &key()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let e1 = etag_of(&r);
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/myrestore/restore",
        &[JSON, ("If-Match", &format!("\"{e1}\"")), ("Idempotency-Key", &key())],
        br#"{"version":1}"#,
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert_eq!(pointers(&r)[0].0, "/sections/0/panels/0/data/query/sql/1");
}

#[tokio::test]
async fn my23_a_stored_text_that_breaks_7_65_gives_sql_invalid_at_run_time_and_reaches_no_server() {
    let stored = doc_on("mystored", "shop23s", "table", &["SELECT 1 AS n", "FROM t WHERE a = @x"]);
    let (h, fake) = start_mysql(
        "shop23s",
        Script::mysql(PASSWORD),
        |root| std::fs::write(root.join("transit/mystored.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    let before = fake.seen().len();
    let etag = etag_of(&get(h.addr, "/api/dashboards/mystored").await);
    let r = run_panel(&h, "mystored", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (422, "sql_invalid"), "{}", r.text());
    assert_eq!(fake.seen().len(), before, "no command reached the server");
    assert!(runs(&h).is_empty());
}

async fn start_authzen(
    rules: impl Fn(&Q) -> Ans + Send + Sync + 'static,
    id: &str,
    script: Script,
    edit: impl FnOnce(&mut Config),
) -> (Pdp, Harness, FakeMySql) {
    let pdp = Pdp::start(rules).await;
    let url = pdp.url();
    let fake = FakeMySql::start(script).await;
    let mut block = mysql_block(id, "Shop", fake.port());
    block.limits.max_concurrent_per_subject = Some(4);
    let sql = ["SELECT created_at AS time, v, host, n, d", "FROM orders WHERE customer = '$account'"];
    let mut doc: Value = serde_json::from_str(&doc_on("mydash", id, "table", &sql)).unwrap();
    doc["variables"] = json!([{
        "kind": "text", "name": "account", "label": null, "hide": "none", "value_type": "text", "default": ""
    }]);
    let text = serde_json::to_string_pretty(&doc).unwrap();
    let zero = doc_on("myzero", id, "table", &["SELECT created_at AS time FROM orders"]);
    let h = Harness::start_with(
        probing(),
        |root| {
            fill(root);
            std::fs::write(root.join("transit/mydash.json"), &text).unwrap();
            std::fs::write(root.join("transit/myzero.json"), &zero).unwrap();
        },
        |c| {
            authzen(c, &url, Duration::ZERO);
            c.mysql_sources.push(block);
            edit(c);
        },
    )
    .await;
    wait_state(&h, id, "up").await;
    (pdp, h, fake)
}

async fn authed(h: &Harness, method: &str, path: &str, body: &[u8]) -> Resp {
    let t = token("user:alice");
    call(h.addr, method, path, &[JSON, (HEADER, t.as_str())], body).await
}

fn account(etag: &str, value: &str) -> Vec<u8> {
    panel_body(etag, json!({"variables": {"account": {"all": false, "values": [value]}}}))
}

#[tokio::test]
async fn my24_the_ceilings_lower_the_limits_of_a_mysql_query() {
    let five = Answer::Rows { columns: vec![Column::int("n")], rows: (1..=5).map(|n| vec![V::Int(n)]).collect() };
    let script = Script::mysql(PASSWORD)
        .rule("customer = 'five'", five)
        .rule("customer = 'slow'", Answer::Hang(vec![Column::int("n")]));
    let (_pdp, h, fake) = start_authzen(
        |q| {
            let short = q.short();
            if q.action == "dashboard.read" && short.ends_with("dashboard:mydash") {
                Ans::Yes(vec![("max_rows", json!(2)), ("max_duration", json!(1))])
            } else if q.action == "dashboard.read" && short.ends_with("dashboard:myzero") {
                Ans::Yes(vec![("max_rows", json!(0))])
            } else {
                Ans::yes()
            }
        },
        "shop24",
        script,
        |_| {},
    )
    .await;
    let got = authed(&h, "GET", "/api/dashboards/mydash", b"").await;
    assert_eq!(got.status, 200, "{}", got.text());
    let e = etag_of(&got);
    // The result has 5 rows and the ceiling is 2: 403 ceiling_exceeded, and the page gets no row.
    let r = authed(&h, "POST", "/api/dashboards/mydash/panels/1/query", &account(&e, "five")).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!(
        (err["action"].as_str(), err["ceiling"].as_str(), err["limit"].as_u64()),
        (Some("dashboard.read"), Some("max_rows"), Some(2))
    );
    let run = runs(&h).into_iter().next().unwrap();
    assert_eq!(
        (run["source_kind"].as_str(), run["outcome"].as_str(), run["ceiling"].as_bool()),
        (Some("mysql"), Some("ceiling"), Some(true))
    );
    assert_eq!((run["max_result_rows"].as_u64(), run["max_execution_time_s"].as_u64()), (Some(2), Some(1)));
    // The session time limit of the query is the ceiling of 1 s (8e.6 step 4).
    let limits: Vec<String> = fake
        .seen()
        .into_iter()
        .filter_map(|s| match s {
            Seen::Query(_, t) if t.starts_with("SET SESSION max_execution_time") => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(limits, ["SET SESSION max_execution_time = 1000"]);
    // A query that the server does not end stops at the deadline of the client (1 s + 5 s): 403 with `max_duration`,
    // and `KILL QUERY` stops the statement (8e.8).
    let started = std::time::Instant::now();
    let r = authed(&h, "POST", "/api/dashboards/mydash/panels/1/query", &account(&e, "slow")).await;
    assert_eq!((r.status, r.code().as_str()), (403, "ceiling_exceeded"), "{}", r.text());
    assert_eq!(
        (r.json()["error"]["ceiling"].as_str(), r.json()["error"]["limit"].as_u64()),
        (Some("max_duration"), Some(1))
    );
    assert!(started.elapsed() < Duration::from_secs(12), "{:?}", started.elapsed());
    let slow = *executed(&fake).last().unwrap();
    wait_for("the kill of the slow query", || fake.killed().contains(&slow)).await;
    // A ceiling of 0 is below the `min` 1 of the action document (11.18): the PEP refuses the answer of the PDP, so
    // the request fails closed with 503 and no command reaches the server. `MySqlSource` refuses a ceiling of 0 too
    // (its unit tests).
    // The cleanup of the killed query can still close its connections, so the check counts the prepared statements.
    let before = prepared(&fake).len();
    let got = authed(&h, "GET", "/api/dashboards/myzero", b"").await;
    assert_eq!((got.status, got.code().as_str()), (503, "pdp_unavailable"), "{}", got.text());
    // The decision comes before the check of the etag (6.20), so the etag of another dashboard serves here.
    let r =
        authed(&h, "POST", "/api/dashboards/myzero/panels/1/query", &panel_body(&e, json!({"variables": {}}))).await;
    assert_eq!((r.status, r.code().as_str()), (503, "pdp_unavailable"), "{}", r.text());
    assert_eq!(prepared(&fake).len(), before, "the query reached the server");
}

#[tokio::test]
async fn my25_the_log_holds_no_sql_row_grant_line_or_value_and_the_action_document_holds_the_mysql_source() {
    let rows = Answer::Rows {
        columns: vec![Column::text("customer"), Column::double("amount")],
        rows: vec![vec![V::Text("row-value-marker-5521".to_owned()), V::Double(42.25)]],
    };
    let bad = FakeMySql::start(Script {
        grants: vec![
            "GRANT USAGE ON *.* TO `hune`@`%` IDENTIFIED BY PASSWORD '*hash-marker-9931'".to_owned(),
            "GRANT INSERT ON `grant_marker_db`.* TO `hune`@`%`".to_owned(),
        ],
        ..Script::mariadb(PASSWORD)
    })
    .await;
    let bad_block = mysql_block("bad25", "Bad", bad.port());
    let script = Script::mysql(PASSWORD).rule("customer = 'value-marker-4471'", rows).rule(
        "customer = 'gone'",
        Answer::PrepareError(1146, "Table 'shop.secret_table_marker' doesn't exist".to_owned()),
    );
    let (_pdp, h, _fake) = start_authzen(|_| Ans::yes(), "shop25", script, |c| c.mysql_sources.push(bad_block)).await;
    wait_state(&h, "bad25", "misconfigured").await;
    let e = etag_of(&authed(&h, "GET", "/api/dashboards/mydash", b"").await);
    let r = authed(&h, "POST", "/api/dashboards/mydash/panels/1/query", &account(&e, "value-marker-4471")).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["values"][0], json!(["row-value-marker-5521"]));
    let r = authed(&h, "POST", "/api/dashboards/mydash/panels/1/query", &account(&e, "gone")).await;
    assert_eq!((r.status, r.code().as_str()), (422, "query_error"), "{}", r.text());
    assert_eq!(r.json()["error"]["mysql_code"], 1146);
    // `query.run`: the kind `mysql` and the field `mysql_code`, null for a frame.
    let lines = runs(&h);
    assert_eq!(lines.len(), 2, "{lines:?}");
    for line in &lines {
        assert_eq!(line["source_kind"], "mysql");
        assert_only_mysql_code(line);
    }
    assert!(lines[0]["mysql_code"].is_null() && lines[0]["outcome"] == "ok");
    assert_eq!((lines[1]["mysql_code"].as_i64(), lines[1]["outcome"].as_str()), (Some(1146), Some("sql_error")));
    // The line `source.misconfigured` names the check and the number of the line, and no text of a grant (8e.13).
    let mis = log(&h)
        .into_iter()
        .find(|l| l["event"] == "source.misconfigured" && l["source"] == "bad25")
        .expect("the line source.misconfigured");
    let reason = mis["reason"].as_str().unwrap();
    assert!(reason.starts_with("M1: line 2"), "{reason}");
    assert_eq!(mis["source_kind"], "mysql");
    assert_only_mysql_code(&mis);
    assert!(mis["mysql_code"].is_null());
    // The viewer of the misconfigured source gets the fixed text of 8e.9, not the reason.
    let bad_doc = doc_on("mybad", "bad25", "table", &["SELECT 1 AS n"]);
    let r = authed(&h, "POST", "/api/dashboards?validate_only=true", &post_body("transit", &bad_doc)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // The log holds no SQL text, no row, no grant line, no value, no message of the server and no secret.
    let all = h.logger.memory_lines().join("\n");
    for needle in [
        "value-marker-4471",
        "row-value-marker-5521",
        "42.25",
        "FROM orders",
        "created_at AS time",
        "grant_marker_db",
        "hash-marker-9931",
        "GRANT",
        "secret_table_marker",
        "doesn't exist",
        "my-password-marker",
        "my-user-marker",
        "my_database_marker",
    ] {
        assert!(!all.contains(needle), "the log holds {needle}");
    }
    // The action document holds one resource for each source and names no kind and no product (11.37).
    let doc = get(h.addr, "/.well-known/procurauth/actions").await;
    assert_eq!(doc.status, 200);
    let doc = doc.json();
    let paths: Vec<&str> = doc["resources"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap()).collect();
    for want in ["source:shop25", "source:bad25", "source:prod"] {
        assert!(paths.contains(&want), "{want}: {paths:?}");
    }
    for kind in ["mysql", "MySQL", "MariaDB", "my_database_marker"] {
        assert!(!doc.to_string().contains(kind), "{kind}");
    }
    // The line `source.up` has the kind.
    let up = log(&h).into_iter().find(|v| v["event"] == "source.up" && v["source"] == "shop25");
    assert_eq!(up.unwrap()["source_kind"], "mysql");
}

#[tokio::test]
async fn a_misconfigured_mysql_source_gives_the_fixed_text_and_its_advice_lines_come_once() {
    // A1 and A2 fail on the first source: one line `source.advice` for each check (8e.13).
    let advice = Script { a1: "0".to_owned(), a2: "1".to_owned(), ..Script::mariadb(PASSWORD) };
    let bad = FakeMySql::start(Script {
        grants: vec!["GRANT ALL PRIVILEGES ON *.* TO `hune`@`%` WITH GRANT OPTION".to_owned()],
        ..Script::mysql(PASSWORD)
    })
    .await;
    let bad_block = mysql_block("shopmis", "Bad", bad.port());
    let (h, _fake) = start_mysql("shopadv", advice, |_| {}, |c| c.mysql_sources.push(bad_block)).await;
    wait_state(&h, "shopmis", "misconfigured").await;
    let lines: Vec<Value> = log(&h).into_iter().filter(|l| l["event"] == "source.advice").collect();
    let checks: Vec<(&str, &str)> =
        lines.iter().map(|l| (l["source"].as_str().unwrap(), l["check"].as_str().unwrap())).collect();
    assert_eq!(checks, [("shopadv", "A1"), ("shopadv", "A2")]);
    let mis = log(&h).into_iter().find(|l| l["event"] == "source.misconfigured").expect("source.misconfigured");
    assert_eq!((mis["source"].as_str(), mis["source_kind"].as_str()), (Some("shopmis"), Some("mysql")));
    assert!(mis["reason"].as_str().unwrap().starts_with("M1: line 1"), "{mis}");
    assert!(!h.logger.memory_lines().join("\n").contains("ALL PRIVILEGES"));
    // A panel query on the misconfigured source: 502 with one fixed text, and no `query.run` line (14.7).
    let etag = create(&h, "mymis", "shopmis", "table", &["SELECT 1 AS n"]).await;
    let r = run_panel(&h, "mymis", &etag).await;
    assert_eq!((r.status, r.code().as_str()), (502, "source_misconfigured"), "{}", r.text());
    assert!(!r.text().contains("M1"), "{}", r.text());
    assert!(runs(&h).is_empty());
}

#[tokio::test]
async fn a_client_that_leaves_a_mysql_query_gets_kill_query_and_the_line_cancelled() {
    let script = Script::mysql(PASSWORD).rule("FROM slow_table", Answer::Hang(vec![Column::int("n")]));
    let (h, fake) = start_mysql("shop05", script, |_| {}, |_| {}).await;
    let etag = create(&h, "myleave", "shop05", "table", &["SELECT n FROM slow_table"]).await;
    let mut client = Client::connect(h.addr).await;
    let body = panel_body(&etag, json!({"variables": {}}));
    client.send(&request("POST", "/api/dashboards/myleave/panels/1/query", &[JSON], &body)).await;
    wait_for("the execute", || !executed(&fake).is_empty()).await;
    let conn = executed(&fake)[0];
    drop(client);
    // Hune finds the close of the client and sends `KILL QUERY` for the connection of the query (8e.8).
    wait_for("the kill", || fake.killed().contains(&conn)).await;
    wait_for("the line query.run", || !runs(&h).is_empty()).await;
    let line = &runs(&h)[0];
    assert_eq!(
        (line["outcome"].as_str(), line["status"].as_u64(), line["source_kind"].as_str()),
        (Some("cancelled"), Some(499), Some("mysql"))
    );
    assert!(line["mysql_code"].is_null());
}

#[tokio::test]
async fn a_stop_during_a_mysql_query_sends_kill_query_and_ends_it_with_server_stopping() {
    let script = Script::mysql(PASSWORD).rule("FROM slow_table", Answer::Hang(vec![Column::int("n")]));
    let (mut h, fake) =
        start_mysql("shopstop", script, |_| {}, |c| c.server.shutdown_grace = Duration::from_secs(3)).await;
    let etag = create(&h, "mystop", "shopstop", "table", &["SELECT n FROM slow_table"]).await;
    let addr = h.addr;
    let body = panel_body(&etag, json!({"variables": {}}));
    let slow =
        tokio::spawn(async move { call(addr, "POST", "/api/dashboards/mystop/panels/1/query", &[JSON], &body).await });
    wait_for("the execute", || !executed(&fake).is_empty()).await;
    let conn = executed(&fake)[0];
    // The grace is 3 s: step 4 of 14.13 lasts 0 s, and step 5 sends `KILL QUERY` and closes the connection.
    assert_eq!(h.stop().await, 0);
    let r = slow.await.unwrap();
    assert_eq!((r.status, r.code().as_str()), (503, "server_stopping"), "{}", r.text());
    wait_for("the kill", || fake.killed().contains(&conn)).await;
}

#[tokio::test]
async fn the_options_annotation_and_preview_routes_run_on_a_mysql_source() {
    let regions = Answer::Rows {
        columns: vec![Column::text("region"), Column::text("label")],
        rows: vec![
            vec![V::Text("east".to_owned()), V::Text("East".to_owned())],
            vec![V::Text("west".to_owned()), V::Null],
        ],
    };
    let marks = Answer::Rows {
        columns: vec![Column::datetime("time"), Column::text("title"), Column::text("text"), Column::text("tags")],
        rows: vec![vec![
            V::DateTime(2026, 11, 9, 8, 0, 0, 0),
            V::Text("Deploy".to_owned()),
            V::Text("v1.2".to_owned()),
            V::Text("prod, deploy".to_owned()),
        ]],
    };
    let script = Script::mariadb(PASSWORD).rule("FROM regions", regions).rule("FROM deploys", marks);
    let mut doc: Value = serde_json::from_str(&doc_on("myroutes", "shop20f", "table", &["SELECT 1 AS n"])).unwrap();
    doc["variables"] = json!([{
        "kind": "query", "name": "region", "label": null, "hide": "none", "source": "shop20f",
        "sql": ["SELECT region, label FROM regions ORDER BY 1"], "multi": false, "include_all": false,
        "all_value": null, "refresh": "load", "sort": "alpha_asc", "regex": null, "default": ["east"]
    }]);
    doc["annotations"] = json!([{
        "name": "Deploys", "source": "shop20f", "color": "red",
        "sql": ["SELECT created_at AS time, title, text, tags FROM deploys WHERE $__timeFilter(created_at)"]
    }]);
    let stored = serde_json::to_string_pretty(&doc).unwrap();
    let (h, fake) = start_mysql(
        "shop20f",
        script,
        |root| std::fs::write(root.join("transit/myroutes.json"), &stored).unwrap(),
        |_| {},
    )
    .await;
    let etag = etag_of(&get(h.addr, "/api/dashboards/myroutes").await);
    let range = json!({"etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64});
    // The options of the saved variable: the first column is the value, the second the text.
    let mut body = range.clone();
    body["variables"] = json!({"region": {"all": false, "values": ["east"]}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/myroutes/variables/region/options",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["options"], json!([{"value": "east", "text": "East"}, {"value": "west", "text": "west"}]));
    // The annotation: the roles of 7.69 read the frame of 7.67.
    let mut body = range.clone();
    body["variables"] = json!({"region": {"all": false, "values": ["east"]}});
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/myroutes/annotations/0/query",
        &[JSON],
        &serde_json::to_vec(&body).unwrap(),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["annotations"], json!([[1_794_211_200_000_i64, null, "Deploy", "v1.2", ["prod", "deploy"]]]));
    // The annotation SQL got the macro of the dialect `mysql`.
    let texts = prepared(&fake);
    let deploys = texts.iter().find(|t| t.contains("FROM deploys")).unwrap();
    assert!(deploys.ends_with("WHERE created_at BETWEEN FROM_UNIXTIME(1794211200) AND FROM_UNIXTIME(1794232800)"));
    // The options of a draft variable (a preview).
    let variable = doc["variables"][0].clone();
    let body = json!({
        "uid": "myroutes", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "dashboard_variables": [variable], "variables": {"region": {"all": false, "values": ["east"]}},
        "variable": "region"
    });
    let r = post_preview(&h, "shop20f", &serde_json::to_vec(&body).unwrap()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["options"].as_array().unwrap().len(), 2);
    let kinds: Vec<String> = runs(&h).iter().map(|l| l["kind"].as_str().unwrap().to_owned()).collect();
    assert_eq!(kinds, ["options", "annotation", "preview"]);
    assert!(runs(&h).iter().all(|l| l["source_kind"] == "mysql"));
    assert_eq!(runs(&h)[1]["annotation"], 0);
}

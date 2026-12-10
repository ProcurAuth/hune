// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lookup join through the API: the cases LJ30 to LJ49 of 16.8 (4.25b, 7.90 to 7.99).
//!
//! The fake ClickHouse of `fake_ch.rs` serves S(A) and S(B). The query A reads `shop.orders`, and its lookup B reads
//! `shop.users`, so the fake tells the two parts apart by the text. The fake records each request, so a test can check
//! that a refusal sends nothing to a source. LJ48 uses the fake MongoDB client of 8b.16 for B.

use super::api::{JSON, etag_of, key, post_body, put_body};
use super::authzen_pdp::*;
use super::fake_ch::{Fake, Handler, Rec, Step, healthy, ok};
use super::harness::*;
use crate::config::Config;
use crate::server::sources::test_connectors;
use hune_core::document::folder_file_bytes;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

/// The table of A in the text of each query A.
const A_TABLE: &str = "shop.orders";
/// The table of B in the text of each lookup B. The fake answers a text that names it with the frame of B.
const B_TABLE: &str = "shop.users";
/// A marker text in the keys and in the cells. No message, log line or metric may hold it (7.97).
const MARKER: &str = "mk-7Hq2-lookup";

// ---- The documents --------------------------------------------------------------------------------------------

/// The text of an answer of ClickHouse in the format `JSONCompactEachRowWithNamesAndTypes`.
fn ch(names: &[&str], types: &[&str], rows: &[Value]) -> String {
    let mut out = format!("{}\n{}\n", json!(names), json!(types));
    for row in rows {
        out.push_str(&row.to_string());
        out.push('\n');
    }
    out
}

/// A: three rows, in the order `17`, `42`, `1001`.
fn a3() -> String {
    ch(
        &["user_id", "orders"],
        &["UInt64", "UInt64"],
        &[json!(["17", "310"]), json!(["42", "290"]), json!(["1001", "288"])],
    )
}

/// B: the rows of `17` and `1001`. The collection has no row for `42`.
fn b2() -> String {
    ch(
        &["user_id", "email"],
        &["UInt64", "String"],
        &[json!(["17", "ann@example.org"]), json!(["1001", "bob@example.org"])],
    )
}

fn is_b(rec: &Rec) -> bool {
    rec.sql().contains(B_TABLE)
}

/// A fake ClickHouse: `a` answers each query A and `b` each lookup B.
fn ab(
    a: impl Fn(&Rec) -> Vec<Step> + Send + Sync + 'static,
    b: impl Fn(&Rec) -> Vec<Step> + Send + Sync + 'static,
) -> Handler {
    healthy(move |rec| if is_b(rec) { b(rec) } else { a(rec) })
}

/// An answer with this frame.
fn answer(body: String) -> impl Fn(&Rec) -> Vec<Step> + Send + Sync + 'static {
    move |rec| ok(rec, &body)
}

/// The text of B: the users of the keys.
fn b_sql(table: &str) -> Vec<String> {
    vec![format!("SELECT user_id, email FROM {table}"), "WHERE user_id IN ($__keys)".to_owned()]
}

/// A lookup on `source` with the key `user_id` and the field `email`.
fn lookup(source: &str, sql: &[String]) -> Value {
    json!({"source": source, "sql": sql, "key": "user_id", "match": "user_id", "fields": ["email"]})
}

/// A table panel whose `data.query` runs `sql` on `prod`, with an optional lookup.
fn panel(id: u32, sql: &[String], lookup: Option<Value>) -> Value {
    let mut query =
        json!({"source": "prod", "format": "table", "sql": sql, "min_interval": null, "max_data_points": null});
    if let Some(l) = lookup {
        query["lookup"] = l;
    }
    json!({
        "id": id, "type": "table", "title": format!("Panel {id}"), "description": "", "transparent": false,
        "grid": {"x": 0, "y": (id - 1) * 8, "w": 12, "h": 8},
        "data": {"query": query},
        "transforms": [], "fields": {"defaults": {}, "overrides": []},
        "options": {"show_header": true, "sort": []}, "links": []
    })
}

/// The text of A: the top users of `table`.
fn a_sql(table: &str) -> Vec<String> {
    vec![
        format!("SELECT user_id, count() AS orders FROM {table}"),
        "WHERE $__timeFilter(ts) GROUP BY user_id ORDER BY orders DESC, user_id LIMIT 10".to_owned(),
    ]
}

/// The case of the owner (4.25b): A on `prod`, B on `conf`. `case` goes into the tables, so the fake can answer each
/// panel with its own frames.
fn owner_panel(id: u32, case: &str) -> Value {
    panel(id, &a_sql(&format!("{A_TABLE}{case}")), Some(lookup("conf", &b_sql(&format!("{B_TABLE}{case}")))))
}

fn doc(uid: &str, panels: Vec<Value>, variables: Value) -> String {
    serde_json::to_string_pretty(&json!({
        "format_version": 3, "uid": uid, "title": "Shop", "description": "", "tags": [],
        "time": {"from": "now-6h", "to": "now", "timezone": "utc", "refresh": null},
        "cursor_sync": "off", "links": [], "variables": variables,
        "sections": [{"title": null, "collapsed": false, "panels": panels}]
    }))
    .unwrap()
}

/// The dashboard `shop` with the owner's case on panel 1.
fn shop() -> String {
    doc("shop", vec![owner_panel(1, "")], json!([]))
}

/// Writes the two folders and each document into the folder `transit`.
fn fill_with(docs: Vec<String>) -> impl FnOnce(&Path) {
    move |root| {
        for (folder, title) in [("transit", "Transit desk"), ("ops", "Operations")] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("_folder.json"), folder_file_bytes(title)).unwrap();
        }
        for text in docs {
            let uid = serde_json::from_str::<Value>(&text).unwrap()["uid"].as_str().unwrap().to_owned();
            std::fs::write(root.join(format!("transit/{uid}.json")), text).unwrap();
        }
    }
}

/// Adds the source `conf` on the same fake as `prod`, as `authzen` does in the mode `authzen`.
fn with_conf(c: &mut Config) {
    let mut conf = c.clickhouse[0].clone();
    conf.id = "conf".to_owned();
    conf.label = "Conformance".to_owned();
    c.clickhouse.push(conf);
}

/// Starts a server in the mode `open` with the sources `prod` and `conf` on `fake`.
async fn start(fake: &Fake, docs: Vec<String>, edit: impl FnOnce(&mut Config)) -> Harness {
    let h = start_with_fake(fake, fill_with(docs), |c| {
        with_conf(c);
        edit(c);
    })
    .await;
    wait_source_state(&h, "up").await;
    h
}

/// Starts a server in the mode `authzen` with the PDP `pdp`: `authzen` adds the source `conf`.
async fn start_authzen(fake: &Fake, pdp: &Pdp, docs: Vec<String>, edit: impl FnOnce(&mut Config)) -> Harness {
    let h = start_with_fake(fake, fill_with(docs), |c| {
        authzen(c, &pdp.url(), Duration::ZERO);
        edit(c);
    })
    .await;
    wait_source_state(&h, "up").await;
    h
}

// ---- The requests ---------------------------------------------------------------------------------------------

fn body(etag: &str, extra: Value) -> Vec<u8> {
    let mut v = json!({
        "etag": etag, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "max_data_points": 1200, "variables": {}
    });
    if let (Some(m), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        for (k, x) in e {
            m.insert(k.clone(), x.clone());
        }
    }
    serde_json::to_vec(&v).unwrap()
}

async fn etag(h: &Harness, uid: &str) -> String {
    etag_of(&get(h.addr, &format!("/api/dashboards/{uid}")).await)
}

async fn post(h: &Harness, uid: &str, panel: u32, body: &[u8]) -> Resp {
    call(h.addr, "POST", &format!("/api/dashboards/{uid}/panels/{panel}/query"), &[JSON], body).await
}

/// A request of the subject `sub` in the mode `authzen`.
async fn req(h: &Harness, method: &str, path: &str, sub: &str, extra: &[(&str, &str)], body: &[u8]) -> Resp {
    let t = token(sub);
    let mut headers: Vec<(&str, &str)> = vec![(HEADER, t.as_str())];
    headers.extend_from_slice(extra);
    call(h.addr, method, path, &headers, body).await
}

async fn etag_as(h: &Harness, uid: &str) -> String {
    etag_of(&req(h, "GET", &format!("/api/dashboards/{uid}"), "user:alice", &[], b"").await)
}

fn a_requests(fake: &Fake) -> Vec<Rec> {
    fake.queries().into_iter().filter(|r| !is_b(r)).collect()
}

fn b_requests(fake: &Fake) -> Vec<Rec> {
    fake.queries().into_iter().filter(is_b).collect()
}

fn log(h: &Harness) -> Vec<Value> {
    h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn runs(h: &Harness) -> Vec<Value> {
    log(h).into_iter().filter(|v| v["event"] == "query.run").collect()
}

async fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..500 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timeout: {what}");
}

/// Waits until the budget `server.max_result_memory_bytes` holds no byte: the server drops the body of an answer just
/// after it writes it.
async fn wait_budget_free(h: &Harness) {
    let state = h.state();
    wait_for("the budget holds no byte", || state.budget.in_use() == 0).await;
}

fn names(j: &Value) -> Vec<String> {
    j["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_owned()).collect()
}

/// The error of an answer, with its code and its part.
fn code_and_part(r: &Resp) -> (u16, String, Value) {
    let j = r.json();
    (r.status, j["error"]["code"].as_str().unwrap_or_default().to_owned(), j["error"]["part"].clone())
}

#[test]
fn the_documents_of_the_tests_are_valid() {
    for text in [shop(), doc("x", vec![owner_panel(1, "_c1"), panel(2, &a_sql(A_TABLE), None)], json!([]))] {
        hune_core::document::validate(text.as_bytes(), None).unwrap_or_else(|e| panic!("{e:#?}"));
    }
}

// ---- LJ30: the chain ------------------------------------------------------------------------------------------

#[tokio::test]
async fn lj30_the_chain_gives_one_frame_with_the_member_lookup() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let h = start(&fake, vec![shop()], |_| {}).await;
    let e = etag(&h, "shop").await;
    let r = post(&h, "shop", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    // The fake got A, then B.
    let q = fake.queries();
    assert_eq!(q.len(), 2);
    assert!(!is_b(&q[0]) && is_b(&q[1]));
    // The final text of B holds the keys of A, in the order of their first row, as string literals (7.91).
    let b = q[1].sql();
    assert!(b.contains("user_id IN ('17','42','1001')"), "{b}");
    assert!(!b.contains("$__"), "{b}");
    // The frame of 7.95: the rows of A in their order, the field after the key column, the type and kind of B.
    assert_eq!(names(&j), ["user_id", "email", "orders"]);
    assert_eq!(j["columns"][1], json!({"name": "email", "type": "String", "kind": "text"}));
    assert_eq!(j["values"][0], json!(["17", "42", "1001"]));
    assert_eq!(j["values"][1], json!(["ann@example.org", null, "bob@example.org"]));
    assert_eq!(j["values"][2], json!(["310", "290", "288"]));
    assert_eq!((j["rows"].as_u64(), j["etag"].as_str()), (Some(3), Some(e.as_str())));
    // The members of A, and the member `lookup` with the members of B.
    assert_eq!(j["query_id"], q[0].query_id().as_str());
    assert_eq!(j["lookup"]["query_id"], q[1].query_id().as_str());
    assert_eq!((j["lookup"]["keys"].as_u64(), j["lookup"]["rows"].as_u64()), (Some(3), Some(2)));
    // The stats of B keep `elapsed_ms` only: its counts would tell the size of the columns that `fields` does not name.
    assert!(j["lookup"]["stats"]["elapsed_ms"].is_u64() && j["lookup"]["stats"]["read_rows"].is_null());
    assert!(j["lookup"].get("sql").is_none(), "Inspect is off");
    // The member `lookup` comes after `stats` and is the last member here (7.95).
    let text = r.text();
    assert!(text.find("\"stats\":").unwrap() < text.find("\"lookup\":").unwrap());
    assert!(text.ends_with("}}}"), "{text}");
    // The comment of B names the panel and has `lookup`; the comment of A has none (8.10).
    let comment_b = q[1].param("log_comment").unwrap();
    assert!(comment_b.contains(r#""panel":1,"lookup":true"#), "{comment_b}");
    assert!(!q[0].param("log_comment").unwrap().contains("lookup"));
    wait_budget_free(&h).await;
}

// ---- LJ31: zero keys ------------------------------------------------------------------------------------------

#[tokio::test]
async fn lj31_zero_keys_give_the_null_fields_and_no_member_lookup() {
    let a = |rec: &Rec| {
        let sql = rec.sql();
        if sql.contains("_empty") {
            ok(rec, &ch(&["user_id", "orders"], &["UInt64", "UInt64"], &[]))
        } else {
            ok(
                rec,
                &ch(&["user_id", "orders"], &["Nullable(UInt64)", "UInt64"], &[json!([null, "3"]), json!([null, "4"])]),
            )
        }
    };
    let fake = Fake::start(ab(a, answer(b2()))).await;
    let text = doc("zero", vec![owner_panel(1, "_empty"), owner_panel(2, "_nulls")], json!([]));
    let h = start(&fake, vec![text], |_| {}).await;
    let e = etag(&h, "zero").await;
    for (panel, rows) in [(1, 0), (2, 2)] {
        let r = post(&h, "zero", panel, &body(&e, json!({}))).await;
        assert_eq!(r.status, 200, "{}", r.text());
        let j = r.json();
        assert_eq!(names(&j), ["user_id", "email", "orders"], "{panel}");
        assert_eq!(j["columns"][1], json!({"name": "email", "type": "null", "kind": "null"}));
        assert_eq!(j["rows"], rows);
        assert_eq!(j["values"][1], json!(vec![Value::Null; rows]));
        assert!(j.get("lookup").is_none(), "{panel}: B did not run");
    }
    assert_eq!(a_requests(&fake).len(), 2);
    assert!(b_requests(&fake).is_empty(), "the fake gets no request for B");
    wait_budget_free(&h).await;
}

// R3 (7.95, 7.96): the answer of zero keys has the cap of the size of the output too. 50,000 rows of A with a null key
// and 16 fields give about 10 MB of null cells for 350 KB of A: `422 query_limit` with `part` = `lookup`, and no
// request for B.
#[tokio::test]
async fn lj31_zero_keys_with_a_large_output_give_query_limit() {
    let a_rows: Vec<Value> = (0..50_000).map(|_| json!([null])).collect();
    let a_body = ch(&["user_id"], &["Nullable(UInt64)"], &a_rows);
    let fake = Fake::start(ab(answer(a_body), answer(b2()))).await;
    let fields: Vec<String> = (1..=16).map(|i| format!("f{i:02}")).collect();
    let wide = json!({"source": "conf", "sql": b_sql(B_TABLE), "key": "user_id", "match": "user_id", "fields": fields});
    let text = doc("wide", vec![panel(1, &a_sql(A_TABLE), Some(wide))], json!([]));
    let h = start(&fake, vec![text], |c| {
        for block in &mut c.clickhouse {
            block.limits.max_result_bytes = 1_000_000;
        }
    })
    .await;
    let e = etag(&h, "wide").await;
    let r = post(&h, "wide", 1, &body(&e, json!({}))).await;
    assert_eq!(code_and_part(&r), (422, "query_limit".to_owned(), json!("lookup")), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!((err["limit"].as_str(), err["value"].as_u64()), (Some("max_result_bytes"), Some(1_000_000)));
    assert_eq!(a_requests(&fake).len(), 1);
    assert!(b_requests(&fake).is_empty(), "the fake gets no request for B");
    wait_budget_free(&h).await;
}

// V4 (7.93, 7.96, 8.8): the reservation of the answer of zero keys never waits. A waiter that wants the whole budget
// takes the bytes of A when A ends, so the budget has no room for the answer: `503 source_busy` at once, with
// `source` = S(A), `part` = `lookup` and `Retry-After: 1`. The refusal counts in `hune_source_refused_total` with the
// reason `memory`, as each refusal of 8.8 does. `queue_wait` of S(A) is 3 s, so a wait would show.
#[tokio::test]
async fn lj31_timing_zero_keys_with_no_room_give_source_busy_at_once() {
    let a = |rec: &Rec| {
        let mut steps = vec![Step::Sleep(Duration::from_millis(300))];
        steps.extend(ok(rec, &ch(&["user_id", "orders"], &["Nullable(UInt64)", "UInt64"], &[json!([null, "3"])])));
        steps
    };
    let fake = Fake::start(ab(a, answer(b2()))).await;
    let h = start(&fake, vec![doc("zero", vec![owner_panel(1, "_nulls")], json!([]))], |c| {
        for block in &mut c.clickhouse {
            block.limits.max_result_bytes = 1_000_000;
            block.limits.queue_wait = Duration::from_secs(3);
        }
        c.server.max_result_memory_bytes = 3_100_000;
    })
    .await;
    let e = etag(&h, "zero").await;
    let budget = h.state().budget.clone();
    let (addr, b) = (h.addr, body(&e, json!({})));
    let request = tokio::spawn(async move {
        let r = call(addr, "POST", "/api/dashboards/zero/panels/1/query", &[JSON], &b).await;
        (r, Instant::now())
    });
    // A holds 2 × max_result_bytes while it runs. The waiter takes the rest of the budget now and the bytes of A when
    // A ends.
    wait_for("A reaches the fake", || a_requests(&fake).len() == 1).await;
    let other = budget.clone();
    let taker = tokio::spawn(async move {
        let held = other.reserve_until(3_100_000, tokio::time::Instant::now() + Duration::from_secs(20)).await;
        (held, Instant::now())
    });
    let (r, answered) = request.await.unwrap();
    let (held, a_ended) = taker.await.unwrap();
    let held = held.expect("the waiter got the budget");
    assert_eq!(code_and_part(&r), (503, "source_busy".to_owned(), json!("lookup")), "{}", r.text());
    assert_eq!(r.json()["error"]["source"], "prod");
    assert_eq!(r.header("retry-after"), Some("1"));
    let waited = answered.saturating_duration_since(a_ended);
    assert!(waited < Duration::from_millis(200), "the answer of zero keys waited {waited:?}");
    assert!(b_requests(&fake).is_empty(), "B does not run");
    let m = get(h.ops, "/metrics").await.text();
    assert!(m.contains("hune_source_refused_total{source=\"prod\",reason=\"memory\"} 1"), "{m}");
    drop(held);
    wait_budget_free(&h).await;
}

// ---- LJ32: the cap of the keys --------------------------------------------------------------------------------

#[tokio::test]
async fn lj32_one_key_above_lookup_max_keys_gives_query_limit_and_no_b() {
    let a = |rec: &Rec| {
        if rec.sql().contains("_four") {
            let rows: Vec<Value> = ["1", "2", "3", "2", "4"].iter().map(|k| json!([k, "1"])).collect();
            ok(rec, &ch(&["user_id", "orders"], &["UInt64", "UInt64"], &rows))
        } else {
            // Three distinct keys, one of them two times.
            let rows: Vec<Value> = ["1", "2", "3", "1"].iter().map(|k| json!([k, "1"])).collect();
            ok(rec, &ch(&["user_id", "orders"], &["UInt64", "UInt64"], &rows))
        }
    };
    let fake = Fake::start(ab(a, answer(ch(&["user_id", "email"], &["UInt64", "String"], &[])))).await;
    let text = doc("cap", vec![owner_panel(1, "_three"), owner_panel(2, "_four")], json!([]));
    let h = start(&fake, vec![text], |c| c.server.lookup_max_keys = 3).await;
    let e = etag(&h, "cap").await;
    let r = post(&h, "cap", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["lookup"]["keys"], 3);
    assert_eq!(b_requests(&fake).len(), 1);
    assert!(b_requests(&fake)[0].sql().contains("IN ('1','2','3')"));
    let r = post(&h, "cap", 2, &body(&e, json!({}))).await;
    assert_eq!(code_and_part(&r), (422, "query_limit".to_owned(), json!("lookup")), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!((err["limit"].as_str(), err["value"].as_u64()), (Some("lookup_max_keys"), Some(3)));
    assert_eq!(b_requests(&fake).len(), 1, "the fake gets no request for B");
    wait_budget_free(&h).await;
}

// ---- LJ33: the time of B --------------------------------------------------------------------------------------

#[tokio::test]
async fn lj33_b_gets_the_remainder_of_max_duration_and_a_remainder_of_0_refuses() {
    let a = |rec: &Rec| {
        let wait = if rec.sql().contains("_slow") { 2200 } else { 1200 };
        let mut steps = vec![Step::Sleep(Duration::from_millis(wait))];
        steps.extend(ok(rec, &a3()));
        steps
    };
    let fake = Fake::start(ab(a, answer(b2()))).await;
    let pdp =
        Pdp::start(
            |q| {
                if q.action == "dashboard.read" { Ans::Yes(vec![("max_duration", json!(3))]) } else { Ans::yes() }
            },
        )
        .await;
    let text = doc("time", vec![owner_panel(1, "_fast"), owner_panel(2, "_slow")], json!([]));
    let h = start_authzen(&fake, &pdp, vec![text], |_| {}).await;
    let e = etag_as(&h, "time").await;
    let path = |p: u32| format!("/api/dashboards/time/panels/{p}/query");
    let r = req(&h, "POST", &path(1), "user:alice", &[JSON], &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(a_requests(&fake)[0].param("max_execution_time").as_deref(), Some("3"));
    // 3 s - 1.2 s = 1.8 s, rounded down: 1 s.
    assert_eq!(b_requests(&fake)[0].param("max_execution_time").as_deref(), Some("1"));
    // 3 s - 2.2 s = 0.8 s, rounded down: 0 s. Nothing goes to S(B).
    let r = req(&h, "POST", &path(2), "user:alice", &[JSON], &body(&e, json!({}))).await;
    assert_eq!(code_and_part(&r), (403, "ceiling_exceeded".to_owned(), json!("lookup")), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!((err["ceiling"].as_str(), err["limit"].as_u64()), (Some("max_duration"), Some(0)));
    assert_eq!(err["action"], "dashboard.read");
    assert_eq!(b_requests(&fake).len(), 1, "the fake gets no request for B");
    wait_budget_free(&h).await;
}

// ---- LJ34: one source -----------------------------------------------------------------------------------------

#[tokio::test]
async fn lj34_a_and_b_on_one_source_with_one_permit_complete() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let one = doc("one", vec![panel(1, &a_sql(A_TABLE), Some(lookup("prod", &b_sql(B_TABLE))))], json!([]));
    let h = start(&fake, vec![one], |c| {
        c.clickhouse[0].limits.max_concurrent = 1;
        c.clickhouse[0].limits.max_concurrent_per_subject = Some(1);
        c.clickhouse[0].limits.queue_wait = Duration::from_secs(2);
    })
    .await;
    let e = etag(&h, "one").await;
    let r = post(&h, "one", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["lookup"]["rows"], 2);
    // 10 requests at the same time: each ends with 200 or 503 source_busy, within the bound of its waits.
    let started = Instant::now();
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (addr, b) = (h.addr, body(&e, json!({})));
        set.spawn(async move { call(addr, "POST", "/api/dashboards/one/panels/1/query", &[JSON], &b).await });
    }
    while let Some(r) = set.join_next().await {
        let r = r.unwrap();
        match r.status {
            200 => assert_eq!(r.json()["lookup"]["keys"], 3),
            503 => assert_eq!(r.code(), "source_busy"),
            other => panic!("{other}: {}", r.text()),
        }
    }
    // Two waits of the admission and two waits of the budget at most, each bounded by `queue_wait`.
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    wait_budget_free(&h).await;
}

// ---- LJ35: the budget -----------------------------------------------------------------------------------------

#[tokio::test]
async fn lj35_the_budget_holds_no_byte_after_a_success_an_error_or_a_close() {
    let a = |rec: &Rec| if rec.sql().contains("_hang_a") { vec![Step::Hang] } else { ok(rec, &a3()) };
    let b = |rec: &Rec| {
        let sql = rec.sql();
        if sql.contains("_hang_b") {
            vec![Step::Hang]
        } else if sql.contains("_dup") {
            ok(rec, &ch(&["user_id", "email"], &["UInt64", "String"], &[json!(["17", "a"]), json!(["17", "b"])]))
        } else {
            ok(rec, &b2())
        }
    };
    let fake = Fake::start(ab(a, b)).await;
    let panels = vec![owner_panel(1, ""), owner_panel(2, "_dup"), owner_panel(3, "_hang_a"), owner_panel(4, "_hang_b")];
    let h = start(&fake, vec![doc("budget", panels, json!([]))], |_| {}).await;
    let e = etag(&h, "budget").await;
    // A success.
    assert_eq!(post(&h, "budget", 1, &body(&e, json!({}))).await.status, 200);
    wait_budget_free(&h).await;
    // An error of the join.
    let r = post(&h, "budget", 2, &body(&e, json!({}))).await;
    assert_eq!(code_and_part(&r), (422, "lookup_invalid".to_owned(), json!("lookup")));
    wait_budget_free(&h).await;
    // A close of the client during A, then during B.
    for (panel, closed, part) in [(3, 1, "shop.orders_hang_a"), (4, 2, "shop.users_hang_b")] {
        let mut c = Client::connect(h.addr).await;
        let b = body(&e, json!({}));
        c.send(&request("POST", &format!("/api/dashboards/budget/panels/{panel}/query"), &[JSON], &b)).await;
        wait_for("the hanging part reaches the fake", || fake.queries().iter().any(|r| r.sql().contains(part))).await;
        drop(c);
        wait_for("the fake sees the close", || fake.closed() == closed).await;
        wait_budget_free(&h).await;
    }
}

// 7.96, 8.8: the hold of A and the memory of B are one reservation of the admission of B. When the budget has no
// room for it, B waits `queue_wait` of S(B), then gives `503 source_busy` with `source` = S(B) and `part` = `lookup`.
#[tokio::test]
async fn lj35_a_small_budget_makes_b_wait_then_source_busy() {
    let a = |rec: &Rec| {
        let mut steps = vec![Step::Sleep(Duration::from_millis(400))];
        steps.extend(ok(rec, &a3()));
        steps
    };
    let fake = Fake::start(ab(a, answer(b2()))).await;
    let h = start(&fake, vec![shop()], |c| {
        for block in &mut c.clickhouse {
            block.limits.max_result_bytes = 1_000_000;
            block.limits.queue_wait = Duration::from_millis(300);
        }
        c.server.max_result_memory_bytes = 3_100_000;
    })
    .await;
    let e = etag(&h, "shop").await;
    let budget = h.state().budget.clone();
    let (addr, b) = (h.addr, body(&e, json!({})));
    let request = tokio::spawn(async move { post_raw(addr, &b).await });
    // A holds 2 × max_result_bytes while it runs. A waiter that wants the whole budget comes first in the queue, so
    // the admission of B waits after it.
    wait_for("A reaches the fake", || a_requests(&fake).len() == 1).await;
    let other = budget.clone();
    let taker = tokio::spawn(async move {
        other.reserve_until(3_100_000, tokio::time::Instant::now() + Duration::from_secs(20)).await
    });
    let r = request.await.unwrap();
    assert_eq!(code_and_part(&r), (503, "source_busy".to_owned(), json!("lookup")), "{}", r.text());
    assert_eq!(r.json()["error"]["source"], "conf");
    assert_eq!(r.header("retry-after"), Some("1"));
    assert!(b_requests(&fake).is_empty());
    let held = taker.await.unwrap().expect("the waiter got the budget");
    assert_eq!(budget.in_use(), 3_100_000);
    drop(held);
    wait_budget_free(&h).await;
}

async fn post_raw(addr: std::net::SocketAddr, b: &[u8]) -> Resp {
    call(addr, "POST", "/api/dashboards/shop/panels/1/query", &[JSON], b).await
}

/// Sets `max_result_bytes` of S(A) and S(B) to `bytes` and the budget `server.max_result_memory_bytes` to `budget`.
fn budget_of(bytes: u64, budget: u64) -> impl FnOnce(&mut Config) {
    move |c| {
        for block in &mut c.clickhouse {
            block.limits.max_result_bytes = bytes;
        }
        c.server.max_result_memory_bytes = budget;
    }
}

// R1 (7.93, 7.96, 8.8): the lookup B takes one reservation, the hold of A and the reservation of B, in the order of
// 8.8. The request never holds budget bytes while it waits. With the budget of C7 (2 × `max_result_bytes`), the
// hold and B never fit together: the answer is `503 source_busy` at once, and a plain query that comes 100 ms later
// gets its frame at once. With 3 × `max_result_bytes`, the lookup runs.
#[tokio::test]
async fn lj35_timing_the_budget_of_c11_refuses_the_lookup_at_once_and_blocks_no_other_query() {
    const MRB: u64 = 1_000_000;
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let tight = doc("tight", vec![owner_panel(1, ""), panel(2, &a_sql(A_TABLE), None)], json!([]));
    // The default `queue_wait` of the tests is 5 s: "at once" is well under it.
    let h = start(&fake, vec![tight.clone()], budget_of(MRB, 2 * MRB)).await;
    let e = etag(&h, "tight").await;
    let started = Instant::now();
    let (addr, b) = (h.addr, body(&e, json!({})));
    let lookup =
        tokio::spawn(async move { call(addr, "POST", "/api/dashboards/tight/panels/1/query", &[JSON], &b).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let plain_started = Instant::now();
    let plain = post(&h, "tight", 2, &body(&e, json!({}))).await;
    let plain_time = plain_started.elapsed();
    let r = lookup.await.unwrap();
    let lookup_time = started.elapsed();
    assert_eq!(code_and_part(&r), (503, "source_busy".to_owned(), json!("lookup")), "{}", r.text());
    assert_eq!(r.json()["error"]["source"], "conf", "the admission of B refuses the reservation");
    assert_eq!(r.header("retry-after"), Some("1"));
    assert!(lookup_time < Duration::from_secs(1), "the lookup waits for nothing: {lookup_time:?}");
    assert_eq!(plain.status, 200, "{}", plain.text());
    assert!(plain_time < Duration::from_secs(1), "the plain query waits for nothing: {plain_time:?}");
    assert!(b_requests(&fake).is_empty(), "nothing goes to S(B)");
    wait_budget_free(&h).await;
    // 3 × `max_result_bytes` and a little room: the hold and B fit, and the lookup gives its frame.
    let h = start(&fake, vec![tight], budget_of(MRB, 3 * MRB + 100_000)).await;
    let r = post(&h, "tight", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["lookup"]["rows"], 2);
    wait_budget_free(&h).await;
}

// R2 (7.93, step 8): the request releases its reservation when the text of the answer exists, before the write. A
// client that never reads a large answer thus holds no byte of the budget. The client has a small receive buffer, so
// the server cannot write the answer of about 8 MB.
#[tokio::test]
async fn lj35_a_client_that_never_reads_holds_no_byte_of_the_budget() {
    let filler = "f".repeat(160);
    let a_rows: Vec<Value> = (0..50_000).map(|i| json!(["17", i.to_string(), filler])).collect();
    let a_body = ch(&["user_id", "orders", "note"], &["UInt64", "UInt64", "String"], &a_rows);
    let b_body = ch(&["user_id", "email"], &["UInt64", "String"], &[json!(["17", "ann@example.org"])]);
    let fake = Fake::start(ab(answer(a_body), answer(b_body))).await;
    let h = start(&fake, vec![shop()], |_| {}).await;
    let e = etag(&h, "shop").await;
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(4096).unwrap();
    let mut stream = socket.connect(h.addr).await.unwrap();
    let request_id = "req-slow-reader";
    let b = body(&e, json!({}));
    let raw = request("POST", "/api/dashboards/shop/panels/1/query", &[JSON, ("X-Request-Id", request_id)], &b);
    tokio::io::AsyncWriteExt::write_all(&mut stream, &raw).await.unwrap();
    // The handler ends: the server writes the line `http.request` before it writes the body.
    let logger = h.logger.clone();
    wait_for("the line http.request", || {
        logger.memory_lines().iter().any(|l| l.contains("\"http.request\"") && l.contains(request_id))
    })
    .await;
    let line = log(&h).into_iter().find(|v| v["event"] == "http.request" && v["request_id"] == request_id).unwrap();
    assert_eq!(line["status"], 200, "{line}");
    let state = h.state();
    let ended = Instant::now();
    while state.budget.in_use() != 0 && ended.elapsed() < Duration::from_secs(1) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(state.budget.in_use(), 0, "the reservation goes back before the write");
    drop(stream);
}

// ---- LJ36: the member `part` ----------------------------------------------------------------------------------

#[tokio::test]
async fn lj36_each_error_has_the_part_of_its_step() {
    let a = |rec: &Rec| {
        if rec.sql().contains("_text") {
            ok(rec, &ch(&["user_id", "orders"], &["String", "UInt64"], &[json!(["x7", "1"])]))
        } else {
            ok(rec, &a3())
        }
    };
    let fake = Fake::start(ab(a, answer(b2()))).await;
    let env = json!([{
        "kind": "custom", "name": "env", "label": null, "hide": "none",
        "options": [{"text": "Production", "value": "prod"}], "multi": false, "include_all": false,
        "all_value": null, "default": ["prod"]
    }]);
    let csv = vec![format!("SELECT user_id, email FROM {B_TABLE}_text"), "WHERE user_id IN (${__keys:csv})".to_owned()];
    let panels = vec![
        // A whose text fails the lexer at run time (a hand-written file passes the load).
        panel(1, &[format!("SELECT 'x FROM {A_TABLE}")], Some(lookup("conf", &b_sql(B_TABLE)))),
        // B whose text fails the lexer: the check of step 2 comes before any source query.
        panel(2, &a_sql(A_TABLE), Some(lookup("conf", &[format!("SELECT 'x FROM {B_TABLE} WHERE u IN ($__keys)")]))),
        // A key that is not a number in `${__keys:csv}`.
        panel(3, &a_sql(&format!("{A_TABLE}_text")), Some(lookup("conf", &csv))),
        // A query with no lookup.
        panel(4, &[format!("SELECT 'x FROM {A_TABLE}")], None),
        owner_panel(5, ""),
    ];
    let h = start(&fake, vec![doc("parts", panels, env)], |_| {}).await;
    let e = etag(&h, "parts").await;
    let plain = || body(&e, json!({"variables": {"env": {"all": false, "values": ["prod"]}}}));
    let r = post(&h, "parts", 1, &plain()).await;
    assert_eq!(code_and_part(&r), (422, "sql_invalid".to_owned(), json!("query")), "{}", r.text());
    let r = post(&h, "parts", 2, &plain()).await;
    assert_eq!(code_and_part(&r), (422, "sql_invalid".to_owned(), json!("lookup")), "{}", r.text());
    assert!(fake.queries().is_empty(), "a fault of the text of B stops the request before A");
    let r = post(&h, "parts", 3, &plain()).await;
    assert_eq!(code_and_part(&r), (422, "variable_value_refused".to_owned(), json!("lookup")), "{}", r.text());
    assert_eq!(r.json()["error"]["variable"], "__keys");
    assert!(b_requests(&fake).is_empty());
    // The errors of the request have no part.
    let r =
        post(&h, "parts", 5, &body(&e, json!({"ref": "Z", "variables": {"env": {"all": false, "values": ["prod"]}}})))
            .await;
    assert_eq!(code_and_part(&r), (404, "not_found".to_owned(), Value::Null));
    let other = "0".repeat(64);
    let r =
        post(&h, "parts", 5, &body(&other, json!({"variables": {"env": {"all": false, "values": ["prod"]}}}))).await;
    assert_eq!(code_and_part(&r), (409, "dashboard_changed".to_owned(), Value::Null));
    let r = post(&h, "parts", 5, &body(&e, json!({"variables": {"nope": {"all": false, "values": []}}}))).await;
    assert_eq!(code_and_part(&r), (400, "bad_request".to_owned(), Value::Null));
    let r = post(&h, "parts", 5, &body(&e, json!({"variables": {"env": {"all": false, "values": ["preprod"]}}}))).await;
    assert_eq!(code_and_part(&r), (422, "variable_value_refused".to_owned(), Value::Null), "{}", r.text());
    // An error of a query with no lookup never has the member.
    let r = post(&h, "parts", 4, &plain()).await;
    assert_eq!(code_and_part(&r), (422, "sql_invalid".to_owned(), Value::Null));
    // The success of the same request.
    assert_eq!(post(&h, "parts", 5, &plain()).await.status, 200);
    wait_budget_free(&h).await;
}

// ---- LJ37: `422 lookup_invalid` -------------------------------------------------------------------------------

/// The frames of A and of B for each case of LJ37, from the number of the case in the text of the query.
fn case_answer(rec: &Rec) -> Vec<Step> {
    let sql = rec.sql();
    let case = sql.split("_c").nth(1).and_then(|t| t.chars().next()).unwrap_or('0');
    let k1 = format!("{MARKER}-1");
    let k2 = format!("{MARKER}-2");
    let mail = format!("{MARKER}@example.org");
    let s = |n: &[&str], t: &[&str], rows: &[Value]| ok(rec, &ch(n, t, rows));
    if !is_b(rec) {
        return match case {
            '1' => s(&["uid", "orders"], &["String", "UInt64"], &[json!([k1, "1"])]),
            '2' => s(&["user_id", "email", "orders"], &["String", "String", "UInt64"], &[json!([k1, mail, "1"])]),
            '5' => s(&["user_id", "orders"], &["Float64", "UInt64"], &[json!([17, "1"]), json!([1.5, "2"])]),
            _ => s(&["user_id", "orders"], &["String", "UInt64"], &[json!([k1, "1"]), json!([k2, "2"])]),
        };
    }
    match case {
        '3' => s(&["id", "email"], &["String", "String"], &[json!([k1, mail])]),
        '4' => s(&["user_id", "mail"], &["String", "String"], &[json!([k1, mail])]),
        '6' => s(&["user_id", "email"], &["DateTime", "String"], &[json!(["1794211200", mail])]),
        '7' => s(&["user_id", "email"], &["String", "String"], &[json!([k1, mail]), json!([k1, mail])]),
        '8' => {
            s(&["user_id", "email"], &["String", "String"], &[json!([k2, mail]), json!([format!("{MARKER}-9"), mail])])
        }
        _ => s(&["user_id", "email"], &["String", "String"], &[json!([k1, mail])]),
    }
}

#[tokio::test]
async fn lj37_each_reason_of_lookup_invalid_with_its_row_and_no_value() {
    let fake = Fake::start(healthy(case_answer)).await;
    let panels: Vec<Value> = (1..=8).map(|n| owner_panel(n, &format!("_c{n}"))).collect();
    let h = start(&fake, vec![doc("reasons", panels, json!([]))], |_| {}).await;
    let e = etag(&h, "reasons").await;
    let want: [(u32, &str, Value, &str); 8] = [
        (1, "no_key_column", Value::Null, "The key of the lookup is not exactly one column of the query."),
        (2, "duplicate_column", Value::Null, "A field of the lookup has the name of a column of the query."),
        (3, "no_match_column", Value::Null, "The match of the lookup is not exactly one column of the lookup result."),
        (4, "no_column", Value::Null, "A field of the lookup is not exactly one column of the lookup result."),
        (5, "bad_key", json!(2), "A key of the query is not a text, an integer text or an integer below 2^53."),
        (
            6,
            "bad_key",
            json!(1),
            "A match value of the lookup is not a text, an integer text or an integer below 2^53.",
        ),
        (7, "duplicate_match", json!(2), "Two rows of the lookup have the same match value."),
        (8, "unknown_match", json!(2), "A row of the lookup has a match value that is not a key of the query."),
    ];
    for (panel, reason, row, message) in want {
        let r = post(&h, "reasons", panel, &body(&e, json!({}))).await;
        assert_eq!(code_and_part(&r), (422, "lookup_invalid".to_owned(), json!("lookup")), "{panel}: {}", r.text());
        let err = &r.json()["error"];
        assert_eq!((err["reason"].as_str(), &err["row"]), (Some(reason), &row), "{panel}");
        assert_eq!((err["message"].as_str(), err["retryable"].as_bool()), (Some(message), Some(false)));
        assert!(!r.text().contains(MARKER) && !r.text().contains("1.5"), "{panel}: {}", r.text());
    }
    // The checks of the columns of A come before B: the cases 1, 2 and 5 send no B.
    let b_cases: Vec<String> = b_requests(&fake).iter().map(|r| r.sql()).collect();
    assert_eq!(b_cases.len(), 5, "{b_cases:?}");
    assert!(b_cases.iter().all(|s| !s.contains("_c1") && !s.contains("_c2") && !s.contains("_c5")));
    wait_budget_free(&h).await;
}

// ---- LJ38: Inspect --------------------------------------------------------------------------------------------

#[tokio::test]
async fn lj38_inspect_gives_both_texts_and_a_refusal_of_s_b_removes_only_the_text_of_b() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let pdp = Pdp::start(|_| Ans::yes()).await;
    let h = start_authzen(&fake, &pdp, vec![shop()], |c| c.server.query_inspect = true).await;
    let e = etag_as(&h, "shop").await;
    let path = "/api/dashboards/shop/panels/1/query";
    let r = req(&h, "POST", path, "user:alice", &[JSON], &body(&e, json!({"ref": "A"}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    let q = fake.queries();
    assert_eq!(j["sql"], q[0].sql().as_str(), "the member sql is the text of A");
    assert_eq!(j["lookup"]["sql"], q[1].sql().as_str(), "lookup.sql is the final text of B");
    // The order of 7.97: the members of the frame, `lookup`, `ref`, then `sql`; `sql` is the last member of `lookup`.
    let text = r.text();
    let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle}: {text}"));
    assert!(at("\"stats\":") < at("\"lookup\":") && at("\"lookup\":") < at("\"ref\":\"A\""));
    assert!(at("\"ref\":\"A\"") < text.rfind("\"sql\":").unwrap());
    let in_lookup = &text[at("\"lookup\":")..at("\"ref\":\"A\"")];
    assert!(in_lookup.find("\"sql\":").unwrap() > in_lookup.find("\"stats\":").unwrap(), "{in_lookup}");
    // `fake-pdp` refuses `source.query` on S(B): only `lookup.sql` leaves the answer.
    pdp.set_rules(
        |q| if q.action == "source.query" && q.short() == "source:conf" { Ans::No(None) } else { Ans::yes() },
    );
    pdp.clear();
    let r = req(&h, "POST", path, "user:alice", &[JSON], &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["sql"], fake.queries()[2].sql().as_str());
    assert!(j["lookup"].get("sql").is_none(), "{}", r.text());
    assert_eq!(j["lookup"]["rows"], 2);
    // The questions of Inspect go in one Access Evaluations request: `dashboard.write` on N(uid) and `source.query`
    // on S(B), with `context.permission_only`.
    let batched: Vec<(String, String)> =
        pdp.asked().iter().filter(|q| q.batch).map(|q| (q.action.clone(), q.short())).collect();
    assert_eq!(
        batched,
        [
            ("dashboard.write".to_owned(), "folder:transit/dashboard:shop".to_owned()),
            ("source.query".to_owned(), "source:conf".to_owned())
        ]
    );
    // A subject without `source.query` on S(A) gets neither text.
    pdp.set_rules(
        |q| if q.action == "source.query" && q.short() == "source:prod" { Ans::No(None) } else { Ans::yes() },
    );
    let r = req(&h, "POST", path, "user:alice", &[JSON], &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.json().get("sql").is_none() && r.json()["lookup"].get("sql").is_none(), "{}", r.text());
    wait_budget_free(&h).await;
}

// ---- LJ39: the logs -------------------------------------------------------------------------------------------

#[tokio::test]
async fn lj39_two_query_run_lines_and_no_key_in_a_log_or_a_metric() {
    let key_a = format!("{MARKER}-key");
    let (ka, kb) = (key_a.clone(), key_a.clone());
    let a = move |rec: &Rec| ok(rec, &ch(&["user_id", "orders"], &["String", "UInt64"], &[json!([ka, "1"])]));
    let b =
        move |rec: &Rec| ok(rec, &ch(&["user_id", "email"], &["String", "String"], &[json!([kb, "x@example.org"])]));
    let fake = Fake::start(ab(a, b)).await;
    let h = start(&fake, vec![shop()], |_| {}).await;
    let e = etag(&h, "shop").await;
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/shop/panels/1/query",
        &[JSON, ("X-Request-Id", "req-lj39")],
        &body(&e, json!({"ref": "A"})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let q = fake.queries();
    assert!(q[1].sql().contains(&key_a), "the key goes to S(B)");
    let lines = runs(&h);
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0]["lookup"].as_bool(), lines[1]["lookup"].as_bool()), (Some(false), Some(true)));
    assert_eq!((lines[0]["source"].as_str(), lines[1]["source"].as_str()), (Some("prod"), Some("conf")));
    assert_eq!(lines[0]["query_id"], q[0].query_id().as_str());
    assert_eq!(lines[1]["query_id"], q[1].query_id().as_str());
    assert_ne!(lines[0]["query_id"], lines[1]["query_id"]);
    assert!(lines.iter().all(|l| l["request_id"] == "req-lj39" && l["ref"] == "A" && l["outcome"] == "ok"));
    // The comment of B: `"lookup": true` after `ref` (8.10).
    let comment = q[1].param("log_comment").unwrap();
    assert!(comment.contains(r#""panel":1,"ref":"A","lookup":true,"request_id""#), "{comment}");
    // A marker key is in no log line and in no label of a metric.
    for line in h.logger.memory_lines() {
        assert!(!line.contains(MARKER), "{line}");
    }
    let metrics = get(h.ops, "/metrics").await.text();
    assert!(!metrics.contains(MARKER));
    assert!(metrics.contains("hune_query_duration_seconds_count{source=\"conf\",status=\"ok\"} 1"), "{metrics}");
    wait_budget_free(&h).await;
}

// V6 (7.95): the counts of B include the columns that `fields` does not name, so they could tell the size of a hidden
// value for a key. The member `lookup` keeps `elapsed_ms` and gives `null` for `read_rows`, `read_bytes` and
// `result_bytes`. The line `query.run` of B keeps its counts: the log is for the operator.
#[tokio::test]
async fn lj39_the_stats_of_the_lookup_give_no_count_of_b() {
    let secret = "s".repeat(4096);
    let b_body = ch(
        &["user_id", "email", "secret"],
        &["UInt64", "String", "String"],
        &[json!(["17", "ann@example.org", secret])],
    );
    let fake = Fake::start(ab(answer(a3()), answer(b_body))).await;
    let h = start(&fake, vec![shop()], |_| {}).await;
    let e = etag(&h, "shop").await;
    let r = post(&h, "shop", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(names(&j), ["user_id", "email", "orders"], "the column `secret` is not in the answer");
    let stats = &j["lookup"]["stats"];
    assert!(stats["elapsed_ms"].is_u64(), "{stats}");
    for name in ["read_rows", "read_bytes", "result_bytes"] {
        assert!(stats[name].is_null(), "{name}: {stats}");
    }
    // The shape of 7.16, in its order.
    let text = r.text();
    let member = &text[text.find("\"lookup\":").expect("the member lookup")..];
    assert!(member.contains(",\"read_rows\":null,\"read_bytes\":null,\"result_bytes\":null}"), "{member}");
    // The stats of A stay the stats of 7.16, and the line of B keeps the count of its bytes.
    assert_eq!((j["stats"]["read_rows"].as_u64(), j["stats"]["result_bytes"].as_u64()), (Some(10), Some(50)));
    let lines = runs(&h);
    assert_eq!((lines[1]["lookup"].as_bool(), lines[1]["bytes"].as_u64()), (Some(true), Some(50)), "{}", lines[1]);
    wait_budget_free(&h).await;
}

// ---- LJ40: the save -------------------------------------------------------------------------------------------

/// The questions of `source.query`, in order.
fn source_questions(pdp: &Pdp) -> Vec<String> {
    pdp.asked().iter().filter(|q| q.action == "source.query").map(|q| q.short()).collect()
}

/// A save of the subject `user:alice` with `If-Match`.
async fn put_as(h: &Harness, uid: &str, if_match: &str, doc: &str) -> Resp {
    let (m, k) = (format!("\"{if_match}\""), key());
    let path = format!("/api/dashboards/{uid}");
    req(h, "PUT", &path, "user:alice", &[JSON, ("If-Match", &m), ("Idempotency-Key", &k)], &put_body(doc, "m")).await
}

#[tokio::test]
async fn lj40_a_create_a_save_and_a_restore_ask_source_query_on_the_source_of_the_lookup() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let pdp = Pdp::start(|_| Ans::yes()).await;
    let h = start_authzen(&fake, &pdp, vec![], |_| {}).await;
    let create = |text: String| post_body("transit", &text);
    // A create asks `source.query` on S(A) and on S(B).
    pdp.clear();
    let r =
        req(&h, "POST", "/api/dashboards", "user:alice", &[JSON, ("Idempotency-Key", &key())], &create(shop())).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(source_questions(&pdp), ["source:prod", "source:conf"]);
    let first = etag_of(&r);
    // A save of a lookup in a hidden item of `extra_queries` asks it too.
    let mut hidden: Value = serde_json::from_str(&shop()).unwrap();
    let data = &mut hidden["sections"][0]["panels"][0]["data"];
    let moved = data["query"].as_object_mut().unwrap().remove("lookup").unwrap();
    data["extra_queries"] = json!([
        {"ref": "B", "source": "prod", "format": "table", "sql": a_sql(A_TABLE), "hide": true, "lookup": moved}
    ]);
    let hidden = serde_json::to_string(&hidden).unwrap();
    pdp.clear();
    let r = put_as(&h, "shop", &first, &hidden).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(source_questions(&pdp), ["source:prod", "source:conf"]);
    let second = etag_of(&r);
    // A subject without the right on S(B) gets 403, and nothing is written.
    pdp.set_rules(
        |q| if q.action == "source.query" && q.short() == "source:conf" { Ans::No(None) } else { Ans::yes() },
    );
    let r = put_as(&h, "shop", &second, &shop()).await;
    assert_eq!((r.status, r.code().as_str()), (403, "forbidden"), "{}", r.text());
    assert_eq!(etag_as(&h, "shop").await, second, "nothing is written");
    let other = doc("shop2", vec![owner_panel(1, "")], json!([]));
    let r =
        req(&h, "POST", "/api/dashboards", "user:alice", &[JSON, ("Idempotency-Key", &key())], &create(other)).await;
    assert_eq!((r.status, r.code().as_str()), (403, "forbidden"), "{}", r.text());
    // A restore of the first version asks the same question.
    pdp.set_rules(|_| Ans::yes());
    let r = put_as(&h, "shop", &second, &doc("shop", vec![panel(1, &a_sql(A_TABLE), None)], json!([]))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let (m, k) = (format!("\"{}\"", etag_of(&r)), key());
    pdp.clear();
    let headers = [JSON, ("If-Match", m.as_str()), ("Idempotency-Key", k.as_str())];
    let r = req(&h, "POST", "/api/dashboards/shop/restore", "user:alice", &headers, br#"{"version": 1}"#).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(source_questions(&pdp), ["source:prod", "source:conf"]);
}

// ---- LJ41: the preview ----------------------------------------------------------------------------------------

fn preview(panel: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "uid": "shop", "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
        "max_data_points": 1200, "dashboard_variables": [], "variables": {}, "panel": panel
    }))
    .unwrap()
}

#[tokio::test]
async fn lj41_a_draft_with_a_lookup_runs_a_and_b_with_the_lower_ceilings() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let rules = |q: &Q| match (q.action.as_str(), q.short().as_str()) {
        ("source.query", "source:prod") => Ans::Yes(vec![("max_rows", json!(5)), ("max_duration", json!(30))]),
        ("source.query", "source:conf") => Ans::Yes(vec![("max_rows", json!(4)), ("max_duration", json!(20))]),
        _ => Ans::yes(),
    };
    let pdp = Pdp::start(rules).await;
    let h = start_authzen(&fake, &pdp, vec![shop()], |_| {}).await;
    pdp.clear();
    let draft = owner_panel(7, "");
    let r = req(&h, "POST", "/api/sources/prod/preview", "user:alice", &[JSON], &preview(draft.clone())).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!((j["lookup"]["keys"].as_u64(), j["lookup"]["rows"].as_u64()), (Some(3), Some(2)));
    assert!(j.get("etag").is_none());
    // The other permission on S(B) goes to the PDP.
    let asked: Vec<(String, String)> = pdp.asked().iter().map(|q| (q.action.clone(), q.short())).collect();
    assert!(asked.contains(&("source.query".to_owned(), "source:conf".to_owned())), "{asked:?}");
    // The lower value of each ceiling over the two answers: max_rows 4 and max_duration 20, for A and for B.
    let (a, b) = (&a_requests(&fake)[0], &b_requests(&fake)[0]);
    assert_eq!(a.param("max_result_rows").as_deref(), Some("4"));
    assert_eq!(a.param("max_execution_time").as_deref(), Some("20"));
    assert_eq!(b.param("max_result_rows").as_deref(), Some("3"), "the count of the keys");
    assert_eq!(b.param("max_execution_time").as_deref(), Some("19"), "20 s minus the time of A, rounded down");
    let comment = b.param("log_comment").unwrap();
    assert!(comment.contains(r#""kind":"preview""#) && comment.contains(r#""panel":7,"lookup":true"#), "{comment}");
    // A subject without `source.query` on S(B): 403 and no query.
    pdp.set_rules(
        |q| if q.action == "source.query" && q.short() == "source:conf" { Ans::No(None) } else { Ans::yes() },
    );
    let before = fake.queries().len();
    let r = req(&h, "POST", "/api/sources/prod/preview", "user:alice", &[JSON], &preview(draft.clone())).await;
    assert_eq!((r.status, r.code().as_str()), (403, "forbidden"), "{}", r.text());
    assert_eq!(fake.queries().len(), before);
    // A draft with a lookup and `extra_queries` still gives 400.
    pdp.set_rules(|_| Ans::yes());
    let mut extra = draft;
    extra["data"]["extra_queries"] = json!([{"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"]}]);
    let r = req(&h, "POST", "/api/sources/prod/preview", "user:alice", &[JSON], &preview(extra)).await;
    assert_eq!((r.status, r.code().as_str()), (400, "bad_request"), "{}", r.text());
    assert_eq!(fake.queries().len(), before);
    wait_budget_free(&h).await;
}

// ---- LJ42 and LJ43: the request -------------------------------------------------------------------------------

#[tokio::test]
async fn lj42_a_request_member_keys_gives_400_and_no_query() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let h = start(&fake, vec![shop()], |_| {}).await;
    let e = etag(&h, "shop").await;
    let r = post(&h, "shop", 1, &body(&e, json!({"variables": {"__keys": {"all": false, "values": ["17"]}}}))).await;
    assert_eq!(code_and_part(&r), (400, "bad_request".to_owned(), Value::Null), "{}", r.text());
    assert!(fake.queries().is_empty());
}

#[tokio::test]
async fn lj43_a_hidden_query_with_a_lookup_gives_400_with_and_without_ref() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let mut p = owner_panel(1, "");
    p["data"]["query"]["hide"] = json!(true);
    p["data"]["extra_queries"] = json!([
        {"ref": "B", "source": "prod", "format": "table", "sql": a_sql(A_TABLE)},
        {"ref": "C", "source": "prod", "format": "table", "sql": a_sql(A_TABLE), "hide": true,
         "lookup": lookup("conf", &b_sql(B_TABLE))}
    ]);
    let h = start(&fake, vec![doc("hidden", vec![p], json!([]))], |_| {}).await;
    let e = etag(&h, "hidden").await;
    for extra in [json!({}), json!({"ref": "A"}), json!({"ref": "C"})] {
        let r = post(&h, "hidden", 1, &body(&e, extra.clone())).await;
        assert_eq!(code_and_part(&r), (400, "bad_request".to_owned(), Value::Null), "{extra}: {}", r.text());
        assert_eq!(r.json()["error"]["message"], "This query is hidden.");
    }
    assert!(fake.queries().is_empty());
}

// ---- LJ44: the close of the client ----------------------------------------------------------------------------

#[tokio::test]
async fn lj44_a_close_during_a_never_sends_b_and_a_close_during_b_closes_b() {
    let a = |rec: &Rec| if rec.sql().contains("_hanga") { vec![Step::Hang] } else { ok(rec, &a3()) };
    let b = |rec: &Rec| if rec.sql().contains("_hangb") { vec![Step::Hang] } else { ok(rec, &b2()) };
    let fake = Fake::start(ab(a, b)).await;
    let panels = vec![owner_panel(1, "_hanga"), owner_panel(2, "_hangb")];
    let h = start(&fake, vec![doc("close", panels, json!([]))], |_| {}).await;
    let e = etag(&h, "close").await;
    // A close during A: B is never sent.
    let mut c = Client::connect(h.addr).await;
    c.send(&request("POST", "/api/dashboards/close/panels/1/query", &[JSON], &body(&e, json!({})))).await;
    wait_for("A reaches the fake", || a_requests(&fake).len() == 1).await;
    drop(c);
    wait_for("the fake sees the close of A", || fake.closed() == 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(b_requests(&fake).is_empty(), "the fake never gets B");
    // A close during B: the connection of B closes within 2 s (8.9).
    let mut c = Client::connect(h.addr).await;
    c.send(&request("POST", "/api/dashboards/close/panels/2/query", &[JSON], &body(&e, json!({})))).await;
    wait_for("B reaches the fake", || b_requests(&fake).len() == 1).await;
    let left = Instant::now();
    drop(c);
    wait_for("the fake sees the close of B", || fake.closed() == 2).await;
    assert!(left.elapsed() < Duration::from_secs(2), "{:?}", left.elapsed());
    // The line of B has the outcome `cancelled` and the status 499.
    wait_for("the line of B", || runs(&h).iter().any(|l| l["lookup"] == true)).await;
    let line = runs(&h).into_iter().find(|l| l["lookup"] == true).unwrap();
    assert_eq!((line["outcome"].as_str(), line["status"].as_u64()), (Some("cancelled"), Some(499)));
    wait_budget_free(&h).await;
}

// ---- LJ45: the size of the output -----------------------------------------------------------------------------

#[tokio::test]
async fn lj45_a_large_output_gives_query_limit_before_the_build() {
    const MIB: u64 = 1 << 20;
    let a_rows: Vec<Value> = (0..1000).map(|_| json!(["7", "1"])).collect();
    let a_body = ch(&["user_id", "orders"], &["UInt64", "UInt64"], &a_rows);
    let b_body = ch(&["user_id", "email"], &["UInt64", "String"], &[json!(["7", "x".repeat(32 * MIB as usize)])]);
    let fake = Fake::start(ab(answer(a_body), answer(b_body))).await;
    let h = start(&fake, vec![shop()], |c| {
        for block in &mut c.clickhouse {
            block.limits.max_result_bytes = 40 * MIB;
        }
    })
    .await;
    let e = etag(&h, "shop").await;
    // The most bytes that the budget holds during the request.
    let budget = h.state().budget.clone();
    let peak = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (watch_budget, watch_peak) = (budget.clone(), peak.clone());
    let watcher = tokio::spawn(async move {
        loop {
            watch_peak.fetch_max(watch_budget.in_use(), std::sync::atomic::Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });
    let r = post(&h, "shop", 1, &body(&e, json!({}))).await;
    watcher.abort();
    assert_eq!(code_and_part(&r), (422, "query_limit".to_owned(), json!("lookup")), "{}", r.text());
    let err = &r.json()["error"];
    assert_eq!((err["limit"].as_str(), err["value"].as_u64()), (Some("max_result_bytes"), Some(40 * MIB)));
    // The budget holds the admission of one part at a time (2 × 40 MiB) and the small hold of A, never the output.
    let peak = peak.load(std::sync::atomic::Ordering::SeqCst);
    assert!(peak <= 80 * MIB + MIB, "{peak}");
    wait_budget_free(&h).await;
}

// ---- LJ46: the rows of B --------------------------------------------------------------------------------------

#[tokio::test]
async fn lj46_b_gets_the_count_of_the_keys_as_max_result_rows() {
    let b = |rec: &Rec| {
        let mut rows = vec![json!(["17", "a"]), json!(["42", "b"]), json!(["1001", "c"])];
        if rec.sql().contains("_more") {
            rows.push(json!(["5", "d"]));
        }
        ok(rec, &ch(&["user_id", "email"], &["UInt64", "String"], &rows))
    };
    let fake = Fake::start(ab(answer(a3()), b)).await;
    let h = start(&fake, vec![doc("rows", vec![owner_panel(1, ""), owner_panel(2, "_more")], json!([]))], |_| {}).await;
    let e = etag(&h, "rows").await;
    let r = post(&h, "rows", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(b_requests(&fake)[0].param("max_result_rows").as_deref(), Some("3"));
    let r = post(&h, "rows", 2, &body(&e, json!({}))).await;
    assert_eq!(code_and_part(&r), (422, "query_limit".to_owned(), json!("lookup")), "{}", r.text());
    assert_eq!(r.json()["error"]["limit"], "max_result_rows");
    wait_budget_free(&h).await;
}

// ---- LJ47: the checks at save through the API -----------------------------------------------------------------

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

#[tokio::test]
async fn lj47_validate_only_gives_the_pointers_of_7_98() {
    let h = Harness::start_with(test_timing(), fill_with(vec![shop()]), |c| {
        with_conf(c);
        c.kafka_sources.push(super::kafka_source::kafka_block("kq", "Kafka"));
    })
    .await;
    let no_keys = vec![format!("SELECT user_id, email FROM {B_TABLE}")];
    let adhoc = vec![
        format!("SELECT user_id, count() AS orders FROM {A_TABLE}"),
        "WHERE $__adhocFilters GROUP BY user_id".to_owned(),
    ];
    let panels = vec![
        panel(1, &a_sql(A_TABLE), Some(lookup("conf", &no_keys))),
        panel(2, &adhoc, Some(lookup("conf", &b_sql(B_TABLE)))),
        panel(3, &a_sql(A_TABLE), Some(lookup("kq", &b_sql(B_TABLE)))),
        panel(4, &a_sql(A_TABLE), Some(lookup("nope", &b_sql(B_TABLE)))),
    ];
    let text = doc("shop", panels, json!([]));
    let r = call(h.addr, "PUT", "/api/dashboards/shop?validate_only=true", &[JSON], &put_body(&text, "")).await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    let got = pointers(&r);
    let base = |i: u32| format!("/sections/0/panels/{i}/data/query");
    for want in [
        (format!("{}/lookup/sql/0", base(0)), "bad_format"),
        (format!("{}/sql/1", base(1)), "not_permitted"),
        (format!("{}/lookup/source", base(2)), "not_permitted"),
        (format!("{}/lookup/source", base(3)), "bad_reference"),
    ] {
        assert!(got.contains(&(want.0.clone(), want.1.to_owned())), "{want:?} not in {got:?}");
    }
    let message = |p: &str| {
        r.json()["error"]["errors"].as_array().unwrap().iter().find(|e| e["pointer"] == p).unwrap()["message"].clone()
    };
    // The save report puts the column of the fault before the sentence of 7.98, as for each fault of a text.
    let m = message(&format!("{}/lookup/sql/0", base(0)));
    assert!(m.as_str().is_some_and(|t| t.ends_with("A lookup query must use $__keys.")), "{m}");
    // The kafka B and the undeclared B get one error each: no other check of their text.
    assert_eq!(got.iter().filter(|(p, _)| p.starts_with(&base(2))).count(), 1, "{got:?}");
    assert_eq!(got.iter().filter(|(p, _)| p.starts_with(&base(3))).count(), 1, "{got:?}");
    // A ninth counted query: `data.query` and 7 items, with one lookup.
    let mut nine = owner_panel(1, "");
    nine["data"]["extra_queries"] = Value::Array(
        (0..7)
            .map(|i| json!({"ref": format!("Q{i}"), "source": "prod", "format": "table", "sql": ["SELECT 1"]}))
            .collect(),
    );
    let r = call(
        h.addr,
        "PUT",
        "/api/dashboards/shop?validate_only=true",
        &[JSON],
        &put_body(&doc("shop", vec![nine], json!([])), ""),
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "invalid_document"), "{}", r.text());
    assert!(pointers(&r).contains(&(format!("{}/lookup", base(0)), "out_of_range".to_owned())), "{:?}", pointers(&r));
    // The valid owner's case passes.
    let r = call(h.addr, "PUT", "/api/dashboards/shop?validate_only=true", &[JSON], &put_body(&shop(), "")).await;
    assert_eq!(r.status, 200, "{}", r.text());
}

// ---- LJ48: a MongoDB B ----------------------------------------------------------------------------------------

#[tokio::test]
async fn lj48_a_mongodb_b_gets_int32_and_int64_keys_and_a_dollar_key_refuses() {
    use hune_source::FakeMongo;
    use hune_source::FakeMongoReply as Reply;
    let id = "accounts48";
    let block = super::mongo_source::mongo_block(id, "Accounts");
    let mongo = FakeMongo::for_config(&block);
    test_connectors::put(id, mongo.connector());
    let a = |rec: &Rec| {
        if rec.sql().contains("_dollar") {
            ok(rec, &ch(&["user_id", "orders"], &["String", "UInt64"], &[json!(["$secret", "1"])]))
        } else {
            ok(
                rec,
                &ch(
                    &["user_id", "orders"],
                    &["UInt64", "UInt64"],
                    &[json!(["17", "1"]), json!(["9007199254740993", "2"])],
                ),
            )
        }
    };
    let fake = Fake::start(ab(a, answer(b2()))).await;
    let mongo_lookup = |format: &str| {
        let text = format!(
            r#"{{"collection":"orders","find":{{"filter":{{"user_id":{{"$in":"${{__keys:{format}}}"}}}},"projection":{{"_id":0,"user_id":1,"email":1}}}}}}"#
        );
        json!({"source": id, "sql": [text], "key": "user_id", "match": "user_id", "fields": ["email"]})
    };
    let panels = vec![
        panel(1, &a_sql(A_TABLE), Some(mongo_lookup("json_number"))),
        panel(2, &a_sql(&format!("{A_TABLE}_dollar")), Some(mongo_lookup("json"))),
    ];
    let h = start(&fake, vec![doc("mongo", panels, json!([]))], |c| c.mongo_sources.push(block.clone())).await;
    for _ in 0..200 {
        if get(h.ops, "/readyz").await.json()["sources"][id] == "up" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    mongo.push_read(Reply::docs(&[
        r#"{"user_id":17,"email":"ann@example.org"}"#,
        r#"{"user_id":{"$numberLong":"9007199254740993"},"email":"big@example.org"}"#,
    ]));
    let e = etag(&h, "mongo").await;
    let r = post(&h, "mongo", 1, &body(&e, json!({}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let j = r.json();
    assert_eq!(j["values"][1], json!(["ann@example.org", "big@example.org"]));
    let requests = mongo.requests();
    assert_eq!(requests.len(), 1);
    let sent = format!("{:?}", requests[0].op);
    assert!(sent.contains("Int32(17)") && sent.contains("Int64(9007199254740993)"), "{sent}");
    // The comment of B has `lookup` after `panel` (8b.11).
    assert_eq!(requests[0].comment.get("lookup"), Some(&hune_core::mongo::MongoValue::Bool(true)));
    // A key `$secret` with the format `json`: PM2 refuses it, and no command goes to the source.
    let r = post(&h, "mongo", 2, &body(&e, json!({}))).await;
    assert_eq!(code_and_part(&r), (422, "variable_value_refused".to_owned(), json!("lookup")), "{}", r.text());
    assert!(!r.text().contains("$secret"), "{}", r.text());
    assert_eq!(mongo.requests().len(), 1);
}

// ---- LJ49: the names ------------------------------------------------------------------------------------------

#[tokio::test]
async fn lj49_the_names_list_a_variable_of_b_and_a_missing_member_gives_400() {
    let fake = Fake::start(ab(answer(a3()), answer(b2()))).await;
    let custom = |name: &str| {
        json!({
            "kind": "custom", "name": name, "label": null, "hide": "none",
            "options": [{"text": "One", "value": "one"}], "multi": false, "include_all": false,
            "all_value": null, "default": ["one"]
        })
    };
    let a = vec![
        format!("SELECT user_id, count() AS orders FROM {A_TABLE}"),
        "WHERE env = ${env:singlequote} GROUP BY user_id".to_owned(),
    ];
    let b = vec![
        format!("SELECT user_id, email FROM {B_TABLE}"),
        "WHERE user_id IN ($__keys) AND team = ${team:singlequote}".to_owned(),
    ];
    let text = doc("names", vec![panel(1, &a, Some(lookup("conf", &b)))], json!([custom("env"), custom("team")]));
    let h = start(&fake, vec![text], |_| {}).await;
    let read = get(h.addr, "/api/dashboards/names").await;
    assert_eq!(read.status, 200);
    assert_eq!(read.json()["names"]["panels"]["1"], json!([["env", "team"]]));
    let e = etag_of(&read);
    let one = json!({"all": false, "values": ["one"]});
    // No member for `team`, a variable that only B names: 400 before any source query.
    let r = post(&h, "names", 1, &body(&e, json!({"variables": {"env": one}}))).await;
    assert_eq!(code_and_part(&r), (400, "bad_request".to_owned(), Value::Null), "{}", r.text());
    assert!(fake.queries().is_empty());
    let r = post(&h, "names", 1, &body(&e, json!({"variables": {"env": one, "team": one}}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(b_requests(&fake)[0].sql().contains("team = 'one'"), "{}", b_requests(&fake)[0].sql());
    wait_budget_free(&h).await;
}

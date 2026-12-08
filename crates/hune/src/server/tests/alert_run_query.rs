// SPDX-License-Identifier: MIT OR Apache-2.0
//! The route `POST /api/alerts/run-query` (30.12a): it runs the one query of a draft with the source of the alert and
//! gives the raw result. The state is a SQLite file, so the tests need no PostgreSQL server. The source and the channel
//! are fake servers on `127.0.0.1`.
//!
//! The tests cover the rights (27.8, 27.12), the body, the bad source, the bound of the rows, the text of the source
//! error (30.12a, 33.18), and the proofs that the route writes nothing: no row of the alert state, no outbox row, no
//! incident, no message and no event of the alert module.

use super::alert_api::grants;
use super::alert_sqlite::{channel, ops_folder, sqlite_alerting};
use super::alerting_pg::{alert_json, cell, fake_cpu, wait_leader};
use super::authzen_pdp::*;
use super::fake_ch::{Fake, Rec, Step, error, healthy, ok};
use super::fake_channels::{FakeHttp, Reply};
use super::harness::*;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

const FOLDER: &str = "ops";
const UID: &str = "cpu-low";
const ROUTE: &str = "/api/alerts/run-query";

/// The folder `ops` with one dashboard and the disabled alert `cpu-low`: a disabled alert has no run, so the state of
/// the alert module stays still in the tests.
fn fill(root: &Path) {
    ops_folder(root);
    std::fs::write(root.join(FOLDER).join(format!("{UID}.alert.json")), alert_json(UID, false, "ops")).unwrap();
}

/// The query of the draft: the member `query` of the body.
fn query() -> Value {
    json!({"ref": "A", "source": "prod", "format": "table", "sql": ["SELECT host, value FROM cpu"],
           "time_from": "now-5m", "min_interval": null, "max_data_points": 1})
}

/// A fake ClickHouse that gives `rows` rows of two columns.
async fn rows_fake(rows: usize) -> Fake {
    Fake::start(healthy(move |rec: &Rec| -> Vec<Step> {
        let mut body = String::from("[\"host\",\"value\"]\n[\"String\",\"Float64\"]\n");
        for i in 0..rows {
            body.push_str(&format!("[\"h{i}\",{i}.5]\n"));
        }
        ok(rec, &body)
    }))
    .await
}

/// A case of the rights matrix: the name, the grants of the PDP and whether the route runs.
type Case = (&'static str, Vec<(&'static str, &'static str)>, bool);

struct Rig {
    h: Harness,
    http: FakeHttp,
}

/// A writable volume with the state in SQLite. With a PDP, the mode is `authzen`.
async fn start(ch: &Fake, pdp: Option<&Pdp>) -> Rig {
    let http = FakeHttp::start(false, Reply::status(201, r#"{"id":"m1","targets":2}"#)).await;
    let url = http.url(false, "");
    let pdp_url = pdp.map(Pdp::url);
    let h = start_with_fake(ch, fill, move |c| {
        sqlite_alerting(c, None, vec![channel("ops", &url)]);
        if let Some(u) = &pdp_url {
            authzen(c, u, Duration::ZERO);
        }
    })
    .await;
    Rig { h, http }
}

async fn post(h: &Harness, token: Option<&str>, body: &Value) -> Resp {
    let text = body.to_string();
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
    if let Some(t) = token {
        headers.push((HEADER, t));
    }
    call(h.addr, "POST", ROUTE, &headers, text.as_bytes()).await
}

/// The bytes of the state file of the alert module and of its write-ahead log. A write to a table changes them.
fn state_bytes(h: &Harness) -> Vec<Vec<u8>> {
    let root = std::fs::canonicalize(h.dir.path()).unwrap();
    [".hune/state.sqlite3", ".hune/state.sqlite3-wal"]
        .iter()
        .map(|f| std::fs::read(root.join(f)).unwrap_or_default())
        .collect()
}

/// The sources of the questions that the PDP got, as pairs (action, resource without the service).
fn asked(pdp: &Pdp) -> Vec<(String, String)> {
    pdp.asked().iter().map(|q| (q.action.clone(), q.short())).collect()
}

/// The 30.12a members of an answer that ran.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_query_of_a_draft_gives_the_raw_result_with_the_members_of_30_12a() {
    let ch = fake_cpu(cell(95.0)).await;
    let rig = start(&ch, None).await;
    let before = ch.queries().len();
    let r = post(&rig.h, None, &json!({"folder": FOLDER, "query": query()})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let a = r.json();
    assert_eq!((a["ref"].as_str(), a["source"].as_str(), a["result"].as_str()), (Some("A"), Some("prod"), Some("ok")));
    assert_eq!((a["row_count"].as_u64(), a["truncated"].as_bool()), (Some(1), Some(false)));
    assert!(a["duration_ms"].is_u64() && a["ran_at"].as_str().unwrap().ends_with('Z'), "{a}");
    assert!(a["code"].is_null() && a["reason"].is_null() && a["source_message"].is_null(), "{a}");
    assert_eq!(a["frame"]["rows"], 1);
    let columns: Vec<(&str, &str)> = a["frame"]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["name"].as_str().unwrap(), c["type"].as_str().unwrap()))
        .collect();
    assert_eq!(columns, [("host", "String"), ("value", "Float64")]);
    assert!(a["frame"].get("etag").is_none(), "{a}");
    assert!(a["limits"]["max_rows"].is_u64() && a["from_ms"].is_u64() && a["to_ms"].is_u64(), "{a}");
    // Exactly one statement ran at the source, with the query of the draft.
    let ran = ch.queries();
    assert_eq!(ran.len(), before + 1, "{ran:?}");
    assert!(ran.last().unwrap().sql().contains("SELECT host, value FROM cpu"), "{}", ran.last().unwrap().sql());
    // A saved alert as the target gives the same answer.
    let r = post(&rig.h, None, &json!({"uid": UID, "query": query()})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["row_count"], 1);
}

/// The route writes nothing and sends nothing (30.12a rule 1): no row in the state file, no event of the alert module,
/// no message at the channel, and the lists of the alert module stay empty.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_route_writes_no_run_no_state_no_outbox_no_incident_and_sends_no_message() {
    let ch = fake_cpu(cell(95.0)).await;
    let rig = start(&ch, None).await;
    let h = &rig.h;
    // The process leads at once: wait for it, so that its start events come before the run of the route.
    wait_leader(h, Duration::from_secs(10)).await;
    let state_before = state_bytes(h);
    assert!(!state_before[0].is_empty(), "the state file exists");
    let events_before = h.events();
    for body in [json!({"folder": FOLDER, "query": query()}), json!({"uid": UID, "query": query()})] {
        let r = post(h, None, &body).await;
        assert_eq!(r.status, 200, "{}", r.text());
    }
    // A run that fails writes nothing too.
    let mut bad = query();
    bad["sql"] = json!(["SELECT host, value FROM cpu WHERE"]);
    let r = post(h, None, &json!({"folder": FOLDER, "query": bad})).await;
    assert!(r.status == 200 || r.status == 422, "{}", r.text());
    // Not one byte of the state file changed: no run record, no series state, no outbox row and no incident.
    assert!(state_bytes(h) == state_before, "the state file of the alert module changed");
    let new: Vec<String> = h.events().into_iter().skip(events_before.len()).collect();
    assert!(
        new.iter().all(|e| !e.starts_with("alert") && !e.starts_with("notification") && !e.starts_with("incident")),
        "{new:?}"
    );
    assert!(rig.http.requests().is_empty(), "a message went to the channel: {:?}", rig.http.requests().len());
    // The lists that read the state stay empty, and the saved alert keeps no status.
    let incidents = get(h.addr, "/api/incidents").await;
    assert_eq!(incidents.json()["items"].as_array().map(Vec::len), Some(0), "{}", incidents.text());
    let sends = get(h.addr, "/api/channels/ops/sends?limit=10").await;
    assert_eq!(sends.json()["items"].as_array().map(Vec::len), Some(0), "{}", sends.text());
    let runs = get(h.addr, &format!("/api/alerts/{UID}/runs?from_ms=0&to_ms=4000000000000&max_points=100")).await;
    assert_eq!(runs.json()["buckets"].as_array().map(Vec::len), Some(0), "{}", runs.text());
    // The proof has teeth: a write that the module does make (a silence) changes the bytes of the file.
    let now = crate::server::handlers::support::now().as_millis();
    let silence = json!({"uid": UID, "start_ms": now, "end_ms": now + 3_600_000, "note": "n"});
    let r = call(
        h.addr,
        "POST",
        "/api/silences",
        &[("Content-Type", "application/json"), ("Idempotency-Key", "0f1e2d3c-4b5a-4968-8776-655443322110")],
        silence.to_string().as_bytes(),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert!(state_bytes(h) != state_before, "a silence must change the state file");
}

/// A bad body gives the same errors as the other routes of the alert module, and no query runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_bad_body_or_a_bad_query_gives_422_and_runs_no_query() {
    let ch = fake_cpu(cell(95.0)).await;
    let rig = start(&ch, None).await;
    let h = &rig.h;
    let sent = ch.queries().len();
    let mut other_source = query();
    other_source["source"] = json!("nope");
    let mut no_sql = query();
    no_sql["sql"] = json!([]);
    let mut instant = query();
    instant["instant"] = json!(true);
    let cases: Vec<(&str, Value, u16, &str, Option<&str>)> = vec![
        // The source of the query is not a source of the configuration.
        (
            "undeclared source",
            json!({"folder": FOLDER, "query": other_source}),
            422,
            "bad_reference",
            Some("/query/source"),
        ),
        ("empty sql", json!({"folder": FOLDER, "query": no_sql}), 422, "out_of_range", Some("/query/sql")),
        (
            "instant on ClickHouse",
            json!({"folder": FOLDER, "query": instant}),
            422,
            "not_permitted",
            Some("/query/instant"),
        ),
        // The body is closed: no `document`, no `expressions`, no other member.
        (
            "document",
            json!({"folder": FOLDER, "document": {}, "query": query()}),
            400,
            "unknown_member",
            Some("/document"),
        ),
        (
            "expressions",
            json!({"folder": FOLDER, "query": query(), "expressions": []}),
            400,
            "unknown_member",
            Some("/expressions"),
        ),
        ("no query", json!({"folder": FOLDER}), 400, "missing_member", Some("/query")),
        ("query is not an object", json!({"folder": FOLDER, "query": 7}), 422, "wrong_type", Some("/query")),
        ("no uid and no folder", json!({"query": query()}), 400, "", None),
        ("uid and folder", json!({"uid": UID, "folder": FOLDER, "query": query()}), 400, "", None),
    ];
    for (name, body, status, code, pointer) in cases {
        let r = post(h, None, &body).await;
        assert_eq!(r.status, status, "{name}: {}", r.text());
        let e = &r.json()["error"];
        if !code.is_empty() {
            let faults = e["errors"].as_array().cloned().unwrap_or_default();
            let found = faults.iter().any(|f| f["code"] == code && pointer.is_none_or(|p| f["pointer"] == p));
            assert!(found || e["code"] == code, "{name}: {}", r.text());
        }
    }
    // An unknown folder and an unknown alert give the refusals of the dry run.
    let r = post(h, None, &json!({"folder": "nope", "query": query()})).await;
    assert_eq!(r.status, 404, "{}", r.text());
    let r = post(h, None, &json!({"uid": "no-such-alert", "query": query()})).await;
    assert_eq!(r.status, 404, "{}", r.text());
    assert_eq!(ch.queries().len(), sent, "a query ran at the source");
}

/// The rows: a result above `MAX_RUN_QUERY_ROWS` gives the first rows, the whole count and `truncated`; the frame
/// serves a table of 50 rows and a chart (30.21).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_answer_holds_the_first_rows_within_the_bound_and_the_count_of_all_rows() {
    let limit = super::super::alerts::limits::MAX_RUN_QUERY_ROWS;
    assert!((50..=5_000).contains(&limit), "the bound serves a table of 50 rows and a chart");
    let ch = rows_fake(limit + 25).await;
    let rig = start(&ch, None).await;
    let r = post(&rig.h, None, &json!({"folder": FOLDER, "query": query()})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let a = r.json();
    assert_eq!(
        (a["row_count"].as_u64(), a["truncated"].as_bool()),
        (Some(limit as u64 + 25), Some(true)),
        "{}",
        a["frame"]["rows"]
    );
    assert_eq!(a["frame"]["rows"].as_u64(), Some(limit as u64));
    let first = a["frame"]["values"][0].as_array().unwrap();
    assert_eq!(
        (first.len(), first[0].as_str(), first[limit - 1].as_str()),
        (limit, Some("h0"), Some(format!("h{}", limit - 1).as_str()))
    );
    assert_eq!(a["frame"]["values"][1].as_array().unwrap().len(), limit);
    // A result of exactly the bound is not truncated, and 50 rows are all there.
    for rows in [50, limit] {
        let ch = rows_fake(rows).await;
        let rig = start(&ch, None).await;
        let a = post(&rig.h, None, &json!({"folder": FOLDER, "query": query()})).await.json();
        assert_eq!(
            (a["row_count"].as_u64(), a["truncated"].as_bool(), a["frame"]["rows"].as_u64()),
            (Some(rows as u64), Some(false), Some(rows as u64))
        );
    }
}

/// A refusal of the source shows the text of the source error in `source_message` of this route only (30.12a, 33.18).
/// The reason stays the text of 24.12, with no text of the source, and the text has a bound.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refusal_of_the_source_gives_its_text_in_source_message_and_the_reason_stays_free_of_it() {
    let long = format!("Syntax error near `{}`", "x".repeat(4_000));
    let text = long.clone();
    let ch = Fake::start(healthy(move |rec: &Rec| error(rec, 400, 62, &text))).await;
    let rig = start(&ch, None).await;
    let r = post(&rig.h, None, &json!({"folder": FOLDER, "query": query()})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let a = r.json();
    assert_eq!((a["result"].as_str(), a["code"].as_str()), (Some("failed"), Some("query_error")), "{a}");
    assert!(a["frame"].is_null() && a["row_count"].is_null() && a["truncated"] == false, "{a}");
    let message = a["source_message"].as_str().unwrap();
    assert!(message.starts_with("Syntax error near `xxx"), "{message}");
    assert!(message.len() <= 1_000, "{} bytes", message.len());
    assert_eq!(a["reason"], "Query A failed: query_error");
    assert!(!a["reason"].as_str().unwrap().contains("Syntax"), "{a}");
    // The text is the first line only: a second line (a stack trace) never shows.
    let multi = Fake::start(healthy(move |rec: &Rec| {
        error(rec, 400, 62, "Unknown identifier `x`\nStack trace:\n0. secret frame")
    }))
    .await;
    let rig2 = start(&multi, None).await;
    let a = post(&rig2.h, None, &json!({"folder": FOLDER, "query": query()})).await.json();
    assert_eq!(a["source_message"], "Unknown identifier `x`", "{a}");
    // The dry run of the same query keeps rule 1 of 24.12: its answer holds no text of the source.
    let dry = call(
        rig2.h.addr,
        "POST",
        "/api/alerts/dry-run",
        &[("Content-Type", "application/json")],
        json!({"folder": FOLDER, "document": serde_json::from_str::<Value>(&alert_json("draft", true, "ops")).unwrap()})
            .to_string()
            .as_bytes(),
    )
    .await;
    assert_eq!(dry.status, 200, "{}", dry.text());
    assert!(!dry.text().contains("Unknown identifier"), "{}", dry.text());
    // No secret and no URL of the channel in the logs.
    for line in rig.h.logger.memory_lines() {
        assert!(!line.contains("portal-key-0001"), "{line}");
    }
}

/// The rights of 27.8 and 27.12: `alert.write` on A(uid) or F(folder) as the use, with `source.query` on the source.
/// Only `alert.read` gives `403`, and so does each right alone. No query runs without both.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_rights_are_alert_write_on_the_target_and_source_query_on_the_source() {
    let ch = fake_cpu(cell(95.0)).await;
    let pdp = Pdp::start(|_| Ans::No(None)).await;
    let rig = start(&ch, Some(&pdp)).await;
    let h = &rig.h;
    let t = token("user:bob");
    let tok = Some(t.as_str());
    let by_folder = json!({"folder": FOLDER, "query": query()});
    let by_uid = json!({"uid": UID, "query": query()});
    let matrix: Vec<Case> = vec![
        ("no right", vec![], false),
        ("alert.read only", vec![("alert.read", "")], false),
        ("source.query only", vec![("source.query", "")], false),
        ("alert.write only", vec![("alert.write", "")], false),
        (
            "alert.write on the folder and source.query on the source",
            vec![("alert.write", "folder:ops"), ("source.query", "source:prod")],
            true,
        ),
        (
            "alert.write on the alert and source.query",
            vec![("alert.write", "folder:ops/alert:cpu-low"), ("source.query", "")],
            true,
        ),
        ("alert.write on another folder", vec![("alert.write", "folder:other"), ("source.query", "")], false),
    ];
    for (name, rights, allowed) in matrix {
        for (kind, body) in [("folder", &by_folder), ("uid", &by_uid)] {
            // The grant on the alert covers the target by uid only.
            let allowed = allowed && !(kind == "folder" && name.contains("on the alert"));
            pdp.set_rules(grants(rights.clone()));
            pdp.clear();
            let sent = ch.queries().len();
            let r = post(h, tok, body).await;
            if allowed {
                assert_eq!(r.status, 200, "{name} {kind}: {}", r.text());
                assert_eq!(ch.queries().len(), sent + 1, "{name} {kind}");
            } else {
                assert_eq!((r.status, r.code()), (403, "forbidden".to_owned()), "{name} {kind}: {}", r.text());
                assert_eq!(r.json()["error"]["action"], "alert.write", "{name} {kind}");
                assert_eq!(ch.queries().len(), sent, "{name} {kind}: a query ran");
            }
            // The route asks no `alert.read` and no `channel.notify`.
            assert!(
                asked(&pdp).iter().all(|(a, _)| a == "alert.write" || a == "source.query"),
                "{name} {kind}: {:?}",
                asked(&pdp)
            );
        }
    }
    // The questions of one call: the use `alert.write` on the node, and `source.query` on the source of the query.
    pdp.set_rules(|_| Ans::yes());
    pdp.clear();
    let r = post(h, tok, &by_uid).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        asked(&pdp),
        [
            ("source.query".to_owned(), "source:prod".to_owned()),
            ("alert.write".to_owned(), "folder:ops/alert:cpu-low".to_owned())
        ]
    );
    // A subject with no token gets 401 before any question.
    pdp.clear();
    let r = post(h, None, &by_uid).await;
    assert_eq!(r.status, 401, "{}", r.text());
    assert!(pdp.asked().is_empty());
}

/// A ceiling of `source.query` applies to the query of the route, as it does to a dry run (27.7).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_ceiling_of_source_query_applies_to_the_query_of_the_route() {
    let ch = rows_fake(30).await;
    let pdp =
        Pdp::start(|q| if q.action == "source.query" { Ans::Yes(vec![("max_rows", json!(10))]) } else { Ans::yes() })
            .await;
    let rig = start(&ch, Some(&pdp)).await;
    let t = token("user:bob");
    let r = post(&rig.h, Some(&t), &json!({"folder": FOLDER, "query": query()})).await;
    // The source gave more rows than the ceiling: the route ends with `403 ceiling_exceeded` and gives no row (30.12a
    // rule 9).
    assert_eq!((r.status, r.code()), (403, "ceiling_exceeded".to_owned()), "{}", r.text());
    let e = r.json()["error"].clone();
    assert_eq!(
        (e["action"].as_str(), e["ceiling"].as_str(), e["limit"].as_u64()),
        (Some("source.query"), Some("max_rows"), Some(10))
    );
    assert!(!r.text().contains("\"h29\""), "{}", r.text());
}

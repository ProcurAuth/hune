// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests of the Prometheus source with the fake client (16.9p, the part with no server). The names start with
//! the case id: `pq01_` (the probe), `pq06_` (the limits), `pq07_` (the deadline), `pq09_` (the link) and `pq11_`
//! (the errors).

use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use hune_core::prom::{InstantPlan, LabelValuesPlan, LabelsPlan, PromPlan, RangePlan};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::config::{PromAuth, PromFlagsCheck, PromHeader, PromSourceConfig};
use crate::prometheus::client::PromErrorClass;
use crate::prometheus::fake::{FakeProm, FakePromReply};
use crate::prometheus::request::{PromKind, PromRequest, PromTemplate};
use crate::prometheus::source::PromSource;
use crate::{
    AnySource, EffectiveLimits, LogComment, PreparedQuery, QueryCtx, QueryKind, QueueWait, ResultMemoryBudget,
    SourceError, SourceKind, SourceState, SubjectId, Uuid,
};

fn config() -> PromSourceConfig {
    PromSourceConfig {
        id: SourceId::parse("metrics").unwrap(),
        label: "Metrics".to_owned(),
        https: false,
        host: "prometheus".to_owned(),
        port: 9090,
        path_prefix: String::new(),
        tls: None,
        auth: PromAuth::None,
        header: None,
        scrape_interval: Duration::from_secs(15),
        flags_check: PromFlagsCheck::Required,
        max_series: 50,
        max_query_size: 16_384,
        limits: crate::SourceLimits {
            connect_timeout: Duration::from_secs(2),
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 1000,
            max_result_bytes: 1 << 20,
            max_concurrent: 4,
            queue_wait: Duration::from_millis(300),
            max_concurrent_per_subject: None,
        },
    }
}

fn healthy() -> FakeProm {
    let f = FakeProm::new();
    f.healthy();
    f
}

fn source_with(cfg: PromSourceConfig, fake: &FakeProm) -> PromSource {
    PromSource::with_fake(cfg, ResultMemoryBudget::new(1 << 30), fake.clone()).unwrap()
}

fn source(fake: &FakeProm) -> PromSource {
    source_with(config(), fake)
}

fn limits() -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(60),
        max_result_rows: 1000,
        max_result_bytes: 1 << 20,
        max_query_size: 16_384,
        rows_from_ceiling: false,
        time_from_ceiling: false,
    }
}

fn ctx() -> QueryCtx {
    QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment::probe(),
        subject: SubjectId::open(),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    }
}

fn range_plan() -> PromPlan {
    PromPlan::Range(RangePlan {
        query: "up".to_owned(),
        start_ms: 1_794_211_200_000,
        end_ms: 1_794_211_260_000,
        step_ms: 15_000,
        marks: false,
    })
}

fn instant_plan() -> PromPlan {
    PromPlan::Instant(InstantPlan { query: "up".to_owned(), time_ms: 1_794_212_000_125, interval_ms: 15_000 })
}

fn query_of(plan: PromPlan) -> PreparedQuery {
    PreparedQuery::PromQuery { plan }
}

async fn run(src: &PromSource, plan: PromPlan) -> Result<Frame, SourceError> {
    src.query(query_of(plan), limits(), ctx()).await
}

fn vector(n: usize) -> String {
    let items: Vec<Value> =
        (0..n).map(|i| json!({"metric": {"i": format!("{i:04}")}, "value": [1_794_212_000, "1"]})).collect();
    json!({"status": "success", "data": {"resultType": "vector", "result": items}}).to_string()
}

fn matrix_one(samples: usize) -> String {
    let values: Vec<Value> = (0..samples).map(|i| json!([1_794_211_200 + i as u64, "1"])).collect();
    json!({"status": "success", "data": {"resultType": "matrix", "result": [{"metric": {"a": "x"}, "values": values}]}})
        .to_string()
}

fn error_body(status_text: &str, error_type: &str, error: &str) -> String {
    json!({"status": status_text, "errorType": error_type, "error": error}).to_string()
}

fn flags(items: &[(&str, &str)]) -> String {
    let mut m = serde_json::Map::new();
    for (k, v) in items {
        m.insert((*k).to_owned(), json!(v));
    }
    json!({"status": "success", "data": m}).to_string()
}

const OFF: [(&str, &str); 4] = [
    ("web.enable-admin-api", "false"),
    ("web.enable-lifecycle", "false"),
    ("web.enable-remote-write-receiver", "false"),
    ("web.enable-otlp-receiver", "false"),
];

// ---- the shape of the source ----

#[test]
fn a_new_source_is_an_unknown_prometheus_source() {
    let s = source(&healthy());
    assert_eq!(s.kind(), SourceKind::Prometheus);
    assert_eq!(s.kind().as_str(), "prometheus");
    assert_eq!(s.state(), SourceState::Unknown);
    assert_eq!(s.label(), "Metrics");
    let any = AnySource::from(s);
    assert_eq!(any.kind(), SourceKind::Prometheus);
    assert_eq!(any.id().as_str(), "metrics");
    assert!(any.last_probe().is_none());
    assert_eq!(any.admission_stats().in_flight, 0);
    assert!(any.take_advice_changes().is_empty());
    assert!(any.take_version_unsupported().is_empty());
    // The real client makes a source too, with no network at the start.
    let real = PromSource::new(config(), ResultMemoryBudget::new(1 << 30)).unwrap();
    assert_eq!(real.state(), SourceState::Unknown);
}

#[test]
fn a_value_out_of_range_is_a_setup_error() {
    type Edit = fn(&mut PromSourceConfig);
    let cases: [(Edit, &str); 10] = [
        (|c| c.host.clear(), "url"),
        (|c| c.port = 0, "url"),
        (|c| c.limits.max_concurrent = 0, "max_concurrent"),
        (|c| c.limits.max_concurrent_per_subject = Some(0), "max_concurrent_per_subject"),
        (|c| c.limits.max_result_rows = 0, "max_result_rows"),
        (|c| c.limits.max_result_bytes = u64::MAX, "max_result_bytes"),
        (|c| c.max_series = 0, "max_series"),
        (|c| c.max_query_size = 0, "max_query_size"),
        (|c| c.limits.max_execution_time = Duration::from_millis(500), "max_execution_time"),
        (|c| c.limits.connect_timeout = Duration::ZERO, "connect_timeout"),
    ];
    for (edit, key) in cases {
        let mut c = config();
        edit(&mut c);
        let e = PromSource::with_fake(c, ResultMemoryBudget::new(1 << 30), healthy()).unwrap_err();
        assert!(e.message().starts_with(key), "{key}: {}", e.message());
    }
}

#[tokio::test]
async fn a_query_of_another_kind_is_refused() {
    let fake = healthy();
    let s = source(&fake);
    let q = PreparedQuery::PostgresSql { sql: "select 1".to_owned() };
    let e = s.query(q, limits(), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_bad_response");
    assert!(fake.seen().is_empty());
}

// ---- pq01: the probe ----

#[tokio::test]
async fn pq01_a_healthy_server_gives_up_with_the_three_checks_in_order() {
    let fake = healthy();
    let s = source(&fake);
    let p = s.probe().await;
    assert_eq!((p.state, p.previous), (SourceState::Up, SourceState::Unknown));
    assert_eq!(p.version.as_deref(), Some("3.16.0"));
    assert_eq!(p.version_supported, None);
    assert_eq!(p.detail, None);
    assert_eq!(s.state(), SourceState::Up);
    assert_eq!(s.last_probe(), Some(p));
    let kinds: Vec<PromKind> = fake.seen().iter().map(|x| x.request.kind()).collect();
    assert_eq!(kinds, [PromKind::BuildInfo, PromKind::Query, PromKind::Flags]);
    // P1: `vector(1)` and no `time`. The deadline of the probe is `connect_timeout` plus 5 s.
    let seen = fake.seen();
    let PromRequest::Query { query, time, .. } = &seen[1].request else { panic!("a query") };
    assert_eq!((query.as_str(), time.is_none()), ("vector(1)", true));
    assert!(seen[0].deadline <= Instant::now() + Duration::from_secs(7));
    assert!(s.take_version_unsupported().is_empty());
}

#[tokio::test]
async fn pq01_the_cap_of_the_probe_answers_does_not_depend_on_max_result_bytes() {
    // The answer of `flags` of a real Prometheus has about 6 KiB: a small key must not break the probe.
    let fake = healthy();
    let mut c = config();
    c.limits.max_result_bytes = 100;
    let s = source_with(c, &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert!(fake.seen().iter().all(|x| x.max_body >= 1 << 20));
}

#[tokio::test]
async fn pq01_flags_check_none_sends_no_flags_request() {
    let fake = healthy();
    let mut c = config();
    c.flags_check = PromFlagsCheck::None;
    let s = source_with(c, &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    assert!(fake.seen_of(PromKind::Flags).is_empty());
    // VictoriaMetrics has no route `flags`, and its version is fixed.
    let fake = FakeProm::new();
    fake.set_default(PromKind::BuildInfo, FakePromReply::json(r#"{"status":"success","data":{"version":"2.24.0"}}"#));
    fake.set_default(
        PromKind::Query,
        FakePromReply::json(
            r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1794212000,"1"]}]},"stats":{"seriesFetched": "0"}}"#,
        ),
    );
    let mut c = config();
    c.flags_check = PromFlagsCheck::None;
    let p = source_with(c, &fake).probe().await;
    assert_eq!((p.state, p.version.as_deref()), (SourceState::Up, Some("2.24.0")));
}

#[tokio::test]
async fn pq01_each_flag_gives_misconfigured_with_its_name() {
    for (i, (name, _)) in OFF.iter().enumerate() {
        let fake = healthy();
        let mut items = OFF.to_vec();
        items[i].1 = "true";
        fake.set_default(PromKind::Flags, FakePromReply::json(flags(&items)));
        let s = source(&fake);
        let p = s.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{name}");
        assert_eq!(p.detail.as_deref(), Some(format!("P2: {name}").as_str()));
        assert_eq!(s.state(), SourceState::Misconfigured);
    }
    // The older names of `enable-feature`.
    for feature in ["remote-write-receiver", "exemplar-storage,otlp-write-receiver"] {
        let fake = healthy();
        let mut items = OFF.to_vec();
        items.push(("enable-feature", feature));
        fake.set_default(PromKind::Flags, FakePromReply::json(flags(&items)));
        let p = source(&fake).probe().await;
        assert_eq!(
            (p.state, p.detail.as_deref()),
            (SourceState::Misconfigured, Some("P2: enable-feature")),
            "{feature}"
        );
    }
    // A missing flag (Prometheus 2.53, Mimir) fails.
    let fake = healthy();
    fake.set_default(PromKind::Flags, FakePromReply::json(flags(&OFF[..3])));
    let p = source(&fake).probe().await;
    assert_eq!(p.detail.as_deref(), Some("P2: web.enable-otlp-receiver"));
}

#[tokio::test]
async fn pq01_the_first_failure_stops_the_later_checks() {
    // P0 fails: P1 and P2 do not run.
    let fake = healthy();
    fake.set_default(PromKind::BuildInfo, FakePromReply::status(404, "404 page not found"));
    let p = source(&fake).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.as_deref().unwrap().starts_with("P0:"));
    assert_eq!(fake.seen().len(), 1);
    // P1 fails: P2 does not run.
    let fake = healthy();
    fake.set_default(
        PromKind::Query,
        FakePromReply::json(
            r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"2"]}]}}"#,
        ),
    );
    let p = source(&fake).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.as_deref().unwrap().starts_with("P1:"));
    assert_eq!(fake.seen().len(), 2);
}

#[tokio::test]
async fn pq01_the_state_follows_the_kind_of_the_failure() {
    let probe_with = |reply: FakePromReply| async move {
        let fake = healthy();
        fake.set_default(PromKind::BuildInfo, reply);
        source(&fake).probe().await
    };
    // A check failed with an answer of the server: misconfigured.
    for status in [301, 302, 401, 403, 404, 405] {
        let p = probe_with(FakePromReply::status(status, "x")).await;
        assert_eq!(p.state, SourceState::Misconfigured, "{status}");
    }
    let p = probe_with(FakePromReply::json("{")).await;
    assert_eq!(p.state, SourceState::Misconfigured);
    let p = probe_with(FakePromReply::raw(200, Some("text/html"), b"<html>")).await;
    assert_eq!(p.state, SourceState::Misconfigured);
    let p = probe_with(FakePromReply::error(
        PromErrorClass::Certificate,
        "The certificate of the source failed the check.",
    ))
    .await;
    assert_eq!(p.state, SourceState::Misconfigured);
    // Another reason: down.
    for status in [500, 502, 503, 504, 429, 408] {
        let p = probe_with(FakePromReply::status(status, "x")).await;
        assert_eq!(p.state, SourceState::Down, "{status}");
    }
    for class in [PromErrorClass::Network, PromErrorClass::Tls, PromErrorClass::Closed] {
        let p = probe_with(FakePromReply::error(class, "The connection failed.")).await;
        assert_eq!(p.state, SourceState::Down, "{class:?}");
    }
    let p = probe_with(FakePromReply::Hang).await;
    assert_eq!(p.state, SourceState::Down, "a probe past its deadline");
}

#[tokio::test]
async fn pq01_a_probe_that_passes_moves_the_state_back_to_up() {
    let fake = healthy();
    fake.set_default(PromKind::BuildInfo, FakePromReply::status(401, "no"));
    let s = source(&fake);
    let mut watch = s.watch_state();
    assert_eq!(s.probe().await.state, SourceState::Misconfigured);
    assert!(watch.has_changed().unwrap());
    assert_eq!(*watch.borrow_and_update(), SourceState::Misconfigured);
    fake.set_default(PromKind::BuildInfo, FakePromReply::json(r#"{"status":"success","data":{"version":"3.16.0"}}"#));
    let p = s.probe().await;
    assert_eq!((p.state, p.previous), (SourceState::Up, SourceState::Misconfigured));
    assert_eq!(*watch.borrow_and_update(), SourceState::Up);
}

#[tokio::test]
async fn pq01_a_query_on_a_misconfigured_source_sends_nothing() {
    let fake = healthy();
    fake.set_default(PromKind::BuildInfo, FakePromReply::status(404, "x"));
    let s = source(&fake);
    s.probe().await;
    let before = fake.seen().len();
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(fake.seen().len(), before);
    // The viewer text names no check and no flag.
    assert!(!e.message().contains("P0"));
}

#[tokio::test]
async fn pq01_a_query_on_an_unknown_source_waits_for_the_first_probe() {
    let fake = healthy();
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(3)));
    let s = source(&fake);
    let f = run(&s, range_plan()).await.unwrap();
    assert_eq!(f.rows, 3);
    assert_eq!(s.state(), SourceState::Up);
    let kinds: Vec<PromKind> = fake.seen().iter().map(|x| x.request.kind()).collect();
    assert_eq!(kinds, [PromKind::BuildInfo, PromKind::Query, PromKind::Flags, PromKind::QueryRange]);
    // The probe took no permit, and it wrote nothing for the query.
    assert_eq!(s.admission_stats().in_flight, 0);
}

#[tokio::test]
async fn pq01_a_slow_first_probe_gives_source_busy_after_queue_wait() {
    let fake = healthy();
    fake.set_default(PromKind::BuildInfo, FakePromReply::Hang);
    let mut c = config();
    c.limits.queue_wait = Duration::from_millis(100);
    let s = source_with(c, &fake);
    let started = Instant::now();
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_busy", 503));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn pq01_a_down_source_still_goes_to_the_server() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.push(PromKind::QueryRange, FakePromReply::error(PromErrorClass::Network, "The connection failed."));
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503));
    assert_eq!(s.state(), SourceState::Down);
    // The next query goes to the server, and a success gives `up` because the last probe passed.
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(1)));
    assert_eq!(run(&s, range_plan()).await.unwrap().rows, 1);
    assert_eq!(s.state(), SourceState::Up);
    // After a probe that failed, a success does not give `up`.
    fake.set_default(PromKind::BuildInfo, FakePromReply::status(503, "x"));
    assert_eq!(s.probe().await.state, SourceState::Down);
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(1)));
    assert_eq!(run(&s, range_plan()).await.unwrap().rows, 1);
    assert_eq!(s.state(), SourceState::Down);
}

// ---- pq01: the gate of the state. Nothing goes to the server until a probe passes (8d.11) ----

/// The answer of `flags` with the admin API on.
fn flags_on() -> FakePromReply {
    let mut items = OFF.to_vec();
    items[0].1 = "true";
    FakePromReply::json(flags(&items))
}

#[tokio::test]
async fn pq01_a_fault_after_a_misconfigured_verdict_keeps_the_queries_away_from_the_server() {
    let fake = healthy();
    fake.set_default(PromKind::Flags, flags_on());
    let s = source(&fake);
    assert_eq!(s.probe().await.state, SourceState::Misconfigured);
    // The next probe meets a reset of the connection at P0: the state is `down`, but no probe passed.
    fake.set_default(PromKind::BuildInfo, FakePromReply::error(PromErrorClass::Network, "The connection failed."));
    assert_eq!(s.probe().await.state, SourceState::Down);
    for plan in [range_plan(), instant_plan()] {
        let e = run(&s, plan).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
        assert!(!e.message().contains("P2"));
    }
    assert!(fake.seen_of(PromKind::QueryRange).is_empty(), "the server got a query");
    assert_eq!(fake.seen_of(PromKind::Query).len(), 1, "only P1 of the first probe");
    // A status 503 of the server at P0 keeps the gate shut too.
    fake.set_default(PromKind::BuildInfo, FakePromReply::status(503, "x"));
    assert_eq!(s.probe().await.state, SourceState::Down);
    assert_eq!(run(&s, range_plan()).await.unwrap_err().code(), "source_misconfigured");
    assert!(fake.seen_of(PromKind::QueryRange).is_empty());
    // Only a probe that passes opens the gate.
    fake.healthy();
    assert_eq!(s.probe().await.state, SourceState::Up);
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(1)));
    assert_eq!(run(&s, range_plan()).await.unwrap().rows, 1);
}

#[tokio::test]
async fn pq01_a_source_whose_probe_never_passed_sends_no_query() {
    let fake = healthy();
    fake.set_default(PromKind::Flags, FakePromReply::status(503, "x"));
    let s = source(&fake);
    // The first query waits for the first probe. The probe stops at P2 with `down`, so the query goes nowhere.
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503));
    assert_eq!(s.state(), SourceState::Down);
    assert_eq!(s.last_probe().unwrap().detail.as_deref(), Some("P2: the source answered with the HTTP status 503"));
    assert!(fake.seen_of(PromKind::QueryRange).is_empty(), "the server got a query");
    // The next probe fails the same way: the queries still go nowhere.
    assert_eq!(s.probe().await.state, SourceState::Down);
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503));
    assert_eq!(fake.seen_of(PromKind::Query).len(), 2, "only P1 of the two probes");
    assert!(fake.seen_of(PromKind::QueryRange).is_empty());
    // A probe that passes opens the gate.
    fake.healthy();
    assert_eq!(s.probe().await.state, SourceState::Up);
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(2)));
    assert_eq!(run(&s, range_plan()).await.unwrap().rows, 2);
}

#[tokio::test]
async fn pq01_a_misconfigured_verdict_during_the_wait_for_a_permit_stops_the_query() {
    let fake = healthy();
    let mut c = config();
    c.limits.max_concurrent = 1;
    c.limits.queue_wait = Duration::from_secs(5);
    let s = source_with(c, &fake);
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The first query holds the only permit for 400 ms. The second one waits for it.
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(1)).after(Duration::from_millis(400)));
    fake.push(PromKind::QueryRange, FakePromReply::json(matrix_one(1)));
    let s1 = s.clone();
    let first = tokio::spawn(async move { run(&s1, range_plan()).await });
    for _ in 0..200 {
        if s.admission_stats().in_flight == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let s2 = s.clone();
    let second = tokio::spawn(async move { run(&s2, range_plan()).await });
    for _ in 0..200 {
        if s.admission_stats().waiting == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert_eq!(s.admission_stats().waiting, 1);
    // A probe finds the admin API on while the second query waits.
    fake.set_default(PromKind::Flags, flags_on());
    assert_eq!(s.probe().await.state, SourceState::Misconfigured);
    let _ = first.await.unwrap();
    let e = second.await.unwrap().unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(fake.seen_of(PromKind::QueryRange).len(), 1, "the server got the second query");
    assert_eq!(s.state(), SourceState::Misconfigured);
}

/// A query that ends after a probe verdict never overwrites it (L1-03). The queries fail with `source_unavailable`
/// on several threads while a probe gives `misconfigured`. A check-then-set of the state can lose the verdict.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn pq01_a_query_result_never_overwrites_a_later_misconfigured_verdict() {
    for round in 0..300 {
        let fake = healthy();
        fake.set_default(PromKind::QueryRange, FakePromReply::error(PromErrorClass::Network, "The connection failed."));
        let mut c = config();
        c.limits.max_concurrent = 64;
        c.limits.queue_wait = Duration::from_secs(5);
        let s = source_with(c, &fake);
        assert_eq!(s.probe().await.state, SourceState::Up);
        let tasks: Vec<_> = (0..8)
            .map(|_| {
                let s = s.clone();
                tokio::spawn(async move {
                    for _ in 0..400 {
                        if run(&s, range_plan()).await.unwrap_err().code() == "source_misconfigured" {
                            break;
                        }
                    }
                })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(1)).await;
        fake.set_default(PromKind::Flags, flags_on());
        assert_eq!(s.probe().await.state, SourceState::Misconfigured);
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(s.state(), SourceState::Misconfigured, "round {round}");
    }
}

// ---- pq06: the limits ----

#[tokio::test]
async fn pq06_the_request_carries_limit_and_timeout() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(1)));
    fake.set_default(PromKind::Query, FakePromReply::json(vector(1)));
    fake.set_default(PromKind::Labels, FakePromReply::json(r#"{"status":"success","data":["a"]}"#));
    fake.set_default(PromKind::LabelValues, FakePromReply::json(r#"{"status":"success","data":["a"]}"#));
    let mut l = limits();
    l.max_execution_time = Duration::from_millis(30_500);
    // `max_series` 50 is below `R` 1000: the limit is 51. The timeout rounds up.
    s.query(query_of(range_plan()), l, ctx()).await.unwrap();
    let seen = fake.seen_of(PromKind::QueryRange);
    let PromRequest::QueryRange { query, start, end, step, timeout_s, limit } = &seen[0].request else { panic!() };
    assert_eq!(query, "up");
    assert_eq!((start.as_str(), end.as_str(), step.as_str()), ("1794211200", "1794211260", "15"));
    assert_eq!((*timeout_s, *limit), (31, 51));
    assert_eq!(seen[0].max_body, 1 << 20);
    // `R` 10 is below `max_series`: the limit is 11. For the names it is `R + 1`.
    let mut l = limits();
    l.max_result_rows = 10;
    s.query(query_of(instant_plan()), l, ctx()).await.unwrap();
    let seen = fake.seen_of(PromKind::Query);
    let PromRequest::Query { time, limit, .. } = &seen.last().unwrap().request else { panic!() };
    assert_eq!((time.as_ref().unwrap().as_str(), *limit), ("1794212000.125", 11));
    let plan = PromPlan::LabelNames(LabelsPlan { start_ms: 1000, end_ms: 2500 });
    s.query(query_of(plan), l, ctx()).await.unwrap();
    let PromRequest::Labels { start, end, limit } = &fake.seen_of(PromKind::Labels)[0].request else { panic!() };
    assert_eq!((start.as_str(), end.as_str(), *limit), ("1", "2.5", 11));
    let plan = PromPlan::LabelValues(LabelValuesPlan {
        label: "job".to_owned(),
        selector: Some("up{a=\"b\"}".to_owned()),
        start_ms: 0,
        end_ms: 1000,
    });
    s.query(query_of(plan), limits(), ctx()).await.unwrap();
    let PromRequest::LabelValues { label, selector, limit, .. } = &fake.seen_of(PromKind::LabelValues)[0].request
    else {
        panic!()
    };
    assert_eq!((label.as_str(), selector.as_deref(), *limit), ("job", Some("up{a=\"b\"}"), 1001));
}

#[tokio::test]
async fn pq06_a_result_of_exactly_r_rows_passes_and_one_more_fails() {
    let fake = healthy();
    let s = source(&fake);
    let mut l = limits();
    l.max_result_rows = 5;
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(5)));
    assert_eq!(s.query(query_of(range_plan()), l, ctx()).await.unwrap().rows, 5);
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(6)));
    let e = s.query(query_of(range_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_limit", 422));
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_result_rows"), Some(5)));
    // With the ceiling, the code is `ceiling_exceeded`.
    l.rows_from_ceiling = true;
    let e = s.query(query_of(range_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("ceiling_exceeded", 403));
    assert_eq!((e.ceiling(), e.ceiling_limit()), (Some("max_rows"), Some(5)));
    // The names: `R + 1` of them.
    l.rows_from_ceiling = false;
    fake.set_default(PromKind::Labels, FakePromReply::json(r#"{"status":"success","data":["a","b","c","d","e","f"]}"#));
    let plan = PromPlan::LabelNames(LabelsPlan { start_ms: 0, end_ms: 1 });
    let e = s.query(query_of(plan), l, ctx()).await.unwrap_err();
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_result_rows"), Some(5)));
}

#[tokio::test]
async fn pq06_max_series_series_pass_and_one_more_fails() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.set_default(PromKind::Query, FakePromReply::json(vector(50)));
    assert_eq!(run(&s, instant_plan()).await.unwrap().rows, 50);
    // The server ignores `limit` (VictoriaMetrics, a version below 3.2): the decoder counts the series.
    fake.set_default(PromKind::Query, FakePromReply::json(vector(51)));
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_limit", 422));
    assert_eq!((e.limit_name(), e.limit_value()), (Some("max_series"), Some(50)));
    // A cut answer with the warning of the server gives the same code: the series check comes first.
    let body = json!({"status": "success", "data": serde_json::from_str::<Value>(&vector(51)).unwrap()["data"],
        "warnings": ["results truncated due to limit"]})
    .to_string();
    fake.set_default(PromKind::Query, FakePromReply::json(body));
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!(e.limit_name(), Some("max_series"));
}

#[tokio::test]
async fn pq06_the_byte_limits() {
    let fake = healthy();
    let mut c = config();
    c.limits.max_result_bytes = 300;
    let s = source_with(c, &fake);
    s.probe().await;
    // An answer above `max_result_bytes`: the client gives `TooLarge`.
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(50)));
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_bytes"), Some(300)));
    // A small answer that makes a frame above the cap: the label repeats on each row.
    let values: Vec<Value> = (0..8).map(|i| json!([1_794_211_200 + i, "1"])).collect();
    let body = json!({"status": "success", "data": {"resultType": "matrix", "result": [
        {"metric": {"a": "x".repeat(40)}, "values": values}]}})
    .to_string();
    assert!(body.len() < 300, "{}", body.len());
    fake.set_default(PromKind::QueryRange, FakePromReply::json(body));
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_bytes"), Some(300)));
}

#[tokio::test]
async fn pq06_a_ceiling_of_zero_gives_an_error_before_any_request() {
    let fake = healthy();
    let s = source(&fake);
    let mut l = limits();
    l.max_result_rows = 0;
    l.rows_from_ceiling = true;
    let e = s.query(query_of(range_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.ceiling(), e.ceiling_limit()), ("ceiling_exceeded", Some("max_rows"), Some(0)));
    let mut l = limits();
    l.max_execution_time = Duration::ZERO;
    l.time_from_ceiling = true;
    let e = s.query(query_of(range_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.ceiling(), e.ceiling_limit()), ("ceiling_exceeded", Some("max_duration"), Some(0)));
    assert!(fake.seen().is_empty(), "no request, no probe");
}

#[tokio::test]
async fn pq06_a_warning_of_the_server_is_a_query_error_with_the_type_warnings() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    let body = r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"+Inf"]}]},"warnings":["PromQL warning: quantile value should be between 0 and 1, got 2 (1:10)\nsecond"]}"#;
    fake.set_default(PromKind::Query, FakePromReply::json(body));
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_error", 422));
    assert_eq!(e.prometheus_error_type(), Some(Some("warnings")));
    assert_eq!(e.message(), "PromQL warning: quantile value should be between 0 and 1, got 2 (1:10)");
    assert!(e.kafka_code().is_none() && e.clickhouse_code().is_none() && e.sqlstate().is_none());
    let names: Vec<&str> = e.members().iter().map(|(k, _)| *k).collect();
    assert_eq!(names, ["source", "prometheus_error_type", "query_id"]);
}

#[tokio::test]
async fn pq06_a_native_histogram_gives_a_query_error_with_a_null_type() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    let body =
        r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"histogram":[1,{"count":"1"}]}]}}"#;
    fake.set_default(PromKind::Query, FakePromReply::json(body));
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!(e.prometheus_error_type(), Some(None));
    assert!(e.message().contains("native histogram"));
    assert_eq!(e.kafka_code(), None);
    let members = e.members();
    assert!(members.iter().any(|(k, m)| *k == "prometheus_error_type" && *m == crate::Member::Null));
}

#[tokio::test]
async fn pq06_the_frame_has_the_query_id_the_interval_and_no_read_counters() {
    let fake = healthy();
    let s = source(&fake);
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(2)));
    let c = ctx();
    let f = s.query(query_of(range_plan()), limits(), c.clone()).await.unwrap();
    assert_eq!(f.query_id, c.query_id.to_string());
    assert_eq!(f.interval_ms, Some(15_000));
    assert_eq!((f.stats.read_rows, f.stats.read_bytes), (None, None));
    assert!(f.stats.result_bytes.is_some());
    assert!(c.queue_wait.get().is_some());
}

// ---- pq07: the deadline ----

#[tokio::test]
async fn pq07_the_client_deadline_is_the_execution_time_plus_five_seconds() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(1)));
    let before = Instant::now();
    s.query(query_of(range_plan()), limits(), ctx()).await.unwrap();
    let after = Instant::now();
    let d = fake.seen_of(PromKind::QueryRange)[0].deadline;
    assert!(d >= before + Duration::from_secs(65) && d <= after + Duration::from_secs(65));
    // A fraction of a second rounds up before the 5 s.
    let mut l = limits();
    l.max_execution_time = Duration::from_millis(1500);
    let before = Instant::now();
    s.query(query_of(range_plan()), l, ctx()).await.unwrap();
    let d = fake.seen_of(PromKind::QueryRange)[1].deadline;
    assert!(d >= before + Duration::from_secs(7) && d < before + Duration::from_secs(8));
}

#[tokio::test]
async fn pq07_a_server_that_does_not_answer_gives_query_timeout_at_the_deadline() {
    let fake = healthy();
    let s = PromSource::with_fake_deadline(
        config(),
        ResultMemoryBudget::new(1 << 30),
        fake.clone(),
        Duration::from_millis(150),
    )
    .unwrap();
    s.probe().await;
    fake.set_default(PromKind::QueryRange, FakePromReply::Hang);
    let started = Instant::now();
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    assert!(started.elapsed() >= Duration::from_millis(140) && started.elapsed() < Duration::from_secs(2));
    assert!(e.source_id().is_some() && e.query_id().is_some());
    // A slow answer past the deadline is the same.
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(1)).after(Duration::from_secs(5)));
    assert_eq!(run(&s, range_plan()).await.unwrap_err().code(), "query_timeout");
    // With the ceiling, the code is `ceiling_exceeded`, with the effective seconds.
    let mut l = limits();
    l.time_from_ceiling = true;
    l.max_execution_time = Duration::from_secs(7);
    let e = s.query(query_of(range_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("ceiling_exceeded", 403));
    assert_eq!((e.ceiling(), e.ceiling_limit()), (Some("max_duration"), Some(7)));
    // The source stays up: a deadline is not a state change.
    assert_eq!(s.state(), SourceState::Up);
}

/// The decode of the answer runs off the async worker, within the deadline of the request. A drop leaves the decode
/// to end on its own, and the permits come back at its end.
#[tokio::test]
async fn pq07_the_decode_of_a_large_answer_stops_at_the_deadline() {
    let fake = healthy();
    let mut c = config();
    c.limits.max_result_bytes = 64 << 20;
    c.max_series = 1;
    let s =
        PromSource::with_fake_deadline(c, ResultMemoryBudget::new(1 << 30), fake.clone(), Duration::from_millis(20))
            .unwrap();
    s.probe().await;
    // About 7 MB of samples: the decode in a debug build takes much more than 20 ms.
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(400_000)));
    let mut l = limits();
    l.max_result_rows = 1_000_000;
    l.max_result_bytes = 64 << 20;
    let e = s.query(query_of(range_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    assert_eq!(s.state(), SourceState::Up, "a deadline is not a state change");
    // The decode ends on its own, and then the permits come back.
    for _ in 0..1000 {
        if s.admission_stats().in_flight == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(s.admission_stats().in_flight, 0);
    assert_eq!(s.admission_stats().memory_in_use, 0);
}

#[tokio::test]
async fn pq07_a_timeout_of_the_server_gives_query_timeout_before_the_deadline() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    let body = error_body("error", "timeout", "query timed out in expression evaluation");
    fake.set_default(PromKind::Query, FakePromReply::status(503, body.clone()));
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    // VictoriaMetrics answers a timeout with the status 422: a query error.
    fake.set_default(
        PromKind::Query,
        FakePromReply::status(422, error_body("error", "422", "the query exceeds the timeout")),
    );
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(Some("422"))));
    // The time ceiling with the status 503.
    let mut l = limits();
    l.time_from_ceiling = true;
    fake.set_default(PromKind::Query, FakePromReply::status(503, body));
    let e = s.query(query_of(instant_plan()), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.ceiling_limit()), ("ceiling_exceeded", Some(60)));
}

#[tokio::test]
async fn pq07_a_dropped_query_gives_its_permits_back() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.set_default(PromKind::QueryRange, FakePromReply::Hang);
    let s2 = s.clone();
    let task = tokio::spawn(async move { run(&s2, range_plan()).await });
    // Wait until the request is in flight.
    for _ in 0..200 {
        if !fake.seen_of(PromKind::QueryRange).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(s.admission_stats().in_flight, 1);
    assert!(s.admission_stats().memory_in_use > 0);
    task.abort();
    let _ = task.await;
    assert_eq!(s.admission_stats().in_flight, 0);
    assert_eq!(s.admission_stats().memory_in_use, 0);
    assert_eq!(s.state(), SourceState::Up, "a dropped query changes no state");
}

// ---- pq09: the link ----

fn template(cfg: &PromSourceConfig) -> PromTemplate {
    PromTemplate::new(cfg).unwrap()
}

fn header_of(req: &http::Request<http_body_util::Full<bytes::Bytes>>, name: &str) -> Option<String> {
    req.headers().get(name).map(|v| v.to_str().unwrap().to_owned())
}

#[test]
fn pq09_basic_authentication_sends_the_base64_of_user_and_password() {
    let mut c = config();
    c.auth = PromAuth::Basic { user: "alice".to_owned(), password: "s3cret".to_owned() };
    let req = template(&c).build(&PromRequest::BuildInfo).unwrap();
    assert_eq!(header_of(&req, "authorization").unwrap(), "Basic YWxpY2U6czNjcmV0");
    assert!(req.headers().get("authorization").unwrap().is_sensitive());
    // UTF-8 (RFC 7617).
    c.auth = PromAuth::Basic { user: "zoë".to_owned(), password: "pä:ss".to_owned() };
    let req = template(&c).build(&PromRequest::BuildInfo).unwrap();
    let text = header_of(&req, "authorization").unwrap();
    assert_eq!(text, format!("Basic {}", crate::kafka::sasl::base64_encode("zoë:pä:ss".as_bytes())));
}

#[test]
fn pq09_bearer_authentication_sends_the_token() {
    let mut c = config();
    c.auth = PromAuth::Bearer { token: "tok.en-1_2~3+/=".to_owned() };
    let req = template(&c).build(&PromRequest::Flags).unwrap();
    assert_eq!(header_of(&req, "authorization").unwrap(), "Bearer tok.en-1_2~3+/=");
    assert!(req.headers().get("authorization").unwrap().is_sensitive());
}

#[test]
fn pq09_the_custom_header_is_sent_and_hidden() {
    let mut c = config();
    c.header = Some(PromHeader { name: "X-Scope-OrgID".to_owned(), value: "tenant-7".to_owned() });
    let t = template(&c);
    let req = t.build(&PromRequest::BuildInfo).unwrap();
    assert_eq!(header_of(&req, "x-scope-orgid").unwrap(), "tenant-7");
    assert!(req.headers().get("x-scope-orgid").unwrap().is_sensitive());
    assert!(!format!("{t:?}").contains("tenant-7"));
    assert!(!format!("{c:?}").contains("tenant-7"));
    c.header = Some(PromHeader { name: "THANOS-TENANT".to_owned(), value: "a".to_owned() });
    let req = template(&c).build(&PromRequest::BuildInfo).unwrap();
    assert_eq!(header_of(&req, "thanos-tenant").unwrap(), "a");
    // A name or a value that HTTP refuses is a setup error, and the message holds no secret.
    c.header = Some(PromHeader { name: "bad name".to_owned(), value: "secret-value".to_owned() });
    assert!(!PromTemplate::new(&c).unwrap_err().message().contains("secret-value"));
    c.header = Some(PromHeader { name: "X-A".to_owned(), value: "secret\nvalue".to_owned() });
    let m = PromTemplate::new(&c).unwrap_err();
    assert!(!m.message().contains("secret"));
}

#[test]
fn pq09_a_request_has_the_headers_of_8d5_and_no_other() {
    let c = config();
    let t = template(&c);
    let get = t.build(&PromRequest::BuildInfo).unwrap();
    assert_eq!(get.method(), http::Method::GET);
    assert_eq!(get.uri().path(), "/api/v1/status/buildinfo");
    let mut names: Vec<&str> = get.headers().keys().map(|k| k.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["accept", "host", "user-agent"]);
    assert_eq!(header_of(&get, "host").unwrap(), "prometheus:9090");
    assert_eq!(header_of(&get, "accept").unwrap(), "application/json");
    assert_eq!(header_of(&get, "user-agent").unwrap(), concat!("hune/", env!("CARGO_PKG_VERSION")));
    let post = t.build(&PromRequest::Query { query: "up".to_owned(), time: None, timeout_s: 5, limit: 2 }).unwrap();
    assert_eq!(post.method(), http::Method::POST);
    let mut names: Vec<&str> = post.headers().keys().map(|k| k.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["accept", "content-length", "content-type", "host", "user-agent"]);
    assert_eq!(header_of(&post, "content-type").unwrap(), "application/x-www-form-urlencoded");
    assert_eq!(header_of(&post, "content-length").unwrap(), "query=up&timeout=5s&limit=2".len().to_string());
    // No `Accept-Encoding`, no cookie, no proxy header.
    for absent in ["accept-encoding", "cookie", "proxy-authorization", "authorization"] {
        assert!(post.headers().get(absent).is_none(), "{absent}");
    }
}

#[test]
fn pq09_the_path_prefix_and_the_host_header() {
    let mut c = config();
    c.path_prefix = "/prometheus".to_owned();
    c.https = true;
    c.port = 443;
    let req = template(&c).build(&PromRequest::BuildInfo).unwrap();
    assert_eq!(req.uri().path(), "/prometheus/api/v1/status/buildinfo");
    assert_eq!(header_of(&req, "host").unwrap(), "prometheus");
}

// ---- pq11: the errors ----

async fn error_of(status: u16, error_type: Option<&str>) -> (SourceError, SourceState) {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    let body = match error_type {
        Some(t) => error_body("error", t, "first line\nsecond line"),
        None => "no json".to_owned(),
    };
    let reply = if error_type.is_some() {
        FakePromReply::status(status, body)
    } else {
        FakePromReply::raw(status, Some("text/plain"), body.as_bytes())
    };
    fake.set_default(PromKind::Query, reply);
    let e = run(&s, instant_plan()).await.unwrap_err();
    (e, s.state())
}

#[tokio::test]
async fn pq11_the_status_classes_of_8d8() {
    // 400, 406 and 422 with a JSON body: a query error with the type and the first line.
    for (status, t) in [(400, "bad_data"), (422, "execution"), (406, "not_acceptable"), (422, "cost_limit")] {
        let (e, state) = error_of(status, Some(t)).await;
        assert_eq!((e.code(), e.http_status()), ("query_error", 422), "{status}");
        assert_eq!(e.prometheus_error_type(), Some(Some(t)));
        assert_eq!(e.message(), "first line");
        assert!(e.query_id().is_some() && e.source_id().is_some());
        assert_eq!(state, SourceState::Up, "a query error changes no state");
    }
    // An error type outside the grammar is `null`.
    let (e, _) = error_of(400, Some("Bad-Type")).await;
    assert_eq!(e.prometheus_error_type(), Some(None));
    // 413, 414 and 431: a proxy refuses a long request: no state change.
    for status in [413, 414, 431] {
        for body in [None, Some("x")] {
            let (e, state) = error_of(status, body).await;
            assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(None)), "{status}");
            assert_eq!(state, SourceState::Up);
        }
    }
    // 401, 404 and a redirect: misconfigured, and the state follows.
    for status in [401, 404, 301, 302, 307] {
        let (e, state) = error_of(status, None).await;
        assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502), "{status}");
        assert_eq!(state, SourceState::Misconfigured, "{status}");
    }
    // 403: access denied, no state change.
    let (e, state) = error_of(403, Some("forbidden")).await;
    assert_eq!((e.code(), e.http_status()), ("source_access_denied", 502));
    assert!(e.query_id().is_some());
    assert_eq!(state, SourceState::Up);
    // 500, 502, 503 and 504, with a JSON body or none: unavailable, and the state is `down`.
    for status in [500, 502, 503, 504] {
        for t in [None, Some("internal"), Some("unavailable"), Some("execution")] {
            let (e, state) = error_of(status, t).await;
            assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503), "{status} {t:?}");
            assert_eq!(state, SourceState::Down);
        }
    }
    // 429: unavailable, and no state change.
    let (e, state) = error_of(429, None).await;
    assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503));
    assert_eq!(state, SourceState::Up);
    // Another status, and a 400 with no JSON body: a bad response.
    for status in [400, 405, 409, 418, 204, 206] {
        let (e, state) = error_of(status, None).await;
        assert_eq!((e.code(), e.http_status()), ("source_bad_response", 502), "{status}");
        assert!(e.query_id().is_some());
        assert_eq!(state, SourceState::Up);
    }
    // 499 with `canceled`: the client left.
    let (e, _) = error_of(499, Some("canceled")).await;
    assert_eq!(e, SourceError::Cancelled);
}

#[tokio::test]
async fn pq11_a_redirect_gives_misconfigured_and_no_second_request() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    let mut redirect =
        crate::prometheus::PromError::new(PromErrorClass::Redirect, "The source answered with a redirect.");
    redirect.status = Some(302);
    fake.push(PromKind::QueryRange, FakePromReply::Error(redirect));
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(fake.seen_of(PromKind::QueryRange).len(), 1);
    assert_eq!(s.state(), SourceState::Misconfigured);
    // Hune sends nothing to the server until a probe succeeds.
    let n = fake.seen().len();
    assert_eq!(run(&s, range_plan()).await.unwrap_err().code(), "source_misconfigured");
    assert_eq!(fake.seen().len(), n);
}

/// The text of `rustls` for a name check holds the configured name and the names of the certificate. A man in the
/// middle chooses the certificate, so the viewer, the probe and the log get a fixed text (L1-06).
const CERT_TEXT: &str = "The certificate of the source failed the check: invalid peer certificate: certificate not \
                         valid for name \"prometheus\"; certificate is only valid for DnsName(\"evil.example\").";

#[tokio::test]
async fn pq11_a_tls_failure_gives_a_fixed_text_to_the_viewer() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.set_default(
        PromKind::QueryRange,
        FakePromReply::error(PromErrorClass::Tls, "The TLS handshake with the source failed: General(\"evil text\")."),
    );
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503));
    assert_eq!(e.message(), "The TLS link to the source failed.");
}

#[tokio::test]
async fn pq11_a_certificate_error_gives_a_fixed_text_with_no_name() {
    let no_name = |text: &str| !text.contains("evil") && !text.contains("prometheus") && !text.contains("DnsName");
    // A query.
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.set_default(PromKind::QueryRange, FakePromReply::error(PromErrorClass::Certificate, CERT_TEXT));
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(e.message(), "The certificate of the source failed the check.");
    let p = s.last_probe().unwrap();
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(no_name(p.detail.as_deref().unwrap()), "{p:?}");
    // A probe, at each check.
    for kind in [PromKind::BuildInfo, PromKind::Query, PromKind::Flags] {
        let fake = healthy();
        fake.set_default(kind, FakePromReply::error(PromErrorClass::Certificate, CERT_TEXT));
        let p = source(&fake).probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{kind:?}");
        let detail = p.detail.unwrap();
        assert!(detail.ends_with(": the certificate of the source failed the check"), "{detail}");
        assert!(no_name(&detail), "{detail}");
    }
}

#[tokio::test]
async fn pq11_a_status_403_gives_a_fixed_text_with_no_text_of_the_server() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    for reply in [
        FakePromReply::status(403, error_body("error", "forbidden", "tenant evil-corp: see https://evil.example/")),
        FakePromReply::raw(403, Some("text/plain"), b"evil proxy text"),
    ] {
        fake.set_default(PromKind::Query, reply);
        let e = run(&s, instant_plan()).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_access_denied", 502));
        assert_eq!(e.message(), "The source refused the query with the HTTP status 403.");
        assert_eq!(s.state(), SourceState::Up);
    }
}

#[tokio::test]
async fn pq11_the_failures_of_the_client() {
    let cases = [
        (PromErrorClass::Network, "source_unavailable", SourceState::Down),
        (PromErrorClass::Tls, "source_unavailable", SourceState::Down),
        (PromErrorClass::Closed, "source_unavailable", SourceState::Down),
        (PromErrorClass::Certificate, "source_misconfigured", SourceState::Misconfigured),
        (PromErrorClass::Timeout, "query_timeout", SourceState::Up),
        (PromErrorClass::TooLarge, "query_limit", SourceState::Up),
        (PromErrorClass::Encoding, "source_bad_response", SourceState::Up),
        (PromErrorClass::Request, "internal_error", SourceState::Up),
    ];
    for (class, code, state) in cases {
        let fake = healthy();
        let s = source(&fake);
        s.probe().await;
        fake.set_default(PromKind::Query, FakePromReply::error(class, "A failure of the client."));
        let e = run(&s, instant_plan()).await.unwrap_err();
        assert_eq!(e.code(), code, "{class:?}");
        assert_eq!(s.state(), state, "{class:?}");
    }
}

#[tokio::test]
async fn pq11_a_server_that_comes_back_gives_up_after_the_next_probe() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    fake.push(
        PromKind::Query,
        FakePromReply::error(PromErrorClass::Network, "The connection to the source failed: connection refused."),
    );
    assert_eq!(run(&s, instant_plan()).await.unwrap_err().code(), "source_unavailable");
    assert_eq!(s.state(), SourceState::Down);
    // The server restarts: the probe passes.
    let p = s.probe().await;
    assert_eq!((p.state, p.previous), (SourceState::Up, SourceState::Down));
}

#[tokio::test]
async fn pq11_a_text_that_is_not_json_or_not_the_right_shape_is_a_bad_response() {
    let fake = healthy();
    let s = source(&fake);
    s.probe().await;
    for reply in [
        FakePromReply::raw(200, Some("text/html"), b"<html>"),
        FakePromReply::raw(200, None, b"{}"),
        FakePromReply::json("not json"),
        FakePromReply::json(
            r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"abc"]}]}}"#,
        ),
    ] {
        fake.set_default(PromKind::Query, reply);
        let e = run(&s, instant_plan()).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_bad_response", 502));
        assert!(e.message().is_ascii());
    }
    // A text that is not UTF-8: a query error with a null type.
    fake.set_default(
        PromKind::Query,
        FakePromReply::raw(200, Some("application/json"), b"{\"status\":\"success\",\"data\":\"\xff\"}"),
    );
    let e = run(&s, instant_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(None)));
    assert_eq!(s.state(), SourceState::Up);
}

#[tokio::test]
async fn pq11_the_two_requests_of_one_source_run_at_once_up_to_max_concurrent() {
    let fake = healthy();
    let mut c = config();
    c.limits.max_concurrent = 1;
    c.limits.queue_wait = Duration::from_millis(100);
    let s = source_with(c, &fake);
    s.probe().await;
    fake.set_default(PromKind::QueryRange, FakePromReply::json(matrix_one(1)).after(Duration::from_millis(400)));
    let s2 = s.clone();
    let first = tokio::spawn(async move { run(&s2, range_plan()).await });
    for _ in 0..100 {
        if s.admission_stats().in_flight == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let e = run(&s, range_plan()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_busy", 503));
    assert!(first.await.unwrap().is_ok());
}

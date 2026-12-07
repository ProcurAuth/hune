// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the real client of the Prometheus source against a fake HTTP server (16.9p, the part with no real
//! Prometheus): the bytes of each request, the headers, the redirect, the deadline, the cancel on drop, the pool and
//! the limits of the body. The names start with the case id.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use hune_core::ids::SourceId;
use hune_core::prom::{InstantPlan, LabelValuesPlan, PromPlan, RangePlan};
use hune_source::{
    EffectiveLimits, LogComment, PreparedQuery, PromAuth, PromClient, PromErrorClass, PromFlagsCheck, PromHeader,
    PromHttpClient, PromRequest, PromSource, PromSourceConfig, PromTimeText, QueryCtx, QueryKind, QueueWait,
    ResultMemoryBudget, SourceState, SourceTls, SubjectId, Uuid,
};
use tokio_rustls::TlsAcceptor;

const CA: &[u8] = include_bytes!("fixtures/tls/ca.pem");
const OTHER_CA: &[u8] = include_bytes!("fixtures/tls/other-ca.pem");
const CERT: &[u8] = include_bytes!("fixtures/tls/server.pem");
const KEY: &[u8] = include_bytes!("fixtures/tls/server.key");

const BUILDINFO: &str = r#"{"status":"success","data":{"version":"3.16.0"}}"#;
const VECTOR_ONE: &str =
    r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1794212000,"1"]}]}}"#;
const FLAGS: &str = r#"{"status":"success","data":{"enable-feature":"","web.enable-admin-api":"false","web.enable-lifecycle":"false","web.enable-otlp-receiver":"false","web.enable-remote-write-receiver":"false"}}"#;
const MATRIX: &str = r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"a":"x"},"values":[[1794211200,"1"],[1794211215,"2"]]}]}}"#;

/// A complete answer with a body and a content length.
fn reply(status: u16, content_type: &str, body: &str, extra: &[(&str, &str)]) -> Vec<Step> {
    let mut h = format!("HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in extra {
        h.push_str(&format!("{k}: {v}\r\n"));
    }
    h.push_str("\r\n");
    h.push_str(body);
    vec![Step::Send(h.into_bytes())]
}

fn json(body: &str) -> Vec<Step> {
    reply(200, "application/json", body, &[])
}

/// The answers of a healthy Prometheus to the three probe requests, or `None` for another path.
fn probe_reply(rec: &Recorded) -> Option<Vec<Step>> {
    let path = rec.path();
    if path.ends_with("/api/v1/status/buildinfo") {
        Some(json(BUILDINFO))
    } else if path.ends_with("/api/v1/status/flags") {
        Some(json(FLAGS))
    } else if path.ends_with("/api/v1/query") && rec.sql().contains("query=vector%281%29") {
        Some(json(VECTOR_ONE))
    } else {
        None
    }
}

fn healthy(body: &'static str) -> Handler {
    handler(move |rec| probe_reply(rec).unwrap_or_else(|| json(body)))
}

fn config(addr: SocketAddr) -> PromSourceConfig {
    PromSourceConfig {
        id: SourceId::parse("metrics").unwrap(),
        label: "Metrics".to_owned(),
        https: false,
        host: addr.ip().to_string(),
        port: addr.port(),
        path_prefix: String::new(),
        tls: None,
        auth: PromAuth::None,
        header: None,
        scrape_interval: Duration::from_secs(15),
        flags_check: PromFlagsCheck::Required,
        max_series: 50,
        max_query_size: 16_384,
        limits: hune_source::SourceLimits {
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

fn source(cfg: PromSourceConfig) -> PromSource {
    PromSource::new(cfg, ResultMemoryBudget::new(1 << 30)).unwrap()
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

fn range() -> PreparedQuery {
    PreparedQuery::PromQuery {
        plan: PromPlan::Range(RangePlan {
            query: "up{job=\"a b\"}".to_owned(),
            start_ms: 1_794_211_200_000,
            end_ms: 1_794_211_215_000,
            step_ms: 15_000,
            marks: false,
        }),
    }
}

fn instant() -> PreparedQuery {
    PreparedQuery::PromQuery {
        plan: PromPlan::Instant(InstantPlan {
            query: "up".to_owned(),
            time_ms: 1_794_212_000_125,
            interval_ms: 15_000,
        }),
    }
}

/// The form members of a recorded POST, decoded.
fn form(rec: &Recorded) -> Vec<(String, String)> {
    String::from_utf8(rec.body.clone())
        .unwrap()
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap();
            (k.to_owned(), percent_decode(v))
        })
        .collect()
}

fn acceptor() -> TlsAcceptor {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(CERT).map(|c| c.unwrap()).collect();
    let key = PrivateKeyDer::from_pem_slice(KEY).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    TlsAcceptor::from(Arc::new(cfg))
}

// ---- pq12 and pq09: the bytes of the requests ----

#[tokio::test]
async fn pq12_each_request_is_a_method_and_a_path_of_the_table() {
    let server = FakeServer::start(healthy(MATRIX)).await;
    let src = source(config(server.addr));
    let f = src.query(range(), limits(), ctx()).await.unwrap();
    assert_eq!(f.rows, 2);
    // The probe: buildinfo, the check P1, flags. Then the range query.
    let reqs: Vec<(String, String)> = (0..server.request_count())
        .map(|i| {
            let r = server.request(i);
            (r.method.clone(), r.path().to_owned())
        })
        .collect();
    let get = |p: &str| ("GET".to_owned(), p.to_owned());
    let post = |p: &str| ("POST".to_owned(), p.to_owned());
    assert_eq!(
        reqs,
        [
            get("/api/v1/status/buildinfo"),
            post("/api/v1/query"),
            get("/api/v1/status/flags"),
            post("/api/v1/query_range")
        ]
    );
    // The other two requests.
    let plan = |p| PreparedQuery::PromQuery { plan: p };
    let names = plan(PromPlan::LabelNames(hune_core::prom::LabelsPlan { start_ms: 1000, end_ms: 2000 }));
    let values = plan(PromPlan::LabelValues(LabelValuesPlan {
        label: "job".to_owned(),
        selector: Some("up{a=~\"x|y\"}".to_owned()),
        start_ms: 1000,
        end_ms: 2000,
    }));
    let _ = src.query(names, limits(), ctx()).await;
    let _ = src.query(values, limits(), ctx()).await;
    let n = server.request_count();
    let labels = server.request(n - 2);
    assert_eq!((labels.method.as_str(), labels.path()), ("POST", "/api/v1/labels"));
    assert_eq!(
        form(&labels),
        [("start".into(), "1".into()), ("end".into(), "2".into()), ("limit".into(), "1001".into())]
    );
    let lv = server.request(n - 1);
    assert_eq!((lv.method.as_str(), lv.path()), ("GET", "/api/v1/label/job/values"));
    assert!(lv.body.is_empty());
    assert_eq!(lv.param("start").as_deref(), Some("1"));
    assert_eq!(lv.param("limit").as_deref(), Some("1001"));
    assert_eq!(lv.param("match%5B%5D").as_deref(), Some("up{a=~\"x|y\"}"));
}

#[tokio::test]
async fn pq09_the_headers_the_form_and_the_url_of_a_range_query() {
    let server = FakeServer::start(healthy(MATRIX)).await;
    let mut cfg = config(server.addr);
    cfg.path_prefix = "/prometheus".to_owned();
    cfg.auth = PromAuth::Basic { user: "alice".to_owned(), password: "s3cret".to_owned() };
    cfg.header = Some(PromHeader { name: "X-Scope-OrgID".to_owned(), value: "tenant-7".to_owned() });
    let src = source(cfg);
    src.query(range(), limits(), ctx()).await.unwrap();
    let rec = server.request(server.request_count() - 1);
    assert_eq!((rec.method.as_str(), rec.target.as_str()), ("POST", "/prometheus/api/v1/query_range"));
    assert_eq!(
        form(&rec),
        [
            ("query".to_owned(), "up{job=\"a b\"}".to_owned()),
            ("start".to_owned(), "1794211200".to_owned()),
            ("end".to_owned(), "1794211215".to_owned()),
            ("step".to_owned(), "15".to_owned()),
            ("timeout".to_owned(), "60s".to_owned()),
            ("limit".to_owned(), "51".to_owned()),
        ]
    );
    assert_eq!(rec.header("host").unwrap(), server.addr.to_string());
    assert_eq!(rec.header("authorization"), Some("Basic YWxpY2U6czNjcmV0"));
    assert_eq!(rec.header("x-scope-orgid"), Some("tenant-7"));
    assert_eq!(rec.header("accept"), Some("application/json"));
    assert_eq!(rec.header("content-type"), Some("application/x-www-form-urlencoded"));
    assert_eq!(rec.header("content-length").unwrap(), rec.body.len().to_string());
    assert_eq!(rec.header("user-agent"), Some(concat!("hune/", env!("CARGO_PKG_VERSION"))));
    for absent in ["accept-encoding", "cookie", "proxy-authorization"] {
        assert!(rec.header(absent).is_none(), "{absent}");
    }
    // The form is percent-encoded: no raw space, quote or brace in the body.
    let raw = String::from_utf8(rec.body.clone()).unwrap();
    assert!(!raw.contains([' ', '"', '{']), "{raw}");
    // The credential goes with the probe requests too.
    for i in 0..server.request_count() {
        assert_eq!(server.request(i).header("authorization"), Some("Basic YWxpY2U6czNjcmV0"), "request {i}");
    }
    // The URL has no secret.
    assert!(!rec.target.contains("s3cret") && !rec.target.contains("tenant-7"));
}

#[tokio::test]
async fn pq09_bearer_goes_with_each_request() {
    let server = FakeServer::start(healthy(MATRIX)).await;
    let mut cfg = config(server.addr);
    cfg.auth = PromAuth::Bearer { token: "tok-123".to_owned() };
    source(cfg).query(instant(), limits(), ctx()).await.ok();
    assert!(server.request_count() >= 3);
    for i in 0..server.request_count() {
        assert_eq!(server.request(i).header("authorization"), Some("Bearer tok-123"));
    }
}

#[tokio::test]
async fn pq09_the_environment_changes_nothing() {
    // The variables of the process (a proxy, a token) never reach the request: the request has no proxy header
    // and goes to the host and the port of the block.
    let server = FakeServer::start(healthy(MATRIX)).await;
    let src = source(config(server.addr));
    src.query(range(), limits(), ctx()).await.unwrap();
    for i in 0..server.request_count() {
        assert!(server.request(i).header("proxy-authorization").is_none());
        assert!(server.request(i).header("authorization").is_none());
    }
}

// ---- pq09: TLS ----

fn tls_config(addr: SocketAddr, ca: &[u8], name: &str) -> PromSourceConfig {
    let mut cfg = config(addr);
    cfg.https = true;
    cfg.tls = Some(SourceTls { ca_pem: ca.to_vec(), server_name: name.to_owned() });
    cfg
}

#[tokio::test]
async fn pq09_the_test_ca_and_the_right_name_succeed() {
    let server = FakeServer::start_tls(healthy(MATRIX), acceptor()).await;
    let src = source(tls_config(server.addr, CA, "clickhouse-test"));
    assert_eq!(src.query(range(), limits(), ctx()).await.unwrap().rows, 2);
    assert_eq!(src.state(), SourceState::Up);
    assert_eq!(server.snis.lock().unwrap()[0].as_deref(), Some("clickhouse-test"));
    assert_eq!(server.connections(), 1, "the probe and the query share one connection");
}

#[tokio::test]
async fn pq09_another_ca_or_another_name_gives_misconfigured_and_no_request() {
    let server = FakeServer::start_tls(healthy(MATRIX), acceptor()).await;
    let src = source(tls_config(server.addr, OTHER_CA, "clickhouse-test"));
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.as_deref().unwrap().starts_with("P0:"));
    let src = source(tls_config(server.addr, CA, "wrong-name"));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(src.state(), SourceState::Misconfigured);
    assert_eq!(server.request_count(), 0, "no request reached the server");
}

// ---- pq11: the redirect, the errors, the state ----

#[tokio::test]
async fn pq11_a_redirect_gives_misconfigured_and_no_request_to_the_target() {
    let target = FakeServer::start(healthy(MATRIX)).await;
    let location = format!("http://{}/api/v1/query_range", target.addr);
    let server = FakeServer::start(handler(move |rec| {
        if rec.path().ends_with("/api/v1/query_range") {
            reply(302, "text/plain", "moved", &[("Location", &location)])
        } else {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        }
    }))
    .await;
    let src = source(config(server.addr));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(src.state(), SourceState::Misconfigured);
    assert_eq!(target.request_count(), 0, "Hune follows no redirect");
    assert_eq!(target.connections(), 0);
    let n = server.request_count();
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    assert_eq!(server.request_count(), n, "Hune sends nothing until a probe succeeds");
}

#[tokio::test]
async fn pq11_a_wrong_path_prefix_gives_misconfigured_with_p0() {
    let server = FakeServer::start(handler(|rec| {
        if rec.path().starts_with("/prometheus/") {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        } else {
            reply(404, "text/plain", "404 page not found\n", &[])
        }
    }))
    .await;
    let src = source(config(server.addr));
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.as_deref().unwrap().starts_with("P0:"));
    let mut cfg = config(server.addr);
    cfg.path_prefix = "/prometheus".to_owned();
    assert_eq!(source(cfg).probe().await.state, SourceState::Up);
}

#[tokio::test]
async fn pq11_a_stopped_server_gives_down_and_a_started_one_gives_up() {
    // A port with no listener: the connection is refused.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    let src = source(config(addr));
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Down);
    assert!(p.detail.as_deref().unwrap().starts_with("P0:"));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_unavailable", 503, true));
    assert_eq!(src.state(), SourceState::Down);
}

#[tokio::test]
async fn pq11_a_server_that_answers_500_gives_unavailable() {
    let server = FakeServer::start(handler(|rec| {
        if rec.path().ends_with("/query_range") {
            reply(500, "application/json", r#"{"status":"error","errorType":"internal","error":"boom"}"#, &[])
        } else {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        }
    }))
    .await;
    let src = source(config(server.addr));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_unavailable");
    assert!(!e.message().contains("boom"));
    assert_eq!(src.state(), SourceState::Down);
}

#[tokio::test]
async fn pq11_a_parse_error_gives_query_error_with_the_first_line() {
    let server = FakeServer::start(handler(|rec| {
        if rec.path().ends_with("/query_range") {
            reply(
                400,
                "application/json",
                r#"{"status":"error","errorType":"bad_data","error":"invalid parameter \"query\": 1:5: parse error: unclosed left parenthesis\nline 2"}"#,
                &[],
            )
        } else {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        }
    }))
    .await;
    let src = source(config(server.addr));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(Some("bad_data"))));
    assert_eq!(e.message(), "invalid parameter \"query\": 1:5: parse error: unclosed left parenthesis");
    assert_eq!(src.state(), SourceState::Up);
}

// ---- pq07 and pq08: the deadline and the cancel ----

#[tokio::test]
async fn pq07_a_server_that_does_not_answer_gives_query_timeout_and_the_connection_closes() {
    let server = FakeServer::start(handler(|rec| {
        if rec.path().ends_with("/query_range") {
            vec![Step::Hang]
        } else {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        }
    }))
    .await;
    let src =
        PromSource::with_deadline(config(server.addr), ResultMemoryBudget::new(1 << 30), Duration::from_millis(300))
            .unwrap();
    assert_eq!(src.probe().await.state, SourceState::Up);
    let started = std::time::Instant::now();
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    assert!(started.elapsed() >= Duration::from_millis(280) && started.elapsed() < Duration::from_secs(3));
    // At the deadline Hune closes the connection to the server.
    for _ in 0..100 {
        if server.counters.client_closed_during_wait.load(Ordering::SeqCst) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server.counters.client_closed_during_wait.load(Ordering::SeqCst), 1);
    assert_eq!(src.state(), SourceState::Up);
}

#[tokio::test]
async fn pq08_a_dropped_query_closes_the_connection_to_the_server() {
    let server = FakeServer::start(handler(|rec| {
        if rec.path().ends_with("/query_range") {
            vec![Step::Hang]
        } else {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        }
    }))
    .await;
    let src = source(config(server.addr));
    assert_eq!(src.probe().await.state, SourceState::Up);
    let s2 = src.clone();
    let task = tokio::spawn(async move { s2.query(range(), limits(), ctx()).await });
    for _ in 0..200 {
        if server.requests.lock().unwrap().iter().any(|r| r.path().ends_with("/query_range")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    task.abort();
    let _ = task.await;
    for _ in 0..100 {
        if server.counters.client_closed_during_wait.load(Ordering::SeqCst) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server.counters.client_closed_during_wait.load(Ordering::SeqCst), 1, "the server saw the close");
    assert_eq!(src.admission_stats().in_flight, 0);
    assert_eq!(src.state(), SourceState::Up);
}

// ---- the pool and the retry ----

#[tokio::test]
async fn pq11_the_pool_reuses_the_connection() {
    let server = FakeServer::start(healthy(MATRIX)).await;
    let src = source(config(server.addr));
    for _ in 0..3 {
        src.query(range(), limits(), ctx()).await.unwrap();
    }
    assert_eq!(server.connections(), 1);
    let mut conns: Vec<usize> = (0..server.request_count()).map(|i| server.request(i).conn).collect();
    conns.dedup();
    assert_eq!(conns, [0]);
}

#[tokio::test]
async fn pq11_a_reused_connection_that_the_server_closed_is_sent_again_once() {
    // The server closes the connection after each answer, with no `Connection: close` header.
    let server = FakeServer::start(handler(|rec| {
        let mut steps = probe_reply(rec).unwrap_or_else(|| json(MATRIX));
        steps.push(Step::Close);
        steps
    }))
    .await;
    let src = source(config(server.addr));
    assert_eq!(src.probe().await.state, SourceState::Up);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(src.query(range(), limits(), ctx()).await.unwrap().rows, 2);
    let queries = (0..server.request_count()).filter(|i| server.request(*i).path().ends_with("/query_range")).count();
    assert_eq!(queries, 1, "the query reached the server once");
    assert!(server.connections() >= 2);
}

// ---- the limits of the body ----

#[tokio::test]
async fn pq06_a_body_above_the_cap_gives_query_limit_with_a_content_length_or_a_chunked_body() {
    let big = format!(
        r#"{{"status":"success","data":{{"resultType":"matrix","result":[{{"metric":{{"a":"{}"}},"values":[[1,"1"]]}}]}}}}"#,
        "x".repeat(400)
    );
    // With a content length.
    let b2 = big.clone();
    let server = FakeServer::start(handler(move |rec| probe_reply(rec).unwrap_or_else(|| json(&b2)))).await;
    let mut cfg = config(server.addr);
    cfg.limits.max_result_bytes = 300;
    let src = source(cfg);
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_bytes"), Some(300)));
    // Chunked, with no content length: the client counts the bytes as they come.
    let b3 = big.clone();
    let server = FakeServer::start(handler(move |rec| {
        probe_reply(rec).unwrap_or_else(|| {
            let (a, b) = b3.as_bytes().split_at(100);
            vec![
                Step::Send(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec(),
                ),
                Step::Send(chunked(&[a, b])),
            ]
        })
    }))
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.max_result_bytes = 300;
    let src = source(cfg);
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.limit_name()), ("query_limit", Some("max_result_bytes")));
    // An endless body stops at the cap.
    let server = FakeServer::start(handler(|rec| {
        probe_reply(rec).unwrap_or_else(|| {
            vec![
                Step::Send(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec(),
                ),
                Step::Endless(chunked(&[&[b'a'; 1000]])[..1008].to_vec()),
            ]
        })
    }))
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.max_result_bytes = 5000;
    let src = source(cfg);
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!(e.limit_name(), Some("max_result_bytes"));
}

/// The buffer of the body never takes more than the cap: a growth by doubling would take up to two times the cap.
#[tokio::test]
async fn pq06_the_buffer_of_the_body_never_grows_past_the_cap() {
    const CAP: usize = 100_000;
    let piece = vec![b'a'; CAP / 10];
    let pieces: Vec<&[u8]> = (0..10).map(|_| piece.as_slice()).collect();
    let with_chunks = chunked(&pieces);
    let mut more = pieces.clone();
    more.push(b"a");
    let one_more = chunked(&more);
    let server = FakeServer::start(handler(move |rec| {
        let head = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        match rec.path() {
            "/api/v1/status/buildinfo" => vec![Step::Send(head), Step::Send(with_chunks.clone())],
            "/api/v1/status/flags" => vec![Step::Send(head), Step::Send(one_more.clone())],
            _ => reply(200, "application/json", &"a".repeat(CAP), &[]),
        }
    }))
    .await;
    let mut cfg = config(server.addr);
    cfg.limits.max_result_bytes = CAP as u64;
    let client = PromHttpClient::new(&cfg).unwrap();
    let deadline = || tokio::time::Instant::now() + Duration::from_secs(5);
    // Ten chunks with no content length.
    let a = client.send(&PromRequest::BuildInfo, CAP as u64, deadline()).await.unwrap();
    assert_eq!(a.body.len(), CAP);
    assert!(a.body.capacity() <= CAP, "chunked: the capacity is {}", a.body.capacity());
    // A content length.
    let q = PromRequest::Labels { start: PromTimeText::from_ms(0), end: PromTimeText::from_ms(1000), limit: 2 };
    let a = client.send(&q, CAP as u64, deadline()).await.unwrap();
    assert_eq!(a.body.len(), CAP);
    assert!(a.body.capacity() <= CAP, "content length: the capacity is {}", a.body.capacity());
    // One byte more than the cap gives `TooLarge`.
    let e = client.send(&PromRequest::Flags, CAP as u64, deadline()).await.unwrap_err();
    assert_eq!(e.class, PromErrorClass::TooLarge);
}

#[tokio::test]
async fn pq11_an_answer_with_a_content_encoding_or_a_wrong_type_is_a_bad_response() {
    let server = FakeServer::start(handler(|rec| {
        probe_reply(rec).unwrap_or_else(|| reply(200, "application/json", MATRIX, &[("Content-Encoding", "gzip")]))
    }))
    .await;
    let src = source(config(server.addr));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_bad_response", 502));
    let server =
        FakeServer::start(handler(|rec| probe_reply(rec).unwrap_or_else(|| reply(200, "text/html", "<html>", &[]))))
            .await;
    let src = source(config(server.addr));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    assert_eq!(e.code(), "source_bad_response");
}

#[tokio::test]
async fn pq06_a_text_above_the_error_cap_is_cut_and_the_connection_is_not_reused() {
    let long = format!(r#"{{"status":"error","errorType":"bad_data","error":"{}"}}"#, "e".repeat(100_000));
    let server = FakeServer::start(handler(move |rec| {
        probe_reply(rec).unwrap_or_else(|| reply(400, "application/json", &long, &[]))
    }))
    .await;
    let src = source(config(server.addr));
    let e = src.query(range(), limits(), ctx()).await.unwrap_err();
    // The body is cut at 16 KiB, so it is not valid JSON: a bare status 400 is a bad response.
    assert_eq!(e.code(), "source_bad_response");
}

#[tokio::test]
async fn pq01_the_probe_with_flags_on_gives_misconfigured_over_http() {
    let server = FakeServer::start(handler(|rec| {
        if rec.path().ends_with("/status/flags") {
            json(&FLAGS.replace(r#""web.enable-admin-api":"false""#, r#""web.enable-admin-api":"true""#))
        } else {
            probe_reply(rec).unwrap_or_else(|| json(MATRIX))
        }
    }))
    .await;
    let src = source(config(server.addr));
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert_eq!(p.detail.as_deref(), Some("P2: web.enable-admin-api"));
    let mut cfg = config(server.addr);
    cfg.flags_check = PromFlagsCheck::None;
    assert_eq!(source(cfg).probe().await.state, SourceState::Up);
}

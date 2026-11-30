// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container cases PQ01 to PQ16 of 16.9p that call the client of `hune-source` directly, on a real Prometheus
//! and a real VictoriaMetrics.
//!
//! Each test is `#[ignore]`: `tests/ci/promsource.sh` starts the servers, applies the fixture, sets the variables
//! `HUNE_TEST_PQS_*` and runs these tests with `--include-ignored`. The tests are not product code: they can read the
//! environment and the file system. The variables are:
//!
//! - `HUNE_TEST_PQS_PROM_URL`: the Prometheus with the four write flags off, for example `http://127.0.0.1:9090`.
//! - `HUNE_TEST_PQS_PROM_FLAGS_URL`: the Prometheus with the four flags on.
//! - `HUNE_TEST_PQS_PROM_TLS_URL`, `HUNE_TEST_PQS_PROM_TLS_CA` (a path), `HUNE_TEST_PQS_PROM_TLS_USER` and
//!   `HUNE_TEST_PQS_PROM_TLS_PASSWORD`: a Prometheus with TLS (the certificate holds the name `localhost`) and basic
//!   authentication.
//! - `HUNE_TEST_PQS_PROXY_URL` and `HUNE_TEST_PQS_PROXY_LOG` (a path): an `nginx` proxy in front of the plain
//!   Prometheus, and its access log.
//! - `HUNE_TEST_PQS_VM_URL`: VictoriaMetrics.
//! - `HUNE_TEST_PQS_STOP_URL` and `HUNE_TEST_PQS_STOP_CONTAINER` (optional): a third Prometheus with no data and no
//!   container next to it, and the name of its container. The case PQ11 stops it and starts it again, so no other
//!   test sees the stop. The test is skipped when the variables are not set.
//!
//! The fixture data is the backfill `spike_bf`: 3 series (`series` = `s0`, `s1`, `s2`, `grp` = `bf`), 120 samples
//! each, 15 s apart from T0 = 1794211200, with the value `1000 * k + i` for the series k and the sample i. The
//! exporter gives `spike_weird_label`, `spike_nan` and `spike_inf`, and the servers give `up`.

use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use hune_core::prom::{InstantPlan, LabelValuesPlan, LabelsPlan, PromPlan, RangePlan};
use hune_source::{
    EffectiveLimits, LogComment, PROM_REQUESTS, PreparedQuery, PromAuth, PromFlagsCheck, PromSource, PromSourceConfig,
    QueryCtx, QueryKind, QueueWait, ResultMemoryBudget, SourceError, SourceState, SourceTls, SubjectId, Uuid,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const T0: i64 = 1_794_211_200;
const REASON: &str = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: {REASON}"))
}

/// The scheme, the host, the port and the path prefix of a URL.
fn split_url(url: &str) -> (bool, String, u16, String) {
    let (https, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://").unwrap_or_else(|| panic!("{url} is not an http URL"))),
    };
    let (authority, path) = rest.split_once('/').map_or((rest, String::new()), |(a, p)| (a, format!("/{p}")));
    let (host, port) = authority.rsplit_once(':').expect("a port in the URL");
    (https, host.to_owned(), port.parse().expect("a port"), path)
}

fn config(url: &str) -> PromSourceConfig {
    let (https, host, port, path_prefix) = split_url(url);
    PromSourceConfig {
        id: SourceId::parse("pqs").unwrap(),
        label: "Test".to_owned(),
        https,
        host,
        port,
        path_prefix,
        tls: None,
        auth: PromAuth::None,
        header: None,
        scrape_interval: Duration::from_secs(5),
        flags_check: PromFlagsCheck::Required,
        connect_timeout: Duration::from_secs(5),
        max_execution_time: Duration::from_secs(60),
        max_result_rows: 100_000,
        max_result_bytes: 33_554_432,
        max_series: 1000,
        max_query_size: 16_384,
        max_concurrent: 8,
        queue_wait: Duration::from_secs(10),
        max_concurrent_per_subject: None,
    }
}

fn prom_cfg() -> PromSourceConfig {
    config(&env("HUNE_TEST_PQS_PROM_URL"))
}

/// A config for VictoriaMetrics: it has no route `flags`.
fn vm_cfg() -> PromSourceConfig {
    let mut c = config(&env("HUNE_TEST_PQS_VM_URL"));
    c.flags_check = PromFlagsCheck::None;
    c
}

fn tls_cfg() -> PromSourceConfig {
    let mut c = config(&env("HUNE_TEST_PQS_PROM_TLS_URL"));
    let ca = std::fs::read(env("HUNE_TEST_PQS_PROM_TLS_CA")).expect("the CA file");
    c.tls = Some(SourceTls { ca_pem: ca, server_name: "localhost".to_owned() });
    c.auth =
        PromAuth::Basic { user: env("HUNE_TEST_PQS_PROM_TLS_USER"), password: env("HUNE_TEST_PQS_PROM_TLS_PASSWORD") };
    c
}

fn source(cfg: PromSourceConfig) -> PromSource {
    PromSource::new(cfg, ResultMemoryBudget::new(1 << 32)).expect("the source builds")
}

fn limits() -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(60),
        max_result_rows: 100_000,
        max_result_bytes: 33_554_432,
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
    }
}

fn range(query: &str, from: i64, to: i64, step_s: u64) -> PreparedQuery {
    PreparedQuery::PromQuery {
        plan: PromPlan::Range(RangePlan {
            query: query.to_owned(),
            start_ms: from * 1000,
            end_ms: to * 1000,
            step_ms: step_s * 1000,
            marks: false,
        }),
    }
}

fn backfill() -> PreparedQuery {
    range("spike_bf", T0, T0 + 1785, 15)
}

fn instant(query: &str, time_s: i64) -> PreparedQuery {
    PreparedQuery::PromQuery {
        plan: PromPlan::Instant(InstantPlan { query: query.to_owned(), time_ms: time_s * 1000, interval_ms: 15_000 }),
    }
}

async fn run(src: &PromSource, q: PreparedQuery) -> Result<Frame, SourceError> {
    src.query(q, limits(), ctx()).await
}

async fn ok(src: &PromSource, q: PreparedQuery) -> Frame {
    run(src, q).await.unwrap_or_else(|e| panic!("{e:?}"))
}

fn json(f: &Frame) -> serde_json::Value {
    serde_json::from_str(&f.to_json()).unwrap()
}

fn names(f: &Frame) -> Vec<String> {
    f.columns.iter().map(|c| c.name.clone()).collect()
}

fn column(f: &Frame, name: &str) -> Vec<serde_json::Value> {
    let i = f.columns.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no column {name}"));
    json(f)["values"][i].as_array().unwrap().clone()
}

/// A plain HTTP/1.1 client with no option of Hune: one request, then a close. It gives the status and the body.
async fn plain_http(host: &str, port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect((host, port)).await.expect("connect");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out).into_owned();
    let status = text.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let body = text.split_once("\r\n\r\n").map_or(String::new(), |x| x.1.to_owned());
    (status, body)
}

async fn plain_for(url: &str, method: &str, path: &str, body: &str) -> (u16, String) {
    let (_, host, port, _) = split_url(url);
    plain_http(&host, port, method, path, body).await
}

// ---- PQ01: the probe ----

/// Prometheus with `flags_check = "required"` gives `up`. VictoriaMetrics with `none` gives `up`. The second
/// Prometheus gives `misconfigured` and names P2 and the first flag. A wrong path prefix gives P0.
#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq01_the_probe_on_the_real_servers() {
    let s = source(prom_cfg());
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Up, "{p:?}");
    assert!(p.version.as_deref().is_some_and(|v| v.starts_with("3.")), "{p:?}");
    let v = source(vm_cfg());
    let p = v.probe().await;
    assert_eq!(p.state, SourceState::Up, "{p:?}");
    assert_eq!(p.version.as_deref(), Some("2.24.0"));
    let f = source(config(&env("HUNE_TEST_PQS_PROM_FLAGS_URL")));
    let p = f.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert_eq!(p.detail.as_deref(), Some("P2: web.enable-admin-api"));
    let e = run(&f, backfill()).await.unwrap_err();
    assert_eq!(e.code(), "source_misconfigured");
    // The same server with `flags_check = "none"` is up: the contract is then on the operator (8d.12).
    let mut c = config(&env("HUNE_TEST_PQS_PROM_FLAGS_URL"));
    c.flags_check = PromFlagsCheck::None;
    assert_eq!(source(c).probe().await.state, SourceState::Up);
    // VictoriaMetrics has no route `flags`: with `required` the probe fails.
    let mut c = vm_cfg();
    c.flags_check = PromFlagsCheck::Required;
    let p = source(c).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.as_deref().unwrap().starts_with("P2:"), "{p:?}");
    // A wrong path prefix.
    let mut c = prom_cfg();
    c.path_prefix = "/wrong".to_owned();
    let p = source(c).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.as_deref().unwrap().starts_with("P0:"), "{p:?}");
}

// ---- PQ02 and PQ16: the frames ----

fn check_backfill(f: &Frame) {
    assert_eq!(names(f), ["Time", "__name__", "grp", "series", "Value"]);
    assert_eq!(f.rows, 360);
    assert_eq!(f.interval_ms, Some(15_000));
    let time = column(f, "Time");
    let value = column(f, "Value");
    let series = column(f, "series");
    for k in 0..3usize {
        for i in 0..120usize {
            let row = k * 120 + i;
            assert_eq!(series[row], format!("s{k}"), "row {row}");
            assert_eq!(time[row], T0 + 15 * i as i64, "row {row}");
            assert_eq!(value[row].as_f64().unwrap(), (1000 * k + i) as f64, "row {row}");
        }
    }
}

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq02_a_range_query_on_the_backfill_gives_the_sorted_frame() {
    check_backfill(&ok(&source(prom_cfg()), backfill()).await);
}

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq16_victoria_metrics_gives_the_frame_of_prometheus_for_the_backfill() {
    let prom = ok(&source(prom_cfg()), backfill()).await;
    let vm = ok(&source(vm_cfg()), backfill()).await;
    check_backfill(&vm);
    assert_eq!(json(&prom)["columns"], json(&vm)["columns"]);
    assert_eq!(json(&prom)["values"], json(&vm)["values"]);
    assert_eq!(prom.stats.result_bytes, vm.stats.result_bytes);
}

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq02_an_instant_query_a_scalar_and_a_string() {
    let s = source(prom_cfg());
    let f = ok(&s, instant("spike_bf", T0 + 60)).await;
    assert_eq!(f.rows, 3);
    assert_eq!(column(&f, "series"), ["s0", "s1", "s2"]);
    assert_eq!(column(&f, "Value").iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>(), [4.0, 1004.0, 2004.0]);
    let f = ok(&s, instant("1", T0 + 60)).await;
    assert_eq!((names(&f), f.rows), (vec!["Time".to_owned(), "Value".to_owned()], 1));
    assert_eq!(f.columns[1].type_text, "float");
    let f = ok(&s, instant("\"abc\"", T0 + 60)).await;
    assert_eq!(f.columns[1].type_text, "string");
    assert_eq!(column(&f, "Value"), ["abc"]);
    // VictoriaMetrics: a scalar is a vector, and a string is an empty vector (8d.13).
    let v = source(vm_cfg());
    let f = ok(&v, instant("1", T0 + 60)).await;
    assert_eq!((names(&f), f.rows), (vec!["Time".to_owned(), "Value".to_owned()], 1));
    let f = ok(&v, instant("\"abc\"", T0 + 60)).await;
    assert_eq!(f.rows, 0);
}

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq02_nan_infinities_and_a_hostile_label() {
    let s = source(prom_cfg());
    // The exporter is scraped every 5 s: wait for the first sample.
    let mut f = ok(&s, instant("spike_nan or spike_inf", 0)).await;
    for _ in 0..30 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        f = ok(&s, instant("spike_nan or spike_inf", now)).await;
        if f.rows == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert_eq!(f.rows, 2);
    assert_eq!(column(&f, "Value"), ["inf", "nan"], "sorted by label set: spike_inf, spike_nan");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let f = ok(&s, instant("spike_weird_label", now)).await;
    assert_eq!(f.rows, 1);
    assert_eq!(column(&f, "path"), ["a\"b\\c é"]);
    // VictoriaMetrics drops a NaN sample.
    let v = source(vm_cfg());
    let f = ok(&v, instant("vector(0)/0", now)).await;
    assert_eq!(f.rows, 0);
}

// ---- PQ03: the step ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq03_a_range_of_34_990_000_ms_with_the_step_3181_gives_11001_points() {
    let s = source(prom_cfg());
    // 11,001 points of one series: the quotient 34,990,000 / 3,181 is 10,999 whole steps, plus the first point.
    let q = PreparedQuery::PromQuery {
        plan: PromPlan::Range(RangePlan {
            query: "vector(1)".to_owned(),
            start_ms: 1_794_211_198_647,
            end_ms: 1_794_246_189_647,
            step_ms: 3_181,
            marks: false,
        }),
    };
    let f = ok(&s, q).await;
    assert_eq!(f.rows, 11_001);
    // A range of 1 year with the step of the rule gives no error of the server.
    let year = 365 * 86_400i64;
    let step = ((year as f64 * 1000.0) / 11_000.0).ceil() as u64;
    let q = PreparedQuery::PromQuery {
        plan: PromPlan::Range(RangePlan {
            query: "vector(1)".to_owned(),
            start_ms: 1_700_000_000_000 / step as i64 * step as i64,
            end_ms: (1_700_000_000_000 + year * 1000) / step as i64 * step as i64,
            step_ms: step,
            marks: false,
        }),
    };
    assert!(ok(&s, q).await.rows <= 11_001);
}

// ---- PQ06: the limits ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq06_rows_series_bytes_and_warnings_on_the_real_servers() {
    for cfg in [prom_cfg(), vm_cfg()] {
        let kind = if cfg.flags_check == PromFlagsCheck::Required { "prometheus" } else { "victoria" };
        // Exactly 360 rows pass, and 359 give `query_limit`.
        let s = source(cfg.clone());
        let mut l = limits();
        l.max_result_rows = 360;
        assert_eq!(s.query(backfill(), l, ctx()).await.unwrap().rows, 360, "{kind}");
        l.max_result_rows = 359;
        let e = s.query(backfill(), l, ctx()).await.unwrap_err();
        assert_eq!(
            (e.code(), e.limit_name(), e.limit_value()),
            ("query_limit", Some("max_result_rows"), Some(359)),
            "{kind}"
        );
        // `max_series` series pass, and one more gives `query_limit`: with `limit` on Prometheus, and without on VM.
        let mut c = cfg.clone();
        c.max_series = 3;
        assert_eq!(source(c).query(backfill(), limits(), ctx()).await.unwrap().rows, 360, "{kind}");
        let mut c = cfg.clone();
        c.max_series = 2;
        let e = source(c).query(backfill(), limits(), ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_series"), Some(2)), "{kind}");
        // An answer above `max_result_bytes`.
        let mut c = cfg.clone();
        c.max_result_bytes = 2000;
        let e = source(c).query(backfill(), limits(), ctx()).await.unwrap_err();
        assert_eq!(
            (e.code(), e.limit_name(), e.limit_value()),
            ("query_limit", Some("max_result_bytes"), Some(2000)),
            "{kind}"
        );
    }
    // A warning of the server.
    let s = source(prom_cfg());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let e = run(&s, instant("quantile(2, up)", now)).await.unwrap_err();
    assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(Some("warnings"))));
    assert!(e.message().starts_with("PromQL warning: quantile value should be between 0 and 1"), "{}", e.message());
}

// ---- PQ07 and PQ08: the time and the cancel ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq07_a_heavy_query_with_one_second_gives_query_timeout_from_the_member_timeout() {
    let s = source(prom_cfg());
    let mut l = limits();
    l.max_execution_time = Duration::from_secs(1);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let started = std::time::Instant::now();
    let e = s.query(instant("count_over_time(up[30d:10ms])", now), l, ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
    // The server answers `timeout` after about 4.7 s, before the client deadline of 6 s.
    assert!(started.elapsed() < Duration::from_secs(6), "{:?}", started.elapsed());
    assert_eq!(s.state(), SourceState::Up);
}

async fn engine_queries(url: &str) -> f64 {
    let (_, text) = plain_for(url, "GET", "/metrics", "").await;
    text.lines()
        .find_map(|l| l.strip_prefix("prometheus_engine_queries "))
        .and_then(|v| v.trim().parse().ok())
        .expect("the metric prometheus_engine_queries")
}

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq08_a_dropped_query_stops_the_query_on_the_server() {
    let url = env("HUNE_TEST_PQS_PROM_URL");
    let s = source(prom_cfg());
    assert_eq!(s.probe().await.state, SourceState::Up);
    let s2 = s.clone();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let task =
        tokio::spawn(async move { s2.query(instant("count_over_time(up[30d:10ms])", now), limits(), ctx()).await });
    // Wait until the query runs on the server.
    let mut running = false;
    for _ in 0..50 {
        if engine_queries(&url).await >= 1.0 {
            running = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(running, "the query did not start on the server");
    let dropped = std::time::Instant::now();
    task.abort();
    let _ = task.await;
    let mut stopped = false;
    for _ in 0..50 {
        if engine_queries(&url).await == 0.0 {
            stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(stopped, "the server still runs the query after {:?}", dropped.elapsed());
    assert_eq!(s.admission_stats().in_flight, 0);
    assert_eq!(s.state(), SourceState::Up);
}

// ---- PQ09: the link ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq09_the_test_ca_and_the_right_password_succeed_and_a_wrong_one_gives_misconfigured() {
    let s = source(tls_cfg());
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Up, "{p:?}");
    check_backfill(&ok(&s, backfill()).await);
    // A CA that did not sign the certificate.
    let mut c = tls_cfg();
    let other = include_bytes!("fixtures/tls/other-ca.pem");
    c.tls = Some(SourceTls { ca_pem: other.to_vec(), server_name: "localhost".to_owned() });
    let p = source(c).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    // A server name that the certificate does not hold.
    let mut c = tls_cfg();
    c.tls.as_mut().unwrap().server_name = "wrong.example".to_owned();
    assert_eq!(source(c).probe().await.state, SourceState::Misconfigured);
    // A wrong password: 401, so `source_misconfigured` and the state `misconfigured`.
    let mut c = tls_cfg();
    c.auth = PromAuth::Basic { user: env("HUNE_TEST_PQS_PROM_TLS_USER"), password: "wrong-password".to_owned() };
    let s = source(c);
    let p = s.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    let e = run(&s, backfill()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    assert_eq!(s.state(), SourceState::Misconfigured);
    // No credential: 401 too.
    let mut c = tls_cfg();
    c.auth = PromAuth::None;
    assert_eq!(source(c).probe().await.state, SourceState::Misconfigured);
}

// ---- PQ10: the variables ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq10_label_names_label_values_and_a_selector_give_the_options() {
    for cfg in [prom_cfg(), vm_cfg()] {
        let s = source(cfg);
        let q = |p| PreparedQuery::PromQuery { plan: p };
        let names =
            ok(&s, q(PromPlan::LabelNames(LabelsPlan { start_ms: T0 * 1000, end_ms: (T0 + 1785) * 1000 }))).await;
        assert_eq!(names.columns[0].name, "label");
        // The fixture of the job has more families in this window: the names hold the labels of `spike_bf`, in byte
        // order, each one time.
        let got: Vec<String> = column(&names, "label").iter().map(|v| v.as_str().expect("a text").to_owned()).collect();
        for name in ["__name__", "grp", "series"] {
            assert!(got.iter().any(|g| g == name), "{name} is not in {got:?}");
        }
        assert!(got.windows(2).all(|w| w[0] < w[1]), "the names are not sorted: {got:?}");
        let values = |label: &str, selector: Option<&str>| {
            q(PromPlan::LabelValues(LabelValuesPlan {
                label: label.to_owned(),
                selector: selector.map(str::to_owned),
                start_ms: T0 * 1000,
                end_ms: (T0 + 1785) * 1000,
            }))
        };
        let f = ok(&s, values("series", None)).await;
        assert_eq!(f.columns[0].name, "value");
        assert_eq!(column(&f, "value"), ["s0", "s1", "s2"]);
        let f = ok(&s, values("series", Some("spike_bf{series=~\"s1|s2\"}"))).await;
        assert_eq!(column(&f, "value"), ["s1", "s2"]);
        // `R + 1` names give `query_limit`.
        let mut l = limits();
        l.max_result_rows = 2;
        let e = s.query(values("series", None), l, ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_rows"), Some(2)));
        l.max_result_rows = 3;
        assert_eq!(s.query(values("series", None), l, ctx()).await.unwrap().rows, 3);
    }
}

// ---- PQ11: the errors ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq11_a_parse_error_and_a_many_to_many_match() {
    let s = source(prom_cfg());
    let e = run(&s, instant("sum(", T0)).await.unwrap_err();
    assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(Some("bad_data"))));
    assert_eq!(e.message(), "invalid parameter \"query\": 1:5: parse error: unclosed left parenthesis");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let e = run(&s, instant("up + on() group_left up", now)).await.unwrap_err();
    assert_eq!(e.prometheus_error_type(), Some(Some("execution")));
    assert!(e.message().starts_with("found duplicate series for the match group"));
    assert_eq!(s.state(), SourceState::Up);
    // VictoriaMetrics writes the status as `errorType`.
    let v = source(vm_cfg());
    let e = run(&v, instant("sum(", T0)).await.unwrap_err();
    assert_eq!((e.code(), e.prometheus_error_type()), ("query_error", Some(Some("400"))));
    // A range of too many points: `bad_data` on Prometheus.
    let e = run(&s, range("vector(1)", 0, 11_001, 1)).await.unwrap_err();
    assert_eq!(e.prometheus_error_type(), Some(Some("bad_data")));
}

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq11_a_stopped_server_gives_down_and_the_restart_gives_up() {
    let (Ok(name), Ok(url)) = (std::env::var("HUNE_TEST_PQS_STOP_CONTAINER"), std::env::var("HUNE_TEST_PQS_STOP_URL"))
    else {
        eprintln!("HUNE_TEST_PQS_STOP_CONTAINER or HUNE_TEST_PQS_STOP_URL is not set: the case is skipped");
        return;
    };
    let docker = |args: &[&str]| {
        let out = std::process::Command::new("docker").args(args).output().expect("docker");
        assert!(out.status.success(), "docker {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    let s = source(config(&url));
    assert_eq!(s.probe().await.state, SourceState::Up);
    docker(&["stop", "-t", "2", &name]);
    let e = run(&s, instant("vector(1)", T0)).await.unwrap_err();
    assert_eq!((e.code(), e.http_status()), ("source_unavailable", 503));
    assert_eq!(s.state(), SourceState::Down);
    docker(&["start", &name]);
    let mut up = false;
    for _ in 0..60 {
        if s.probe().await.state == SourceState::Up {
            up = true;
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert!(up, "the source is not up after the restart");
}

// ---- PQ12: the closed list ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq12_the_proxy_log_holds_only_the_requests_of_the_table() {
    let log_path = env("HUNE_TEST_PQS_PROXY_LOG");
    let before = std::fs::read_to_string(&log_path).unwrap_or_default().lines().count();
    let s = source(config(&env("HUNE_TEST_PQS_PROXY_URL")));
    let q = |p| PreparedQuery::PromQuery { plan: p };
    ok(&s, backfill()).await;
    ok(&s, instant("spike_bf", T0 + 60)).await;
    ok(&s, q(PromPlan::LabelNames(LabelsPlan { start_ms: T0 * 1000, end_ms: (T0 + 60) * 1000 }))).await;
    ok(
        &s,
        q(PromPlan::LabelValues(LabelValuesPlan {
            label: "series".to_owned(),
            selector: Some("spike_bf".to_owned()),
            start_ms: T0 * 1000,
            end_ms: (T0 + 60) * 1000,
        })),
    )
    .await;
    let _ = run(&s, instant("sum(", T0)).await;
    let log = std::fs::read_to_string(&log_path).expect("the access log");
    let lines: Vec<&str> = log.lines().skip(before).collect();
    assert!(lines.len() >= 7, "{lines:?}");
    let mut seen = std::collections::BTreeSet::new();
    for line in lines {
        // The format `pq` of tests/fixtures/prometheus-source/nginx-proxy.conf: the method, the URI, the status, the
        // port, then the user, `User-Agent`, `Accept` and `Accept-Encoding` in quote marks.
        let request = line;
        let mut parts = line.split(' ');
        let (method, target) = (parts.next().expect("a method"), parts.next().expect("a URI"));
        let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        assert_eq!(quoted.len(), 4, "{line}");
        assert!(quoted[1].starts_with("hune/"), "the User-Agent of {line}");
        assert_eq!(quoted[2], "application/json", "the Accept of {line}");
        assert_eq!(quoted[3], "-", "Hune asks for no compressed body: {line}");
        let path = target.split('?').next().unwrap();
        let def = PROM_REQUESTS
            .iter()
            .find(|d| {
                d.method == method
                    && match d.path.split_once("{label}") {
                        Some((a, b)) => path.starts_with(a) && path.ends_with(b) && path.len() > a.len() + b.len(),
                        None => d.path == path,
                    }
            })
            .unwrap_or_else(|| panic!("a request outside the table: {request}"));
        seen.insert(def.path);
    }
    // The three requests of the probe, and the four of the panels.
    assert_eq!(seen.len(), 6, "{seen:?}");
}

// ---- PQ13: the contract alone ----

#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq13_each_write_call_fails_on_the_first_prometheus() {
    let url = env("HUNE_TEST_PQS_PROM_URL");
    for path in [
        "/api/v1/admin/tsdb/snapshot",
        "/api/v1/admin/tsdb/delete_series",
        "/-/reload",
        "/-/quit",
        "/api/v1/write",
        "/api/v1/otlp/v1/metrics",
    ] {
        let (status, _) = plain_for(&url, "POST", path, "match%5B%5D=up").await;
        assert!(!(200..300).contains(&status), "{path} gave {status}");
    }
    // The server still answers.
    let s = source(prom_cfg());
    assert_eq!(s.probe().await.state, SourceState::Up);
    // The second Prometheus has the routes on: the probe refuses it, and Hune sends no write call.
    let f = source(config(&env("HUNE_TEST_PQS_PROM_FLAGS_URL")));
    assert_eq!(f.probe().await.state, SourceState::Misconfigured);
}

// ---- PQ14: the marks ----

/// The marks of the backfill: each series has one region. `s0` starts at its second sample, because its first value
/// is 0. The others start at the first sample.
#[tokio::test]
#[ignore = "needs Prometheus and VictoriaMetrics: run tests/ci/promsource.sh"]
async fn pq14_the_marks_of_the_backfill_on_both_servers() {
    for cfg in [prom_cfg(), vm_cfg()] {
        let s = source(cfg);
        let q = PreparedQuery::PromQuery {
            plan: PromPlan::Range(RangePlan {
                query: "spike_bf".to_owned(),
                start_ms: T0 * 1000,
                end_ms: (T0 + 1785) * 1000,
                step_ms: 15_000,
                marks: true,
            }),
        };
        let f = ok(&s, q).await;
        assert_eq!(names(&f), ["Time", "TimeEnd", "__name__", "grp", "series"]);
        assert_eq!(f.rows, 3);
        assert_eq!(column(&f, "Time"), [T0 + 15, T0, T0]);
        assert_eq!(column(&f, "TimeEnd"), [T0 + 1785, T0 + 1785, T0 + 1785]);
        let marks = hune_core::annotation::annotations_from_frame(&f).unwrap();
        assert_eq!(marks.len(), 3);
        assert_eq!((marks[0].time_ms, marks[0].end_ms), (T0 * 1000, Some((T0 + 1785) * 1000)));
    }
}

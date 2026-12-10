// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of TLS (8.6): the configured CA is the only trust root, the name is checked in subjectAltName only (C18), and
//! the client certificate of `auth = "client_certificate"` passes or fails the check of the server (8.5).

mod common;

use std::sync::Arc;

use common::*;
use hune_source::{ClickHouseAuth, ClickHouseSource, ClientIdentity, ResultMemoryBudget, SourceState, SourceTls};
use tokio_rustls::TlsAcceptor;

const CA: &[u8] = include_bytes!("fixtures/tls/ca.pem");
const OTHER_CA: &[u8] = include_bytes!("fixtures/tls/other-ca.pem");
const CERT: &[u8] = include_bytes!("fixtures/tls/server.pem");
const KEY: &[u8] = include_bytes!("fixtures/tls/server.key");
const CLIENT_CA: &[u8] = include_bytes!("fixtures/tls/client-ca.pem");
const CLIENT_CERT: &[u8] = include_bytes!("fixtures/tls/client.pem");
const CLIENT_KEY: &[u8] = include_bytes!("fixtures/tls/client.key");
const OTHER_CLIENT_CERT: &[u8] = include_bytes!("fixtures/tls/other-client.pem");
const OTHER_CLIENT_KEY: &[u8] = include_bytes!("fixtures/tls/other-client.key");
const NOSAN_CA: &[u8] = include_bytes!("fixtures/tls/nosan-ca.pem");
const NOSAN_CERT: &[u8] = include_bytes!("fixtures/tls/nosan-server.pem");
const NOSAN_KEY: &[u8] = include_bytes!("fixtures/tls/nosan-server.key");

const BOTH: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS13, &rustls::version::TLS12];

fn acceptor(versions: &[&'static rustls::SupportedProtocolVersion]) -> TlsAcceptor {
    acceptor_with(CERT, KEY, versions, None)
}

/// A server with the certificate `cert`. With `client_ca`, the server needs a client certificate that this CA signed,
/// as ClickHouse with `verificationMode` `strict`.
fn acceptor_with(
    cert: &[u8],
    key: &[u8],
    versions: &[&'static rustls::SupportedProtocolVersion],
    client_ca: Option<&[u8]>,
) -> TlsAcceptor {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(cert).map(|c| c.unwrap()).collect();
    let key = PrivateKeyDer::from_pem_slice(key).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder =
        rustls::ServerConfig::builder_with_provider(Arc::clone(&provider)).with_protocol_versions(versions).unwrap();
    let builder = match client_ca {
        None => builder.with_no_client_auth(),
        Some(ca) => {
            let mut roots = rustls::RootCertStore::empty();
            for c in CertificateDer::pem_slice_iter(ca) {
                roots.add(c.unwrap()).unwrap();
            }
            let verifier =
                rustls::server::WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider).build().unwrap();
            builder.with_client_cert_verifier(verifier)
        }
    };
    TlsAcceptor::from(Arc::new(builder.with_single_cert(certs, key).unwrap()))
}

/// The configuration of a source with `auth = "client_certificate"`, on the test server.
fn cert_config(addr: std::net::SocketAddr, cert: &[u8], key: &[u8]) -> hune_source::ClickHouseSourceConfig {
    let mut cfg = tls_config(addr, CA, "clickhouse-test");
    cfg.auth = ClickHouseAuth::ClientCertificate(ClientIdentity { cert_pem: cert.to_vec(), key_pem: key.to_vec() });
    cfg
}

/// The base64 lines of a key. No message may hold one of them.
fn assert_no_key_bytes(message: &str, key: &[u8]) {
    for line in std::str::from_utf8(key).unwrap().lines().filter(|l| !l.starts_with("-----") && l.len() > 8) {
        assert!(!message.contains(line), "{message}");
    }
}

fn healthy() -> Handler {
    handler(|rec| {
        probe_answer(rec, "26.8.1.1", "2", &["GRANT SELECT ON analytics.* TO hune"])
            .unwrap_or_else(|| ok_steps(rec, ONE_COLUMN))
    })
}

fn tls_config(addr: std::net::SocketAddr, ca: &[u8], name: &str) -> hune_source::ClickHouseSourceConfig {
    let mut cfg = config(addr);
    cfg.https = true;
    cfg.tls = Some(SourceTls { ca_pem: ca.to_vec(), server_name: name.to_owned() });
    cfg
}

#[tokio::test]
async fn timing_the_test_ca_and_the_right_name_succeed() {
    let server = FakeServer::start_tls(healthy(), acceptor(&[&rustls::version::TLS13, &rustls::version::TLS12])).await;
    let src = source(tls_config(server.addr, CA, "clickhouse-test"));
    let f = src.query(sql("SELECT 1"), limits(), ctx()).await.unwrap();
    assert_eq!(f.rows, 3);
    assert_eq!(src.state(), SourceState::Up);
    // The name of the configuration goes in SNI, not the address.
    assert_eq!(server.snis.lock().unwrap()[0].as_deref(), Some("clickhouse-test"));
    // The connection of the probe was used again over TLS.
    assert_eq!(server.connections(), 1);
}

#[tokio::test]
async fn an_ip_address_as_name_is_checked_against_the_san() {
    let server = FakeServer::start_tls(healthy(), acceptor(&[&rustls::version::TLS13])).await;
    let src = source(tls_config(server.addr, CA, "127.0.0.1"));
    assert_eq!(src.probe().await.state, SourceState::Up);
}

#[tokio::test]
async fn tls_12_alone_works() {
    let server = FakeServer::start_tls(healthy(), acceptor(&[&rustls::version::TLS12])).await;
    let src = source(tls_config(server.addr, CA, "clickhouse-test"));
    assert_eq!(src.probe().await.state, SourceState::Up);
}

#[tokio::test]
async fn a_wrong_name_stops_the_connection() {
    let server = FakeServer::start_tls(healthy(), acceptor(&[&rustls::version::TLS13])).await;
    let src = source(tls_config(server.addr, CA, "wrong-name"));
    let e = src.query(sql("SELECT 1"), limits(), ctx()).await.unwrap_err();
    assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_misconfigured", 502, false));
    assert!(e.message().contains("certificate"), "{}", e.message());
    assert_eq!(src.state(), SourceState::Misconfigured);
    assert_eq!(server.request_count(), 0);
}

#[tokio::test]
async fn another_ca_stops_the_connection_and_no_other_root_is_tried() {
    let server = FakeServer::start_tls(healthy(), acceptor(&[&rustls::version::TLS13])).await;
    let src = source(tls_config(server.addr, OTHER_CA, "clickhouse-test"));
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.unwrap().contains("certificate"));
    assert_eq!(server.request_count(), 0);
}

#[tokio::test]
async fn a_plain_client_on_a_tls_port_is_unavailable_not_misconfigured() {
    let server = FakeServer::start_tls(healthy(), acceptor(&[&rustls::version::TLS13])).await;
    let src = source(config(server.addr));
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Down);
}

#[tokio::test]
async fn a_server_that_does_not_speak_tls_is_unavailable_after_the_connect_timeout() {
    // A plain server waits for an HTTP request and never answers the TLS hello.
    let server = FakeServer::start(handler(|_| vec![Step::Close])).await;
    let mut cfg = tls_config(server.addr, CA, "clickhouse-test");
    cfg.limits.connect_timeout = std::time::Duration::from_millis(300);
    let src = source(cfg);
    let t = std::time::Instant::now();
    let p = src.probe().await;
    assert_eq!(p.state, SourceState::Down);
    assert!(p.detail.unwrap().contains("source_unavailable"));
    assert!(t.elapsed() < std::time::Duration::from_secs(2));
}

#[tokio::test]
async fn c18_a_server_certificate_with_the_name_in_the_cn_only_fails_the_check() {
    // 8.6: Hune finds the name in subjectAltName only, never in the CN. No key of the block turns the check off.
    let server = FakeServer::start_tls(healthy(), acceptor_with(NOSAN_CERT, NOSAN_KEY, BOTH, None)).await;
    for name in ["clickhouse-test", "127.0.0.1"] {
        let src = source(tls_config(server.addr, NOSAN_CA, name));
        let p = src.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{name}");
        let detail = p.detail.unwrap();
        assert!(detail.contains("certificate is not valid for any names"), "{detail}");
        let e = src.query(sql("SELECT 1"), limits(), ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("source_misconfigured", 502));
    }
    assert_eq!(server.request_count(), 0);
}

#[tokio::test]
async fn a_client_certificate_passes_the_check_of_a_server_that_needs_one() {
    for versions in [&[&rustls::version::TLS13][..], &[&rustls::version::TLS12][..]] {
        let server = FakeServer::start_tls(healthy(), acceptor_with(CERT, KEY, versions, Some(CLIENT_CA))).await;
        let src = source(cert_config(server.addr, CLIENT_CERT, CLIENT_KEY));
        let f = src.query(sql("SELECT 1"), limits(), ctx()).await.unwrap();
        assert_eq!(f.rows, 3);
        assert_eq!(src.state(), SourceState::Up);
        // 8.3: the user and the certificate header, and no key.
        for i in 0..server.request_count() {
            let r = server.request(i);
            assert_eq!(r.header("x-clickhouse-user"), Some("hune"));
            assert_eq!(r.header("x-clickhouse-ssl-certificate-auth"), Some("on"));
            assert_eq!(r.header("x-clickhouse-key"), None);
            assert_eq!(r.header("authorization"), None);
        }
    }
}

#[tokio::test]
async fn a_client_certificate_that_the_server_refuses_makes_the_source_misconfigured() {
    // 8.5: the alert comes in the handshake with TLS 1.2, and on the first read with TLS 1.3.
    for versions in [&[&rustls::version::TLS13][..], &[&rustls::version::TLS12][..]] {
        let server = FakeServer::start_tls(healthy(), acceptor_with(CERT, KEY, versions, Some(CLIENT_CA))).await;
        let src = source(cert_config(server.addr, OTHER_CLIENT_CERT, OTHER_CLIENT_KEY));
        let p = src.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{versions:?}");
        let detail = p.detail.unwrap();
        assert_eq!(detail, "The source refused the client certificate: the TLS alert unknown_ca.");
        let e = src.query(sql("SELECT 1"), limits(), ctx()).await.unwrap_err();
        assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_misconfigured", 502, false));
        assert_no_key_bytes(e.message(), OTHER_CLIENT_KEY);
        assert_eq!(server.request_count(), 0);
    }
}

#[tokio::test]
async fn a_server_that_needs_a_client_certificate_refuses_the_password_login() {
    for versions in [&[&rustls::version::TLS13][..], &[&rustls::version::TLS12][..]] {
        let server = FakeServer::start_tls(healthy(), acceptor_with(CERT, KEY, versions, Some(CLIENT_CA))).await;
        let src = source(tls_config(server.addr, CA, "clickhouse-test"));
        let p = src.probe().await;
        assert_eq!(p.state, SourceState::Misconfigured, "{versions:?}");
        assert_eq!(p.detail.unwrap(), "The source needs a client certificate: the TLS alert certificate_required.");
        assert_eq!(server.request_count(), 0);
    }
}

#[tokio::test]
async fn a_server_that_asks_for_no_certificate_still_checks_the_name_with_a_client_certificate() {
    // The client certificate changes nothing in the check of the server: a wrong name stops the connection.
    let server = FakeServer::start_tls(healthy(), acceptor_with(CERT, KEY, BOTH, None)).await;
    let mut cfg = cert_config(server.addr, CLIENT_CERT, CLIENT_KEY);
    cfg.tls = Some(SourceTls { ca_pem: CA.to_vec(), server_name: "wrong-name".into() });
    let p = source(cfg).probe().await;
    assert_eq!(p.state, SourceState::Misconfigured);
    assert!(p.detail.unwrap().contains("certificate not valid for name"));
    assert_eq!(server.request_count(), 0);
}

#[test]
fn setup_errors() {
    let b = || ResultMemoryBudget::new(1 << 30);
    let addr: std::net::SocketAddr = "127.0.0.1:8443".parse().unwrap();
    // https without ca_file: no system store is ever used.
    let mut cfg = config(addr);
    cfg.https = true;
    let e = ClickHouseSource::new(cfg, b()).unwrap_err();
    assert!(e.message().contains("tls"), "{e}");
    // http with ca_file.
    let mut cfg = config(addr);
    cfg.tls = Some(SourceTls { ca_pem: CA.to_vec(), server_name: "x".into() });
    assert!(ClickHouseSource::new(cfg, b()).is_err());
    // A PEM text with no certificate, and a broken one.
    for pem in [&b""[..], b"hello", b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n"] {
        let e = ClickHouseSource::new(tls_config(addr, pem, "x"), b()).unwrap_err();
        assert!(e.message().starts_with("ca_file"), "{e}");
    }
    // A name that is not a DNS name.
    let e = ClickHouseSource::new(tls_config(addr, CA, "not a name!"), b()).unwrap_err();
    assert!(e.message().contains("server_name"), "{e}");
    // A good one.
    assert!(ClickHouseSource::new(tls_config(addr, CA, "clickhouse-test"), b()).is_ok());
}

#[test]
fn other_setup_errors() {
    let b = || ResultMemoryBudget::new(1 << 30);
    let addr: std::net::SocketAddr = "127.0.0.1:8123".parse().unwrap();
    type Mutation = Box<dyn Fn(&mut hune_source::ClickHouseSourceConfig)>;
    let cases: Vec<(Mutation, &str)> = vec![
        (Box::new(|c| c.host.clear()), "host"),
        (Box::new(|c| c.port = 0), "port"),
        (Box::new(|c| c.user.clear()), "user"),
        (Box::new(|c| c.user = "a\nb".into()), "user"),
        (Box::new(|c| c.auth = hune_source::ClickHouseAuth::Password("a\r\nX: y".into())), "password"),
        (Box::new(|c| c.limits.max_concurrent = 0), "max_concurrent"),
        (Box::new(|c| c.limits.max_concurrent_per_subject = Some(0)), "max_concurrent_per_subject"),
        (Box::new(|c| c.limits.max_result_rows = 0), "max_result_rows"),
        (Box::new(|c| c.limits.max_result_bytes = 0), "max_result_bytes"),
        (Box::new(|c| c.limits.max_result_bytes = 1 << 32), "max_result_bytes"),
        (Box::new(|c| c.max_query_size = 0), "max_query_size"),
        (Box::new(|c| c.limits.max_execution_time = std::time::Duration::ZERO), "max_execution_time"),
        (Box::new(|c| c.limits.connect_timeout = std::time::Duration::ZERO), "connect_timeout"),
    ];
    for (mutate, key) in cases {
        let mut cfg = config(addr);
        mutate(&mut cfg);
        let e = ClickHouseSource::new(cfg, b()).unwrap_err();
        assert!(e.message().starts_with(key), "{key}: {e}");
        assert!(!e.message().contains("p4ss-secret"));
    }
}

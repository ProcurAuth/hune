// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the real client against the fake server, a tokio TCP server in the tests. They cover the login
//! (RD09), the link (RD10), the closed list of commands on the wire, the pools, the cancellation (8f.8,
//! 8f.10), the retry rule of 8f.5 and the caps on a real stream (RD12).

use std::sync::Arc;
use std::time::Duration;

use hune_core::redis::{InfoSection, Key, KeyLists, KeyPattern, PatternUse};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use crate::config::{RedisAccountCheck, RedisSourceConfig, RedisTlsMode};
use crate::redis::client::{WireClient, WireConn};
use crate::redis::command::{RedisCommand, Secret};
use crate::redis::conn::Io;
use crate::redis::errors::{Outcome, map_error};
use crate::redis::fake_server::{
    Action, FakeServer, Handler, handler, parse_command, parse_commands, replies, with_login,
};
use crate::redis::iface::{ConnectOptions, RedisClient, RedisError, RedisErrorClass, RedisLimit, Reply, ReplyCaps};

const CA: &[u8] = include_bytes!("../../tests/fixtures/tls/ca.pem");
const OTHER_CA: &[u8] = include_bytes!("../../tests/fixtures/tls/other-ca.pem");
const CERT: &[u8] = include_bytes!("../../tests/fixtures/tls/server.pem");
const KEY: &[u8] = include_bytes!("../../tests/fixtures/tls/server.key");

/// A random hex text, for a test password.
fn random_text() -> String {
    let mut b = [0u8; 12];
    getrandom::fill(&mut b).unwrap();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn acceptor(versions: &[&'static rustls::SupportedProtocolVersion]) -> TlsAcceptor {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(CERT).map(|c| c.unwrap()).collect();
    let key = PrivateKeyDer::from_pem_slice(KEY).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    TlsAcceptor::from(Arc::new(cfg))
}

fn both_versions() -> TlsAcceptor {
    acceptor(&[&rustls::version::TLS13, &rustls::version::TLS12])
}

fn options(port: u16, password: &str) -> ConnectOptions {
    ConnectOptions {
        host: "127.0.0.1".to_owned(),
        port,
        tls_mode: RedisTlsMode::Disable,
        tls_ca_pem: None,
        user: "hune_ro".to_owned(),
        password: Secret::new(password),
        max_idle: 4,
        connect_timeout: Duration::from_secs(5),
    }
}

fn tls_options(port: u16, password: &str, ca: &[u8]) -> ConnectOptions {
    ConnectOptions { tls_mode: RedisTlsMode::VerifyFull, tls_ca_pem: Some(ca.to_vec()), ..options(port, password) }
}

fn lists() -> KeyLists {
    KeyLists::new(vec![KeyPattern::parse("k:*", PatternUse::Keys).unwrap()], vec![])
}

fn key(text: &str) -> Key {
    lists().check(text.as_bytes(), false).unwrap()
}

fn info() -> RedisCommand {
    RedisCommand::Info { section: InfoSection::Server }
}

/// A server that logs in with the user `hune_ro` and the password, and answers each command with `+OK` unless
/// the inner handler says more.
fn login_server_handler(password: &str, inner: Handler) -> Handler {
    with_login("hune_ro", password, inner)
}

fn echo_handler() -> Handler {
    handler(|r| Action::Reply(replies::bulk(r.name().as_bytes())))
}

async fn client(options: ConnectOptions) -> WireClient {
    WireClient::connect(options).await.unwrap()
}

async fn run_one(client: &WireClient, conn: &mut WireConn, command: RedisCommand) -> Result<Reply, RedisError> {
    let mut r = client.run(conn, &[command], ReplyCaps::control()).await?;
    Ok(r.remove(0))
}

#[tokio::test]
async fn rd09_the_login_is_auth_with_the_user_and_the_password_and_nothing_before() {
    let pw = random_text();
    let server = FakeServer::start(login_server_handler(&pw, echo_handler())).await;
    let c = client(options(server.port(), &pw)).await;
    let mut conn = c.acquire().await.unwrap();
    assert_eq!(run_one(&c, &mut conn, info()).await.unwrap(), Reply::bulk(b"INFO"));
    let seen = server.requests();
    assert_eq!(seen[0].args, vec![b"AUTH".to_vec(), b"hune_ro".to_vec(), pw.clone().into_bytes()]);
    assert_eq!(seen[1].name(), "INFO");
    // No HELLO, no PING, no CLIENT: AUTH and the pipeline only.
    assert_eq!(seen.len(), 2);
    c.release(conn);
}

#[tokio::test]
async fn rd09_a_wrong_password_is_the_class_auth_with_the_prefix_wrongpass() {
    let pw = random_text();
    let server = FakeServer::start(login_server_handler(&pw, echo_handler())).await;
    let wrong = random_text();
    let c = client(options(server.port(), &wrong)).await;
    let e = c.acquire().await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Auth);
    assert_eq!(e.prefix.as_deref(), Some("WRONGPASS"));
    assert!(matches!(map_error(&e, &ReplyCaps::control()), Outcome::Misconfigured { .. }));
    // Neither the error nor the debug text of the options holds a password.
    for text in [format!("{e}"), format!("{e:?}"), format!("{:?}", options(server.port(), &wrong))] {
        assert!(!text.contains(&wrong) && !text.contains(&pw), "{text}");
    }
    // The server saw one AUTH and nothing else.
    assert_eq!(server.requests().len(), 1);
}

/// The refusal of the login follows 8f.4 (L2-10): `WRONGPASS` and `NOAUTH` are a refusal of the account
/// (misconfigured). Another error reply, or a close, is a fault of the moment (unavailable), for example at
/// `maxclients`. A reply of another type is a fault of the format (bad response). Before the fix each reply other
/// than `+OK` gave the class `Auth`, and so the state `misconfigured`, which stays until a probe passes.
#[tokio::test]
async fn rd09_a_reply_to_auth_is_mapped_by_its_type_and_its_prefix() {
    use RedisErrorClass::{Auth, Decode, Network};
    for (bytes, class) in [
        (replies::error("WRONGPASS invalid username-password pair or user is disabled."), Auth),
        (replies::error("NOAUTH x"), Auth),
        (replies::error("ERR AUTH <password> called without any password configured"), Network),
        (replies::error("ERR max number of clients reached"), Network),
        (replies::error("err lower case"), Network),
        (replies::error("LOADING Redis is loading the dataset in memory"), Network),
        (replies::simple("QUEUED"), Decode),
        (replies::simple("ok"), Decode),
        (replies::integer(1), Decode),
        (replies::bulk(b"OK"), Decode),
        (replies::null(), Decode),
        (b"_\r\n".to_vec(), Decode),
        (b"PONG\r\n".to_vec(), Decode),
        (b"*1\r\n+OK\r\n".to_vec(), Decode),
        (b"$99999999999\r\n".to_vec(), Decode),
    ] {
        let b = bytes.clone();
        let server = FakeServer::start(handler(move |_| Action::Reply(b.clone()))).await;
        let c = client(options(server.port(), "x")).await;
        let e = c.acquire().await.unwrap_err();
        assert_eq!(e.class, class, "{:?}", String::from_utf8_lossy(&bytes));
        let want = match class {
            Auth => "source_misconfigured",
            Network => "source_unavailable",
            _ => "source_bad_response",
        };
        let got = match map_error(&e, &ReplyCaps::control()) {
            Outcome::Misconfigured { .. } => "source_misconfigured",
            Outcome::Unavailable => "source_unavailable",
            Outcome::BadResponse => "source_bad_response",
            other => panic!("{other:?}"),
        };
        assert_eq!(got, want, "{:?}", String::from_utf8_lossy(&bytes));
    }
    // An error reply and then a close, as at `maxclients`: a fault of the moment.
    let server =
        FakeServer::start(handler(|_| Action::ReplyAndClose(replies::error("ERR max number of clients reached"))))
            .await;
    let e = client(options(server.port(), "x")).await.acquire().await.unwrap_err();
    assert_eq!((e.class, e.prefix.as_deref()), (Network, Some("ERR")));
    // A cut link is a fault of the link, not of the login.
    let server = FakeServer::start(handler(|_| Action::Close)).await;
    let c = client(options(server.port(), "x")).await;
    assert_eq!(c.acquire().await.unwrap_err().class, RedisErrorClass::Network);
}

#[tokio::test]
async fn a_pipeline_cannot_carry_the_login_command() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let login = RedisCommand::Auth { user: "other".into(), password: Secret::new("x") };
    let e = c.run(&mut conn, &[info(), login], ReplyCaps::control()).await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Decode);
    // Nothing went out: the server saw only the login of the connection.
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn rd10_the_test_ca_succeeds_over_tls() {
    let pw = random_text();
    for versions in [
        vec![&rustls::version::TLS13, &rustls::version::TLS12],
        vec![&rustls::version::TLS13],
        vec![&rustls::version::TLS12],
    ] {
        let server = FakeServer::start_tls(login_server_handler(&pw, echo_handler()), acceptor(&versions)).await;
        let c = client(tls_options(server.port(), &pw, CA)).await;
        let mut conn = c.acquire().await.unwrap();
        assert_eq!(run_one(&c, &mut conn, info()).await.unwrap(), Reply::bulk(b"INFO"));
        assert_eq!(server.requests()[0].name(), "AUTH");
    }
}

#[tokio::test]
async fn rd10_a_ca_that_did_not_sign_the_certificate_is_a_certificate_fault() {
    let server = FakeServer::start_tls(login_server_handler("p", echo_handler()), both_versions()).await;
    let c = client(tls_options(server.port(), "p", OTHER_CA)).await;
    let e = c.acquire().await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Certificate);
    assert!(matches!(map_error(&e, &ReplyCaps::control()), Outcome::Misconfigured { .. }));
    // The login never went out: the server saw no command.
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn rd10_the_name_of_the_host_is_checked_against_the_certificate() {
    // The certificate holds `clickhouse-test` and `127.0.0.1`. The server listens on 127.0.0.2, an address of the
    // loopback that the certificate does not hold: only the check of the name can fail, and it MUST.
    let loopback2 = std::net::IpAddr::from([127, 0, 0, 2]);
    let server = FakeServer::start_tls_at(loopback2, login_server_handler("p", echo_handler()), both_versions()).await;
    let mut o = tls_options(server.port(), "p", CA);
    o.host = "127.0.0.2".to_owned();
    let c = client(o).await;
    let e = c.acquire().await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Certificate, "{e:?}");
    assert!(matches!(map_error(&e, &ReplyCaps::control()), Outcome::Misconfigured { .. }));
    assert!(server.requests().is_empty(), "no login before the check of the name");
    // The right name: the IP address of the certificate.
    let server = FakeServer::start_tls(login_server_handler("p", echo_handler()), both_versions()).await;
    let c = client(tls_options(server.port(), "p", CA)).await;
    assert!(c.acquire().await.is_ok());
}

#[tokio::test]
async fn rd10_the_host_goes_in_sni_when_it_is_a_dns_name() {
    // An IP address never goes in SNI.
    let server = FakeServer::start_tls(login_server_handler("p", echo_handler()), both_versions()).await;
    let c = client(tls_options(server.port(), "p", CA)).await;
    c.acquire().await.unwrap();
    assert_eq!(server.server_names(), vec![None]);
    // The name `localhost`: the server listens on its first address. The certificate does not hold the name, so
    // the check of the name fails after the server saw the SNI.
    let first = tokio::net::lookup_host(("localhost", 0))
        .await
        .ok()
        .and_then(|mut a| a.next())
        .expect("the host resolves the name localhost");
    let server = FakeServer::start_tls_at(first.ip(), login_server_handler("p", echo_handler()), both_versions()).await;
    let mut o = tls_options(server.port(), "p", CA);
    o.host = "localhost".to_owned();
    let e = client(o).await.acquire().await.unwrap_err();
    assert_eq!(server.server_names(), vec![Some("localhost".to_owned())]);
    assert_eq!(e.class, RedisErrorClass::Certificate, "{e:?}");
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn rd10_verify_full_needs_a_valid_ca_list() {
    let mut o = tls_options(1, "p", CA);
    o.tls_ca_pem = None;
    assert_eq!(WireClient::connect(o).await.unwrap_err().class, RedisErrorClass::Certificate);
    let mut o = tls_options(1, "p", b"not a pem");
    o.tls_ca_pem = Some(b"not a pem".to_vec());
    assert_eq!(WireClient::connect(o).await.unwrap_err().class, RedisErrorClass::Certificate);
}

#[tokio::test]
async fn rd10_a_mode_that_does_not_match_the_port_gives_no_login() {
    // A TLS client to a plain server: no TLS reply.
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(tls_options(server.port(), "p", CA)).await;
    let e = c.acquire().await.unwrap_err();
    assert!(matches!(e.class, RedisErrorClass::Tls | RedisErrorClass::Network), "{e:?}");
    assert_ne!(map_error(&e, &ReplyCaps::control()), Outcome::BadResponse);
    // A plain client to a TLS server: the reply is a TLS record, not a reply of RESP (8f.4: 502), or a close.
    let server = FakeServer::start_tls(login_server_handler("p", echo_handler()), both_versions()).await;
    let c = client(options(server.port(), "p")).await;
    let e = c.acquire().await.unwrap_err();
    assert!(matches!(e.class, RedisErrorClass::Decode | RedisErrorClass::Network), "{e:?}");
    assert_ne!(e.class, RedisErrorClass::Auth);
}

#[tokio::test]
async fn a_refused_connection_is_a_fault_of_the_link() {
    // Bind a port and close it, so that nothing listens there.
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let c = client(options(port, "p")).await;
    let e = c.acquire().await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Network);
    assert_eq!(map_error(&e, &ReplyCaps::control()), Outcome::Unavailable);
}

#[tokio::test]
async fn the_connect_timeout_bounds_the_connection_and_the_login() {
    // The server accepts and never answers AUTH.
    let server = FakeServer::start(handler(|_| Action::Hang)).await;
    let mut o = options(server.port(), "p");
    o.connect_timeout = Duration::from_millis(300);
    let c = client(o).await;
    let started = std::time::Instant::now();
    let e = c.acquire().await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Timeout);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(map_error(&e, &ReplyCaps::control()), Outcome::Unavailable);
    // The connection closes with the timeout.
    assert!(server.wait_closed(1).await);
}

/// A listener that reads the login, then reads for 400 ms before it answers, and then answers each command.
/// It gives the bytes that came in the wait: a pipeline is written as one block before any reply.
#[tokio::test]
async fn a_pipeline_is_written_in_full_before_the_first_reply_is_read() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        loop {
            let mut chunk = [0u8; 1024];
            let n = s.read(&mut chunk).await.unwrap();
            buf.extend_from_slice(&chunk[..n]);
            if parse_command(&buf).unwrap().is_some() {
                break;
            }
        }
        s.write_all(b"+OK\r\n").await.unwrap();
        // No reply yet: collect what the client writes.
        let mut got = Vec::new();
        let waited = tokio::time::timeout(Duration::from_millis(400), async {
            loop {
                let mut chunk = [0u8; 4096];
                let n = s.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&chunk[..n]);
                if parse_commands(&got).is_ok_and(|c| c.len() == 5) {
                    break;
                }
            }
        })
        .await;
        let _ = waited;
        let commands = parse_commands(&got).unwrap();
        for _ in &commands {
            s.write_all(b":1\r\n").await.unwrap();
        }
        commands.len()
    });
    let c = client(options(port, "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let five = [RedisCommand::DbSize, info(), RedisCommand::DbSize, info(), RedisCommand::DbSize];
    let replies = c.run(&mut conn, &five, ReplyCaps::control()).await.unwrap();
    assert_eq!(replies, vec![Reply::Integer(1); 5]);
    assert_eq!(server.await.unwrap(), 5, "the five commands came before the first reply");
}

#[tokio::test]
async fn replies_come_in_the_order_of_the_commands_and_an_error_reply_is_a_value() {
    let server = FakeServer::start(login_server_handler(
        "p",
        handler(|r| match r.name().as_str() {
            "INFO" => Action::Reply(replies::bulk(b"v")),
            "DBSIZE" => Action::Reply(replies::integer(7)),
            _ => Action::Reply(replies::error("WRONGTYPE Operation against a key holding the wrong kind of value")),
        }),
    ))
    .await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let cmds = [info(), RedisCommand::Type { key: key("k:a") }, RedisCommand::DbSize];
    let r = c.run(&mut conn, &cmds, ReplyCaps::control()).await.unwrap();
    assert_eq!(r, vec![Reply::bulk(b"v"), Reply::error("WRONGTYPE"), Reply::Integer(7)]);
    // Each reply came in full: the connection goes back to the pool, also after an error reply (8f.8).
    c.release(conn);
    assert_eq!(c.idle(), 1);
}

#[tokio::test]
async fn the_pool_reuses_a_clean_connection_and_closes_the_others() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    // A clean connection goes back, and the next query uses it again: one login only.
    let mut conn = c.acquire().await.unwrap();
    run_one(&c, &mut conn, info()).await.unwrap();
    c.release(conn);
    assert_eq!(c.idle(), 1);
    let mut conn = c.acquire().await.unwrap();
    assert_eq!(c.idle(), 0);
    run_one(&c, &mut conn, info()).await.unwrap();
    assert_eq!(server.connections(), 1);
    assert_eq!(server.requests_named("AUTH").len(), 1);
    c.release(conn);
    // A dropped connection never goes back.
    let conn = c.acquire().await.unwrap();
    drop(conn);
    assert_eq!(c.idle(), 0);
    assert!(server.wait_closed(1).await);
    // `close_idle` closes the idle connections.
    let mut conn = c.acquire().await.unwrap();
    run_one(&c, &mut conn, info()).await.unwrap();
    c.release(conn);
    assert_eq!(c.idle(), 1);
    c.close_idle();
    assert_eq!(c.idle(), 0);
}

/// `close_idle` starts a new generation of the pool: a connection that a query held at that time is closed at
/// its release, and the next acquire opens a new connection with the login (8f.10, L1-06).
#[tokio::test]
async fn a_connection_held_across_close_idle_is_closed_at_its_release() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    run_one(&c, &mut conn, info()).await.unwrap();
    c.close_idle();
    c.release(conn);
    assert_eq!(c.idle(), 0, "the connection of the older generation is not kept");
    assert!(server.wait_closed(1).await);
    let mut conn = c.acquire().await.unwrap();
    run_one(&c, &mut conn, info()).await.unwrap();
    assert_eq!(server.connections(), 2);
    let names: Vec<String> = server.requests().iter().map(|r| r.name()).collect();
    assert_eq!(names, ["AUTH", "INFO", "AUTH", "INFO"]);
    // A connection of the new generation goes back as before.
    c.release(conn);
    assert_eq!(c.idle(), 1);
}

/// A client opens at most `max_concurrent` new connections in one second (8f.10, L2-09): a burst of queries that
/// each lose their connection (a cancel, a cap) opens them at that rate. Before the fix the burst opened each
/// connection at once.
#[tokio::test]
async fn a_burst_of_new_connections_opens_at_most_max_concurrent_in_one_second() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let mut o = options(server.port(), "p");
    o.max_idle = 2;
    let c = client(o).await.with_open_wait(Duration::from_secs(10));
    let started = std::time::Instant::now();
    let mut times = Vec::new();
    for _ in 0..6 {
        // Each connection is dropped, as by an abort: the next query needs a new one.
        let conn = c.acquire().await.unwrap();
        times.push(started.elapsed());
        drop(conn);
    }
    assert_eq!(server.connections(), 6);
    // The connections 3 and 4 wait for the second window, 5 and 6 for the third one.
    for (i, t) in times.iter().enumerate() {
        let window = Duration::from_secs((i / 2) as u64);
        assert!(*t + Duration::from_millis(20) >= window, "connection {i} opened at {t:?}");
    }
}

/// A query that needs a new connection past the rate waits within the wait of the client, and then gets the class
/// `Busy` (`503 source_busy`). The probe waits with no bound of its own and gets its connection.
#[tokio::test]
async fn a_query_past_the_rate_of_new_connections_gets_busy_and_the_probe_waits() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let mut o = options(server.port(), "p");
    o.max_idle = 1;
    let c = client(o).await.with_open_wait(Duration::from_millis(300));
    let started = std::time::Instant::now();
    drop(c.acquire().await.unwrap());
    let e = c.acquire().await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Busy);
    assert_eq!(map_error(&e, &ReplyCaps::control()), Outcome::Busy);
    assert_eq!(server.connections(), 1, "the refused query opened nothing");
    let conn = c.acquire_probe().await.unwrap();
    assert!(started.elapsed() >= Duration::from_millis(980), "{:?}", started.elapsed());
    assert_eq!(server.connections(), 2);
    drop(conn);
}

#[tokio::test]
async fn the_pool_keeps_at_most_max_idle_connections() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let mut o = options(server.port(), "p");
    o.max_idle = 2;
    let c = client(o).await;
    let mut conns = Vec::new();
    for _ in 0..4 {
        let mut conn = c.acquire().await.unwrap();
        run_one(&c, &mut conn, info()).await.unwrap();
        conns.push(conn);
    }
    for conn in conns {
        c.release(conn);
    }
    assert_eq!(c.idle(), 2);
    assert!(server.wait_closed(2).await, "the two connections above the cap are closed");
}

#[tokio::test]
async fn a_cancelled_request_never_goes_back_to_the_pool() {
    // The first command of the query gets no reply.
    let server = FakeServer::start(login_server_handler("p", handler(|_| Action::Hang))).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let r = tokio::time::timeout(Duration::from_millis(200), run_one(&c, &mut conn, info())).await;
    assert!(r.is_err(), "the deadline stops the call");
    // The caller still holds the connection and releases it: the client refuses to pool it, and closes it.
    c.release(conn);
    assert_eq!(c.idle(), 0);
    assert!(server.wait_closed(1).await, "the server sees the close");
    // The next query opens a new connection and logs in again.
    let conn = c.acquire().await.unwrap();
    assert_eq!(server.connections(), 2);
    drop(conn);
}

#[tokio::test]
async fn a_request_that_fails_never_goes_back_to_the_pool() {
    for bytes in [b"_\r\n".to_vec(), b"+OK\r\n+EXTRA\r\n".to_vec(), b"$5\r\nab".to_vec()] {
        let b = bytes.clone();
        let server = FakeServer::start(login_server_handler(
            "p",
            handler(
                move |_| {
                    if b.ends_with(b"ab") { Action::ReplyAndClose(b.clone()) } else { Action::Reply(b.clone()) }
                },
            ),
        ))
        .await;
        let c = client(options(server.port(), "p")).await;
        let mut conn = c.acquire().await.unwrap();
        let _ = run_one(&c, &mut conn, info()).await;
        c.release(conn);
        assert_eq!(c.idle(), 0, "{:?}", String::from_utf8_lossy(&bytes));
    }
}

#[tokio::test]
async fn an_idle_connection_that_the_server_closed_is_not_given_out() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    run_one(&c, &mut conn, info()).await.unwrap();
    c.release(conn);
    assert_eq!(c.idle(), 1);
    server.close_connections();
    assert!(server.wait_closed(1).await);
    // The check before the reuse sees the close. The next query opens a new connection.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut conn = c.acquire().await.unwrap();
    assert_eq!(server.connections(), 2);
    assert_eq!(run_one(&c, &mut conn, info()).await.unwrap(), Reply::bulk(b"INFO"));
}

/// RESP2 sends nothing without a command: an idle TLS connection with something to read is broken (8f.10,
/// L2-05). The server sends a `close_notify` on an idle pooled connection and keeps the socket open. Before the
/// fix the pool read the bytes of the alert as a session ticket, gave the connection out, and the query failed.
#[tokio::test]
async fn an_idle_tls_connection_with_a_close_notify_is_not_given_out() {
    let pw = random_text();
    for versions in [vec![&rustls::version::TLS13], vec![&rustls::version::TLS12]] {
        let inner = handler(|r| match r.name().as_str() {
            "DBSIZE" => Action::ReplyThenCloseNotify { delay: Duration::from_millis(300), bytes: replies::integer(5) },
            other => Action::Reply(replies::bulk(other.as_bytes())),
        });
        let server = FakeServer::start_tls(login_server_handler(&pw, inner), acceptor(&versions)).await;
        let c = client(tls_options(server.port(), &pw, CA)).await;
        // A clean TLS connection goes back to the pool and serves again: a session ticket keeps it usable.
        let mut conn = c.acquire().await.unwrap();
        assert_eq!(run_one(&c, &mut conn, info()).await.unwrap(), Reply::bulk(b"INFO"));
        c.release(conn);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut conn = c.acquire().await.unwrap();
        assert_eq!(server.connections(), 1, "the clean connection is reused");
        // The reply of DBSIZE, and 300 ms later a close_notify on the idle connection.
        assert_eq!(run_one(&c, &mut conn, RedisCommand::DbSize).await.unwrap(), Reply::Integer(5));
        c.release(conn);
        assert_eq!(c.idle(), 1);
        tokio::time::sleep(Duration::from_millis(800)).await;
        let mut conn = c.acquire().await.unwrap();
        assert_eq!(server.connections(), 2, "the pool closes the connection with the alert");
        assert_eq!(run_one(&c, &mut conn, info()).await.unwrap(), Reply::bulk(b"INFO"));
    }
}

fn dead_mock(reused: bool) -> WireConn {
    // The other end is dropped at once: a write fails before the first byte.
    let (ours, theirs) = tokio::io::duplex(1024);
    drop(theirs);
    WireConn::from_io(Io::Mock(ours), reused)
}

#[tokio::test]
async fn a_reused_connection_that_fails_before_the_first_byte_gets_one_new_start() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = dead_mock(true);
    let r = c.run(&mut conn, &[info()], ReplyCaps::control()).await.unwrap();
    assert_eq!(r, vec![Reply::bulk(b"INFO")]);
    // The server saw one new connection: the login, and the request one time.
    let names: Vec<String> = server.requests().iter().map(|r| r.name()).collect();
    assert_eq!(names, vec!["AUTH", "INFO"]);
    assert_eq!(server.connections(), 1);
    // The connection works now, and goes back to the pool.
    c.release(conn);
    assert_eq!(c.idle(), 1);
}

#[tokio::test]
async fn a_new_connection_that_fails_before_the_first_byte_gets_no_new_start() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = dead_mock(false);
    let e = c.run(&mut conn, &[info()], ReplyCaps::control()).await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Network);
    assert_eq!(server.connections(), 0);
    c.release(conn);
    assert_eq!(c.idle(), 0);
}

#[tokio::test]
async fn a_reused_connection_that_fails_after_the_first_byte_gets_no_new_start() {
    let server = FakeServer::start(login_server_handler("p", echo_handler())).await;
    let c = client(options(server.port(), "p")).await;
    // The peer reads the whole request and closes: the failure is after the write.
    let (ours, mut theirs) = tokio::io::duplex(4096);
    let peer = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        let n = theirs.read(&mut buf).await.unwrap();
        drop(theirs);
        n
    });
    let mut conn = WireConn::from_io(Io::Mock(ours), true);
    let e = c.run(&mut conn, &[info()], ReplyCaps::control()).await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Network);
    assert!(peer.await.unwrap() > 0);
    // The request never went to a second connection.
    assert_eq!(server.connections(), 0);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn a_new_start_that_cannot_log_in_is_the_error_of_the_login() {
    let server = FakeServer::start(login_server_handler("right", echo_handler())).await;
    let c = client(options(server.port(), "wrong")).await;
    let mut conn = dead_mock(true);
    let e = c.run(&mut conn, &[info()], ReplyCaps::control()).await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Auth);
    c.release(conn);
    assert_eq!(c.idle(), 0);
}

fn data_caps(value: u64) -> ReplyCaps {
    ReplyCaps::data(1 << 20, value)
}

async fn faulty_reply(bytes: Vec<u8>, caps: ReplyCaps) -> (RedisError, FakeServer) {
    let server =
        FakeServer::start(login_server_handler("p", handler(move |_| Action::ReplyAndClose(bytes.clone())))).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let e = c.run(&mut conn, &[info()], caps).await.unwrap_err();
    c.release(conn);
    assert_eq!(c.idle(), 0, "a faulty reply closes the connection");
    (e, server)
}

#[tokio::test]
async fn rd12_the_fake_server_cases_on_a_real_stream() {
    // A cut connection in a reply: the link.
    let (e, _s) = faulty_reply(b"*2\r\n$3\r\nabc\r\n".to_vec(), data_caps(100)).await;
    assert_eq!(e.class, RedisErrorClass::Network);
    assert_eq!(map_error(&e, &data_caps(100)), Outcome::Unavailable);
    // A reply of a type of RESP3.
    for bytes in [
        &b"_\r\n"[..],
        b"#t\r\n",
        b",1.5\r\n",
        b"(12\r\n",
        b"!3\r\nerr\r\n",
        b"=3\r\ntxt\r\n",
        b"%0\r\n",
        b"~0\r\n",
        b">0\r\n",
        b"|0\r\n",
    ] {
        let (e, _s) = faulty_reply(bytes.to_vec(), data_caps(100)).await;
        assert_eq!(map_error(&e, &data_caps(100)), Outcome::BadResponse, "{:?}", String::from_utf8_lossy(bytes));
    }
    // A bulk length above `max_value_bytes`: the limit, before the bytes.
    let (e, _s) = faulty_reply(b"$101\r\n".to_vec(), data_caps(100)).await;
    assert_eq!(e.limit, Some(RedisLimit::MaxValueBytes));
    assert_eq!(map_error(&e, &data_caps(100)), Outcome::Limit { name: "max_value_bytes", value: 100 });
    // An array count of 2^62.
    let (e, _s) = faulty_reply(b"*4611686018427387904\r\n".to_vec(), data_caps(100)).await;
    assert_eq!(map_error(&e, &data_caps(100)), Outcome::BadResponse);
    let (e, _s) = faulty_reply(b"*999999999999999999\r\n".to_vec(), data_caps(100)).await;
    assert_eq!(e.class, RedisErrorClass::Limit);
    // A depth of 5 levels.
    let (e, _s) = faulty_reply(b"*1\r\n*1\r\n*1\r\n*1\r\n*1\r\n:1\r\n".to_vec(), data_caps(100)).await;
    assert_eq!(map_error(&e, &data_caps(100)), Outcome::BadResponse);
    // MOVED, NOPERM and LOADING are replies, so the call gives them as values: the map reads the prefix.
    let server = FakeServer::start(login_server_handler(
        "p",
        handler(|r| match r.name().as_str() {
            "INFO" => Action::Reply(replies::error("MOVED 3999 127.0.0.1:6381")),
            "DBSIZE" => {
                Action::Reply(replies::error("NOPERM this user has no permissions to run the 'dbsize' command"))
            }
            _ => Action::Reply(replies::error("LOADING Redis is loading the dataset in memory")),
        }),
    ))
    .await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let cmds = [info(), RedisCommand::DbSize, RedisCommand::SlowlogGet { count: 1 }];
    let r = c.run(&mut conn, &cmds, ReplyCaps::control()).await.unwrap();
    let outcomes: Vec<Outcome> =
        r.into_iter().map(|reply| map_error(&reply.into_result().unwrap_err(), &ReplyCaps::control())).collect();
    assert!(matches!(outcomes[0], Outcome::Misconfigured { .. }));
    assert_eq!(outcomes[1], Outcome::AccessDenied);
    assert_eq!(outcomes[2], Outcome::Unavailable);
}

/// The replies of one pipeline share one cap: `max_result_bytes` plus 65,536 bytes (8f.7, L2-02). 64 bulk strings
/// of 1 MiB under the caps `data(1 MiB, 1 MiB)` stop at the second one, on a real stream.
#[tokio::test]
async fn the_replies_of_one_pipeline_share_the_cap_of_max_result_bytes() {
    let big = replies::bulk(&vec![b'v'; 1 << 20]);
    let server = FakeServer::start(login_server_handler("p", handler(move |_| Action::Reply(big.clone())))).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let commands: Vec<RedisCommand> =
        (0..64).map(|_| RedisCommand::GetRange { key: key("k:a"), end: 1 << 20 }).collect();
    let caps = ReplyCaps::data(1 << 20, 1 << 20);
    let e = c.run(&mut conn, &commands, caps).await.unwrap_err();
    assert_eq!((e.class, e.limit), (RedisErrorClass::Limit, Some(RedisLimit::MaxResultBytes)));
    assert_eq!(map_error(&e, &caps), Outcome::Limit { name: "max_result_bytes", value: 1 << 20 });
    c.release(conn);
    assert_eq!(c.idle(), 0, "the connection of a pipeline above its cap is closed");
    // One reply of 1 MiB in a pipeline of its own passes.
    let mut conn = c.acquire().await.unwrap();
    let r = c.run(&mut conn, &commands[..1], caps).await.unwrap();
    assert_eq!(r[0].as_bytes().map(<[u8]>::len), Some(1 << 20));
}

#[tokio::test]
async fn a_slow_reply_is_cut_by_the_deadline_and_the_server_sees_the_close() {
    let server = FakeServer::start(login_server_handler(
        "p",
        handler(|_| Action::Drip { chunk: 1, delay: Duration::from_millis(100), bytes: replies::bulk(&[b'x'; 200]) }),
    ))
    .await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let started = std::time::Instant::now();
    let r = tokio::time::timeout(Duration::from_millis(300), run_one(&c, &mut conn, info())).await;
    assert!(r.is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(conn);
    assert!(server.wait_closed(1).await);
}

#[tokio::test]
async fn a_cursor_that_never_ends_is_a_loop_of_the_caller_not_of_the_client() {
    // The server answers each SCAN with the cursor 1 and one key. The client gives each reply as it is: the
    // step cap of the plan (exec.rs) stops the walk.
    let server =
        FakeServer::start(login_server_handler("p", handler(|_| Action::Reply(replies::scan("1", &[b"k:1"]))))).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let scan = RedisCommand::Scan {
        cursor: 0,
        pattern: KeyPattern::parse("k:*", PatternUse::Keys).unwrap(),
        count: 10,
        key_type: None,
    };
    for _ in 0..50 {
        let r = c.run(&mut conn, std::slice::from_ref(&scan), data_caps(100)).await.unwrap();
        assert_eq!(r[0], Reply::Array(vec![Reply::bulk(b"1"), Reply::Array(vec![Reply::bulk(b"k:1")])]));
    }
    // One connection carried the 50 steps.
    assert_eq!(server.connections(), 1);
    // A reply that holds a command with the same walk, on the wire: the SCAN of the server has the closed form.
    let seen = server.requests_named("SCAN");
    assert_eq!(seen.len(), 50);
    assert_eq!(seen[0].args, [&b"SCAN"[..], b"0", b"MATCH", b"k:*", b"COUNT", b"10"].map(<[u8]>::to_vec));
}

#[tokio::test]
async fn the_closed_list_of_commands_on_the_wire() {
    // A run of each form: the server sees each name in the list of 8f.5, and nothing else.
    let server = FakeServer::start(login_server_handler("p", handler(|_| Action::Reply(replies::null())))).await;
    let c = client(options(server.port(), "p")).await;
    let mut conn = c.acquire().await.unwrap();
    let k = key("k:a");
    let pattern = KeyPattern::parse("k:*", PatternUse::Keys).unwrap();
    let all = vec![
        info(),
        RedisCommand::DbSize,
        RedisCommand::SlowlogGet { count: 3 },
        RedisCommand::Scan { cursor: 0, pattern, count: 5, key_type: None },
        RedisCommand::Type { key: k.clone() },
        RedisCommand::Pttl { key: k.clone() },
        RedisCommand::GetRange { key: k.clone(), end: 10 },
        RedisCommand::HmGet { key: k.clone(), fields: vec![bytes::Bytes::from_static(b"f")] },
        RedisCommand::HScan { key: k.clone(), cursor: 0, count: 5 },
        RedisCommand::LRange { key: k.clone(), start: 0, stop: 9 },
        RedisCommand::SScan { key: k.clone(), cursor: 0, count: 5 },
        RedisCommand::ZRange { key: k, stop: 9, rev: false },
        RedisCommand::AclGetUser { user: "hune_ro".into() },
    ];
    for chunk in all.chunks(5) {
        c.run(&mut conn, chunk, ReplyCaps::control()).await.unwrap();
    }
    let mut names: Vec<String> = server.requests().iter().map(|r| r.name()).collect();
    // The name of a command with a subcommand is its first word on the wire.
    names.dedup();
    let expected_first_words: Vec<String> = [
        "AUTH", "INFO", "DBSIZE", "SLOWLOG", "SCAN", "TYPE", "PTTL", "GETRANGE", "HMGET", "HSCAN", "LRANGE", "SSCAN",
        "ZRANGE", "ACL",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    assert_eq!(names, expected_first_words);
    // Each name is an item of the constant, in the form that the encoder writes.
    for r in server.requests() {
        let words = match r.name().as_str() {
            "SLOWLOG" => format!("SLOWLOG {}", r.arg(1)),
            "ACL" => format!("ACL {}", r.arg(1)),
            other => other.to_owned(),
        };
        assert!(crate::redis::COMMAND_NAMES.contains(&words.as_str()), "{words}");
    }
}

#[tokio::test]
async fn the_options_come_from_the_configuration_of_the_block() {
    use hune_core::ids::SourceId;
    let pw = random_text();
    let config = RedisSourceConfig {
        id: SourceId::parse("cache").unwrap(),
        label: "Cache".into(),
        host: "redis.internal".into(),
        port: 6380,
        tls_mode: RedisTlsMode::VerifyFull,
        tls_ca_pem: Some(CA.to_vec()),
        user: "hune_ro".into(),
        password: pw.clone(),
        account_check: RedisAccountCheck::Acl,
        key_lists: lists(),
        max_value_bytes: 1 << 16,
        max_scan_steps: 100,
        scan_count: 100,
        limits: crate::SourceLimits {
            connect_timeout: Duration::from_secs(3),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 1000,
            max_result_bytes: 1 << 20,
            max_concurrent: 8,
            queue_wait: Duration::from_secs(1),
            max_concurrent_per_subject: None,
        },
    };
    let o = ConnectOptions::from_config(&config);
    assert_eq!((o.host.as_str(), o.port, o.max_idle, o.user.as_str()), ("redis.internal", 6380, 8, "hune_ro"));
    assert_eq!(o.connect_timeout, Duration::from_secs(3));
    assert!(!format!("{o:?}").contains(&pw));
    assert!(!format!("{config:?}").contains(&pw));
}

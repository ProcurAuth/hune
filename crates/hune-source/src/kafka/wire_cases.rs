// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the real client against the fake broker, a tokio TCP server in the tests. They cover the
//! closed list of requests (KF20), the closed list of brokers (KF18), K0, the login (KF09) and the link
//! (KF10). They also cover the pools, the cancellation (8c.8, 8c.10) and the reads of a Fetch answer.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use tokio_rustls::TlsAcceptor;

use crate::config::{KafkaBroker, KafkaIsolation, KafkaSaslMechanism, KafkaTlsMode};
use crate::kafka::api::OPERATIONS_UNKNOWN;
use crate::kafka::api::testenc::{self, B, FP, P, T};
use crate::kafka::batch::testbatch::{self, rec};
use crate::kafka::client::WireClient;
use crate::kafka::fake_broker::{Action, FakeBroker, Handler, Request, handler};
use crate::kafka::iface::{
    BrokerId, ConnectOptions, FetchCaps, FetchPartition, FetchRequest, KafkaClient, KafkaErrorClass,
    ListOffsetsPartition, ListOffsetsRequest, PartitionData,
};
use crate::kafka::sasl::{base64_decode, base64_encode};
use crate::kafka::wire::{API_KEYS, ApiKey};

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

fn read_only() -> i32 {
    (1 << 3) | (1 << 8)
}

/// What a healthy broker answers. `port` is the port of the broker, which the answers announce.
#[derive(Clone)]
struct Healthy {
    port: Arc<AtomicU16>,
    /// The leader of partition 1 of `orders`.
    leader_of_1: i32,
    fetch_records: Arc<Mutex<Vec<u8>>>,
    aborted: Arc<Mutex<Vec<(i64, i64)>>>,
}

impl Healthy {
    fn new() -> Healthy {
        Healthy {
            port: Arc::new(AtomicU16::new(0)),
            leader_of_1: 1,
            fetch_records: Arc::new(Mutex::new(Vec::new())),
            aborted: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn handler(&self) -> Handler {
        let h = self.clone();
        handler(move |r| {
            let port = i32::from(h.port.load(Ordering::SeqCst));
            let key = ApiKey::from_code(r.api_key);
            Action::Answer(match key {
                Some(ApiKey::ApiVersions) => testenc::api_versions(0, &testenc::good_ranges()),
                Some(ApiKey::SaslHandshake) => testenc::sasl_handshake(0, &["PLAIN", "SCRAM-SHA-256", "SCRAM-SHA-512"]),
                Some(ApiKey::SaslAuthenticate) => testenc::sasl_authenticate(0, None, b"", 0),
                Some(ApiKey::Metadata) => testenc::metadata(
                    &[B(1, "127.0.0.1", port)],
                    &[T(0, "orders", vec![P(0, 0, 1), P(0, 1, h.leader_of_1)], read_only())],
                    0,
                ),
                Some(ApiKey::ListOffsets) => testenc::list_offsets(&[("orders", vec![(0, 0, -1, 10), (1, 0, -1, 20)])]),
                Some(ApiKey::Fetch) => {
                    let records = h.fetch_records.lock().unwrap().clone();
                    let aborted = h.aborted.lock().unwrap().clone();
                    testenc::fetch(
                        0,
                        0,
                        &[FP {
                            topic: "orders",
                            partition: 0,
                            error: 0,
                            high: 100,
                            aborted: Some(aborted),
                            records: if records.is_empty() { None } else { Some(records) },
                        }],
                    )
                }
                Some(ApiKey::FindCoordinator) => testenc::find_coordinator(0, 1, "127.0.0.1", port),
                Some(ApiKey::OffsetFetch) => testenc::offset_fetch(&[("orders", vec![(0, 7, 0), (1, -1, 0)])], 0),
                Some(ApiKey::DescribeGroups) => testenc::describe_groups(&[(0, "billing", 1 << 8)]),
                None => return Action::Close,
            })
        })
    }

    async fn start(&self) -> FakeBroker {
        let b = FakeBroker::start(self.handler()).await;
        self.port.store(b.addr.port(), Ordering::SeqCst);
        b
    }
}

fn options(brokers: Vec<KafkaBroker>) -> ConnectOptions {
    ConnectOptions {
        brokers,
        tls_mode: KafkaTlsMode::Disable,
        tls_ca_pem: None,
        sasl_mechanism: KafkaSaslMechanism::None,
        user: None,
        password: None,
        client_id: "hune-test".to_owned(),
        isolation: KafkaIsolation::ReadCommitted,
        max_idle: 4,
        connect_timeout: Duration::from_secs(5),
    }
}

async fn client(broker: &FakeBroker) -> WireClient {
    WireClient::connect(options(vec![broker.broker()])).await.unwrap()
}

fn orders() -> Vec<String> {
    vec!["orders".to_owned()]
}

fn caps() -> FetchCaps {
    FetchCaps { max_answer_bytes: 1 << 20 }
}

fn fetch_request(offset: i64) -> FetchRequest {
    FetchRequest {
        max_bytes: 1 << 20,
        partitions: vec![FetchPartition {
            topic: "orders".to_owned(),
            partition: 0,
            fetch_offset: offset,
            max_bytes: 1 << 20,
        }],
    }
}

// ---- KF20: the closed list of requests ----

#[tokio::test]
async fn kf20_each_request_has_a_key_of_the_table_its_version_and_the_client_id() {
    let h = Healthy::new();
    *h.fetch_records.lock().unwrap() = testbatch::encode(&testbatch::batch(0, vec![rec(0, None, Some("v"))]));
    let broker = h.start().await;
    let c = client(&broker).await;
    c.metadata(&orders(), true).await.unwrap();
    c.list_offsets(
        BrokerId(0),
        ListOffsetsRequest {
            partitions: (0..2)
                .map(|partition| ListOffsetsPartition { topic: "orders".to_owned(), partition, timestamp: -2 })
                .collect(),
        },
    )
    .await
    .unwrap();
    c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap();
    c.find_coordinator("billing").await.unwrap();
    c.offset_fetch(BrokerId(0), "billing", &[("orders".to_owned(), vec![0, 1])]).await.unwrap();
    c.describe_groups(&["billing".to_owned()]).await.unwrap();
    c.api_versions().await.unwrap();

    let seen = broker.requests();
    assert!(seen.len() >= 8);
    for r in &seen {
        let key = ApiKey::from_code(r.api_key).unwrap_or_else(|| panic!("a key outside the table: {}", r.api_key));
        assert!(API_KEYS.contains(&r.api_key));
        assert_eq!(r.version, key.version(), "{}", key.name());
        assert_eq!(r.client_id.as_deref(), Some("hune-test"));
    }
    // The first request of each connection is ApiVersions.
    let mut first: HashMap<usize, i16> = HashMap::new();
    for r in &seen {
        first.entry(r.connection).or_insert(r.api_key);
    }
    assert!(first.values().all(|k| *k == 18), "{first:?}");
    // Each Metadata request has `allow_auto_topic_creation` = false: the byte after the topics.
    for r in broker.requests_of(3) {
        // [topic count 4][name len 2 + "orders" 6] then three flags.
        let flags = &r.body[4 + 2 + 6..];
        assert_eq!(flags, [0, 1, 1], "allow_auto_topic_creation, cluster ops, topic ops");
    }
    // No Fetch request holds a group, a session or a wait: replica -1, max_wait 0, min_bytes 1, session 0 / -1.
    for r in broker.requests_of(1) {
        assert_eq!(&r.body[..4], &(-1i32).to_be_bytes());
        assert_eq!(&r.body[4..8], &0i32.to_be_bytes());
        assert_eq!(&r.body[8..12], &1i32.to_be_bytes());
        assert_eq!(&r.body[17..21], &0i32.to_be_bytes());
        assert_eq!(&r.body[21..25], &(-1i32).to_be_bytes());
    }
}

// ---- KF18 and the closed list of brokers ----

#[tokio::test]
async fn kf18_a_broker_address_that_the_list_does_not_hold_has_no_item_and_is_never_dialled() {
    let h = Healthy::new();
    let broker = h.start().await;
    // The broker announces 127.0.0.1:<port>. The list holds `localhost` with the same port.
    let list = vec![KafkaBroker { host: "localhost".to_owned(), port: broker.addr.port() }];
    let c = WireClient::connect(options(list)).await.unwrap();
    // The client connects to the item of the list (localhost). It is the same machine.
    let md = c.metadata(&orders(), false).await.unwrap();
    assert_eq!(md.brokers[0].listed, None);
    assert_eq!(md.unlisted(), [format!("127.0.0.1:{}", broker.addr.port())]);
    assert_eq!(md.broker_of(1), None);
    let connections = broker.connections();
    // The coordinator is at an address that the list lacks: an Address error, and no new connection.
    let e = c.find_coordinator("billing").await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Address);
    assert_eq!(broker.connections(), connections);
    // A broker id outside the list is an Address error with no request.
    let e = c.list_offsets(BrokerId(5), ListOffsetsRequest { partitions: vec![] }).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Address);
    assert_eq!(broker.connections(), connections);
}

#[tokio::test]
async fn the_metadata_answer_gives_the_item_of_each_listed_broker() {
    let h = Healthy::new();
    let broker = h.start().await;
    let c = client(&broker).await;
    let md = c.metadata(&orders(), false).await.unwrap();
    assert_eq!(md.brokers[0].listed, Some(BrokerId(0)));
    assert!(md.unlisted().is_empty());
    assert_eq!(md.broker_of(1), Some(BrokerId(0)));
}

#[tokio::test]
async fn a_request_that_needs_no_broker_goes_to_the_next_item_after_a_link_fault() {
    let h = Healthy::new();
    let broker = h.start().await;
    // The first item is a closed port.
    let dead = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().port()
    };
    let list = vec![KafkaBroker { host: "127.0.0.1".to_owned(), port: dead }, broker.broker()];
    let c = WireClient::connect(options(list)).await.unwrap();
    let md = c.metadata(&orders(), false).await.unwrap();
    assert_eq!(md.brokers[0].listed, Some(BrokerId(1)));
    // A request to the item that is down fails with a link fault.
    let e = c.list_offsets(BrokerId(0), ListOffsetsRequest { partitions: vec![] }).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Network);
}

// ---- K0 ----

#[tokio::test]
async fn k0_a_range_without_a_version_stops_the_connection_with_the_code_35_and_api_versions_shows_it() {
    let h = Healthy::new();
    let base = h.handler();
    let h2 = handler(move |r| {
        if r.api_key == 18 {
            // Fetch (key 1) tops at 10, below the version 11.
            let ranges: Vec<(i16, i16, i16)> = testenc::good_ranges()
                .into_iter()
                .map(|(k, lo, hi)| if k == 1 { (k, lo, 10) } else { (k, lo, hi) })
                .collect();
            return Action::Answer(testenc::api_versions(0, &ranges));
        }
        base(r)
    });
    let broker = FakeBroker::start(h2).await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(35)));
    // The request after ApiVersions never went out.
    assert!(broker.requests_of(3).is_empty());
    // `api_versions` gives the ranges, and the check K0 reads them.
    let a = c.api_versions().await.unwrap();
    assert!(crate::kafka::probe::check_k0(&a).is_err());
}

#[tokio::test]
async fn an_answer_to_api_versions_with_the_code_35_stops_the_connection() {
    let broker = FakeBroker::start(handler(|_| Action::Answer(vec![0, 35, 0, 0, 0, 0]))).await;
    let c = client(&broker).await;
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(35)));
}

// ---- Faults of the framing ----

#[tokio::test]
async fn a_wrong_correlation_id_is_a_decode_fault() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| match base(r) {
        Action::Answer(b) if r.api_key == 3 => Action::AnswerWithId(r.correlation_id + 1, b),
        other => other,
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Decode);
    assert!(e.detail.contains("correlation"), "{}", e.detail);
}

#[tokio::test]
async fn the_size_prefix_is_checked_before_the_body_is_read() {
    // An answer with the size 100 MiB: the client stops at once. The broker sends no body.
    let broker = FakeBroker::start(handler(|r| {
        if r.api_key == 18 {
            Action::Answer(testenc::api_versions(0, &testenc::good_ranges()))
        } else {
            Action::Raw((100i32 << 20).to_be_bytes().to_vec())
        }
    }))
    .await;
    let c = client(&broker).await;
    let started = std::time::Instant::now();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Decode);
    assert!(started.elapsed() < Duration::from_secs(2));
    // A size below 4 and a negative size.
    for size in [3i32, 0, -1] {
        let broker = FakeBroker::start(handler(move |r| {
            if r.api_key == 18 {
                Action::Answer(testenc::api_versions(0, &testenc::good_ranges()))
            } else {
                Action::Raw(size.to_be_bytes().to_vec())
            }
        }))
        .await;
        let c = client(&broker).await;
        let e = c.metadata(&orders(), false).await.unwrap_err();
        assert_eq!(e.class, KafkaErrorClass::Decode, "{size}");
    }
}

#[tokio::test]
async fn a_body_that_breaks_the_layout_is_a_decode_fault() {
    let h = Healthy::new();
    let base = h.handler();
    let broker =
        FakeBroker::start(handler(move |r| if r.api_key == 3 { Action::Answer(vec![1, 2, 3]) } else { base(r) })).await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    assert_eq!(c.metadata(&orders(), false).await.unwrap_err().class, KafkaErrorClass::Decode);
}

#[tokio::test]
async fn a_broker_that_closes_the_link_gives_a_network_fault() {
    let broker = FakeBroker::start(handler(|r| if r.api_key == 18 { Action::Close } else { Action::Hang })).await;
    let c = client(&broker).await;
    assert_eq!(c.metadata(&orders(), false).await.unwrap_err().class, KafkaErrorClass::Network);
}

#[tokio::test]
async fn a_connection_that_does_not_complete_in_connect_timeout_is_a_network_fault() {
    let broker = FakeBroker::start(handler(|_| Action::Hang)).await;
    let mut o = options(vec![broker.broker()]);
    o.connect_timeout = Duration::from_millis(150);
    let c = WireClient::connect(o).await.unwrap();
    let started = std::time::Instant::now();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Network);
    assert!(started.elapsed() < Duration::from_secs(2));
}

// ---- KF12: a partition with no leader ----

#[tokio::test]
async fn kf12_the_client_gives_a_leader_of_minus_one_as_it_is() {
    let mut h = Healthy::new();
    h.leader_of_1 = -1;
    let broker = h.start().await;
    let c = client(&broker).await;
    let md = c.metadata(&orders(), false).await.unwrap();
    assert_eq!(md.topics[0].partitions[1].leader, -1);
    assert_eq!(md.topics[0].partitions[0].leader, 1);
    // The partitions with a leader work: ListOffsets goes to the broker of node 1.
    let broker_id = md.broker_of(md.topics[0].partitions[0].leader).unwrap();
    let a = c
        .list_offsets(
            broker_id,
            ListOffsetsRequest {
                partitions: (0..2)
                    .map(|partition| ListOffsetsPartition { topic: "orders".to_owned(), partition, timestamp: -1 })
                    .collect(),
            },
        )
        .await
        .unwrap();
    assert_eq!(a.topics[0].1[0].offset, 10);
    assert_eq!(md.broker_of(-1), None);
}

// ---- The login: PLAIN, SCRAM (KF09) ----

fn login_options(broker: &FakeBroker, mechanism: KafkaSaslMechanism, password: &str) -> ConnectOptions {
    let mut o = options(vec![broker.broker()]);
    o.sasl_mechanism = mechanism;
    o.user = Some("hune_ro".to_owned());
    o.password = Some(password.to_owned());
    o
}

#[tokio::test]
async fn kf09_plain_sends_the_message_of_rfc_4616_after_the_handshake() {
    let password = random_text();
    let h = Healthy::new();
    let broker = h.start().await;
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::Plain, &password)).await.unwrap();
    c.metadata(&orders(), false).await.unwrap();
    let keys: Vec<i16> = broker.requests().iter().map(|r| r.api_key).collect();
    assert_eq!(keys, [18, 17, 36, 3]);
    let handshake = &broker.requests_of(17)[0];
    assert_eq!(&handshake.body[2..], b"PLAIN");
    let auth = &broker.requests_of(36)[0];
    // [bytes length 4] then \0 user \0 password.
    assert_eq!(&auth.body[4..], format!("\0hune_ro\0{password}").as_bytes());
    // A second request on the same connection sends no second login.
    c.metadata(&orders(), false).await.unwrap();
    assert_eq!(broker.requests_of(36).len(), 1);
    assert_eq!(broker.connections(), 1);
}

#[tokio::test]
async fn kf09_a_refused_login_gives_the_code_58_and_a_refused_mechanism_the_code_33() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| match r.api_key {
        36 => Action::Answer(testenc::sasl_authenticate(58, Some("secret detail of the broker"), b"", 0)),
        _ => base(r),
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::Plain, "x")).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(58)));
    assert!(!format!("{e:?}").contains("secret detail"));
    // The handshake answer with the code 33.
    let broker = FakeBroker::start(handler(|r| match r.api_key {
        17 => Action::Answer(testenc::sasl_handshake(33, &["GSSAPI"])),
        _ => Action::Answer(testenc::api_versions(0, &testenc::good_ranges())),
    }))
    .await;
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::ScramSha256, "x")).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(33)));
}

#[tokio::test]
async fn a_login_without_a_user_is_an_auth_fault_before_any_request() {
    let broker = Healthy::new().start().await;
    let mut o = login_options(&broker, KafkaSaslMechanism::Plain, "x");
    o.user = None;
    let c = WireClient::connect(o).await.unwrap();
    assert_eq!(c.metadata(&orders(), false).await.unwrap_err().class, KafkaErrorClass::Auth);
}

/// A SCRAM server for the tests, written from RFC 5802 and independent of the client code.
struct ScramServer {
    password: String,
    iterations: u32,
    /// What the server sends as the signature: the real one, or a wrong one.
    wrong_signature: bool,
    /// The first message of the client and the first message of the server, for each connection.
    state: Mutex<HashMap<usize, (String, String)>>,
}

fn hmac256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).unwrap();
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

impl ScramServer {
    fn answer(&self, r: &Request) -> Action {
        // The body of SaslAuthenticate: an int32 length and the bytes.
        let msg = String::from_utf8(r.body[4..].to_vec()).unwrap();
        let mut state = self.state.lock().unwrap();
        if let Some(bare) = msg.strip_prefix("n,,") {
            let cnonce = bare.split(',').find_map(|p| p.strip_prefix("r=")).unwrap().to_owned();
            let first = format!("r={cnonce}SERVERPART,s={},i={}", base64_encode(b"saltsaltsalt"), self.iterations);
            state.insert(r.connection, (bare.to_owned(), first.clone()));
            return Action::Answer(testenc::sasl_authenticate(0, None, first.as_bytes(), 0));
        }
        let (bare, first) = state.get(&r.connection).unwrap().clone();
        let proof_at = msg.rfind(",p=").unwrap();
        let without_proof = &msg[..proof_at];
        let proof = base64_decode(&msg[proof_at + 3..]).unwrap();
        let auth_message = format!("{bare},{first},{without_proof}");
        let salted =
            crate::kafka::sasl::pbkdf2_sha256_for_tests(self.password.as_bytes(), b"saltsaltsalt", self.iterations);
        let client_key = hmac256(&salted, b"Client Key");
        let stored = Sha256::digest(&client_key).to_vec();
        let signature = hmac256(&stored, auth_message.as_bytes());
        let expected: Vec<u8> = client_key.iter().zip(&signature).map(|(a, b)| a ^ b).collect();
        if proof != expected {
            return Action::Answer(testenc::sasl_authenticate(58, Some("Authentication failed"), b"", 0));
        }
        let server_key = hmac256(&salted, b"Server Key");
        let mut sig = hmac256(&server_key, auth_message.as_bytes());
        if self.wrong_signature {
            sig[0] ^= 1;
        }
        let v = format!("v={}", base64_encode(&sig));
        Action::Answer(testenc::sasl_authenticate(0, None, v.as_bytes(), 0))
    }
}

async fn scram_broker(server: Arc<ScramServer>) -> FakeBroker {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| if r.api_key == 36 { server.answer(r) } else { base(r) })).await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    broker
}

#[tokio::test]
async fn kf09_scram_sha_256_logs_in_and_checks_the_server_signature() {
    let password = random_text();
    let server = Arc::new(ScramServer {
        password: password.clone(),
        iterations: 4096,
        wrong_signature: false,
        state: Mutex::default(),
    });
    let broker = scram_broker(server).await;
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::ScramSha256, &password)).await.unwrap();
    c.metadata(&orders(), false).await.unwrap();
    let keys: Vec<i16> = broker.requests().iter().map(|r| r.api_key).collect();
    assert_eq!(keys, [18, 17, 36, 36, 3]);
    assert_eq!(&broker.requests_of(17)[0].body[2..], b"SCRAM-SHA-256");
    // The first message has the GS2 header and a nonce of 24 random bytes in base64 (32 characters).
    let first = String::from_utf8(broker.requests_of(36)[0].body[4..].to_vec()).unwrap();
    assert!(first.starts_with("n,,n=hune_ro,r="), "{first}");
    assert_eq!(first.len(), "n,,n=hune_ro,r=".len() + 32);
}

#[tokio::test]
async fn kf09_a_wrong_password_gives_the_code_58() {
    let server = Arc::new(ScramServer {
        password: random_text(),
        iterations: 4096,
        wrong_signature: false,
        state: Mutex::default(),
    });
    let broker = scram_broker(server).await;
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::ScramSha256, &random_text())).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(58)));
}

#[tokio::test]
async fn kf09_a_server_signature_that_does_not_verify_fails_the_login() {
    let password = random_text();
    let server = Arc::new(ScramServer {
        password: password.clone(),
        iterations: 4096,
        wrong_signature: true,
        state: Mutex::default(),
    });
    let broker = scram_broker(server).await;
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::ScramSha256, &password)).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Auth);
    assert!(broker.requests_of(3).is_empty());
}

#[tokio::test]
async fn kf09_an_iteration_count_outside_the_range_fails_the_login() {
    let password = random_text();
    let server = Arc::new(ScramServer {
        password: password.clone(),
        iterations: 100,
        wrong_signature: false,
        state: Mutex::default(),
    });
    let broker = scram_broker(server).await;
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::ScramSha256, &password)).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Auth);
    assert!(e.detail.contains("iteration"), "{}", e.detail);
}

#[tokio::test]
async fn l2_09_an_iteration_count_above_65536_is_refused_before_the_derivation() {
    for count in [65_537u32, 1_000_000] {
        let password = random_text();
        let server = Arc::new(ScramServer {
            password: password.clone(),
            iterations: count,
            wrong_signature: false,
            state: Mutex::default(),
        });
        let broker = scram_broker(server).await;
        let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::ScramSha256, &password)).await.unwrap();
        let e = c.metadata(&orders(), false).await.unwrap_err();
        assert_eq!(e.class, KafkaErrorClass::Auth, "{count}");
        assert!(e.detail.contains("iteration"), "{}", e.detail);
        // Only the first SCRAM message went to the broker: the count is refused before the derivation.
        assert_eq!(broker.requests_of(36).len(), 1, "{count}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn l2_09_one_scram_derivation_runs_at_a_time_for_each_client() {
    let password = random_text();
    let server = Arc::new(ScramServer {
        password: password.clone(),
        iterations: 16_384,
        wrong_signature: false,
        state: Mutex::default(),
    });
    let broker = scram_broker(server).await;
    // A debug build needs seconds for four derivations in a row: the wait for the gate is inside the timeout.
    let mut options = login_options(&broker, KafkaSaslMechanism::ScramSha256, &password);
    options.connect_timeout = Duration::from_secs(60);
    let c = Arc::new(WireClient::connect(options).await.unwrap());
    // Four logins at once: each one opens its own connection.
    let mut tasks = Vec::new();
    for _ in 0..4 {
        let c = Arc::clone(&c);
        tasks.push(tokio::spawn(async move { c.metadata(&orders(), false).await }));
    }
    for t in tasks {
        t.await.unwrap().unwrap();
    }
    assert_eq!(c.scram_peak(), 1);
}

// ---- KF10: the link ----

fn tls_options(broker: &FakeBroker, host: &str, ca: &[u8]) -> ConnectOptions {
    let mut o = options(vec![KafkaBroker { host: host.to_owned(), port: broker.addr.port() }]);
    o.tls_mode = KafkaTlsMode::VerifyFull;
    o.tls_ca_pem = Some(ca.to_vec());
    o
}

async fn tls_broker(h: &Healthy) -> FakeBroker {
    let b = FakeBroker::start_tls(h.handler(), acceptor()).await;
    h.port.store(b.addr.port(), Ordering::SeqCst);
    b
}

#[tokio::test]
async fn kf10_the_test_ca_succeeds_and_plain_works_over_tls() {
    let password = random_text();
    let h = Healthy::new();
    let broker = tls_broker(&h).await;
    let mut o = tls_options(&broker, "127.0.0.1", CA);
    o.sasl_mechanism = KafkaSaslMechanism::Plain;
    o.user = Some("u".to_owned());
    o.password = Some(password);
    let c = WireClient::connect(o).await.unwrap();
    let md = c.metadata(&orders(), false).await.unwrap();
    assert_eq!(md.topics[0].name, "orders");
}

#[tokio::test]
async fn kf10_a_ca_that_did_not_sign_the_certificate_is_a_certificate_fault() {
    let h = Healthy::new();
    let broker = tls_broker(&h).await;
    let c = WireClient::connect(tls_options(&broker, "127.0.0.1", OTHER_CA)).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Certificate);
    assert!(broker.requests().is_empty());
}

#[tokio::test]
async fn kf10_a_host_that_the_certificate_does_not_hold_fails_the_name_check() {
    let h = Healthy::new();
    let broker = tls_broker(&h).await;
    // The certificate holds `clickhouse-test` and 127.0.0.1. `localhost` is on the same machine, but
    // it is not in the certificate.
    let c = WireClient::connect(tls_options(&broker, "localhost", CA)).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Certificate);
    assert!(broker.requests().is_empty());
}

#[tokio::test]
async fn kf10_a_plain_client_on_a_tls_port_is_a_tls_fault_and_a_tls_client_on_a_plain_port_fails() {
    let h = Healthy::new();
    let tls = tls_broker(&h).await;
    let mut o = options(vec![tls.broker()]);
    o.connect_timeout = Duration::from_millis(500);
    let c = WireClient::connect(o).await.unwrap();
    assert!(c.metadata(&orders(), false).await.is_err());
    let plain = h.start().await;
    let mut o = tls_options(&plain, "127.0.0.1", CA);
    o.connect_timeout = Duration::from_millis(500);
    let c = WireClient::connect(o).await.unwrap();
    let e = c.metadata(&orders(), false).await.unwrap_err();
    assert!(matches!(e.class, KafkaErrorClass::Tls | KafkaErrorClass::Network), "{e:?}");
}

#[tokio::test]
async fn kf10_verify_full_without_a_ca_or_with_a_bad_ca_does_not_connect() {
    let broker = Healthy::new().start().await;
    let mut o = options(vec![broker.broker()]);
    o.tls_mode = KafkaTlsMode::VerifyFull;
    assert_eq!(WireClient::connect(o).await.unwrap_err().class, KafkaErrorClass::Certificate);
    let o = tls_options(&broker, "127.0.0.1", b"not a pem");
    assert_eq!(WireClient::connect(o).await.unwrap_err().class, KafkaErrorClass::Certificate);
    let o = options(vec![]);
    assert_eq!(WireClient::connect(o).await.unwrap_err().class, KafkaErrorClass::Address);
}

// ---- The pools and the cancellation ----

#[tokio::test]
async fn a_connection_goes_back_to_the_pool_and_serves_the_next_request() {
    let broker = Healthy::new().start().await;
    let c = client(&broker).await;
    for _ in 0..4 {
        c.metadata(&orders(), false).await.unwrap();
    }
    assert_eq!(broker.connections(), 1);
    assert_eq!(broker.requests_of(18).len(), 1);
    assert_eq!(broker.requests_of(3).len(), 4);
}

#[tokio::test]
async fn an_idle_connection_that_the_broker_closed_is_replaced_before_the_request() {
    let broker = Healthy::new().start().await;
    let c = client(&broker).await;
    c.metadata(&orders(), false).await.unwrap();
    broker.close_connections();
    assert!(broker.wait_closed(1).await);
    // The next request finds the closed link before it writes a byte, and opens a new connection.
    c.metadata(&orders(), false).await.unwrap();
    assert_eq!(broker.connections(), 2);
    // The broker saw each Metadata request one time: no second send.
    assert_eq!(broker.requests_of(3).len(), 2);
}

#[tokio::test]
async fn at_most_max_concurrent_idle_connections_stay_in_the_pool() {
    // Each Metadata request waits 150 ms at the broker, so that 4 connections are open at one time.
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| match base(r) {
        Action::Answer(body) if r.api_key == 3 => Action::Delayed(Duration::from_millis(150), body),
        other => other,
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let mut o = options(vec![broker.broker()]);
    o.max_idle = 2;
    let c = Arc::new(WireClient::connect(o).await.unwrap());
    let mut tasks = Vec::new();
    for _ in 0..4 {
        let c = c.clone();
        tasks.push(tokio::spawn(async move { c.metadata(&orders(), false).await }));
    }
    for t in tasks {
        t.await.unwrap().unwrap();
    }
    assert_eq!(broker.connections(), 4);
    // Two idle connections stay: four requests at one time open two new connections.
    let mut tasks = Vec::new();
    for _ in 0..4 {
        let c = c.clone();
        tasks.push(tokio::spawn(async move { c.metadata(&orders(), false).await }));
    }
    for t in tasks {
        t.await.unwrap().unwrap();
    }
    assert_eq!(broker.connections(), 6);
}

#[tokio::test]
async fn a_dropped_request_closes_its_connection_and_never_goes_back_to_the_pool() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| if r.api_key == 3 { Action::Hang } else { base(r) })).await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    // The deadline of the caller drops the future while the broker waits.
    let r = tokio::time::timeout(Duration::from_millis(150), c.metadata(&orders(), false)).await;
    assert!(r.is_err());
    // The broker sees the close of the connection.
    assert!(broker.wait_closed(1).await, "the connection stayed open");
    // The next request opens a new connection.
    let _ = tokio::time::timeout(Duration::from_millis(100), c.metadata(&orders(), false)).await;
    assert_eq!(broker.connections(), 2);
}

#[tokio::test]
async fn a_failed_request_never_goes_back_to_the_pool() {
    let h = Healthy::new();
    let base = h.handler();
    let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let broker = FakeBroker::start(handler(move |r| {
        if r.api_key == 3 && n.fetch_add(1, Ordering::SeqCst) == 0 {
            return Action::Answer(vec![9]);
        }
        base(r)
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    assert!(c.metadata(&orders(), false).await.is_err());
    c.metadata(&orders(), false).await.unwrap();
    // The first connection carried the bad answer: the next request used another one.
    assert_eq!(broker.connections(), 2);
}

#[tokio::test]
async fn a_session_lifetime_ends_the_reuse_at_90_percent() {
    let h = Healthy::new();
    let base = h.handler();
    // PLAIN with a session lifetime of 400 ms: 90 percent is 360 ms.
    let broker = FakeBroker::start(handler(move |r| match r.api_key {
        36 => Action::Answer(testenc::sasl_authenticate(0, None, b"", 400)),
        _ => base(r),
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = WireClient::connect(login_options(&broker, KafkaSaslMechanism::Plain, "x")).await.unwrap();
    c.metadata(&orders(), false).await.unwrap();
    c.metadata(&orders(), false).await.unwrap();
    assert_eq!(broker.connections(), 1);
    tokio::time::sleep(Duration::from_millis(400)).await;
    c.metadata(&orders(), false).await.unwrap();
    assert_eq!(broker.connections(), 2);
    // The new connection logs in again: one login for each connection, never two on one connection.
    assert_eq!(broker.requests_of(36).len(), 2);
}

// ---- Fetch through the client ----

#[tokio::test]
async fn fetch_decodes_the_records_and_reports_the_next_offset_and_the_sizes() {
    let h = Healthy::new();
    let mut bytes =
        testbatch::encode(&testbatch::batch(5, vec![rec(0, Some("k"), Some("a")), rec(1, None, Some("b"))]));
    bytes.extend(testbatch::encode(&testbatch::batch(7, vec![rec(0, None, Some("c"))])));
    *h.fetch_records.lock().unwrap() = bytes.clone();
    let broker = h.start().await;
    let c = client(&broker).await;
    // Fetch offset 6: the first record of the first batch is dropped.
    let a = c.fetch(BrokerId(0), fetch_request(6), caps()).await.unwrap();
    let p = &a.partitions[0];
    assert_eq!((p.topic.as_str(), p.partition, p.error_code, p.high_watermark), ("orders", 0, 0, 100));
    let (records, next) = p.decode_all(1 << 20).unwrap();
    assert_eq!(records.iter().map(|r| r.offset).collect::<Vec<_>>(), [6, 7]);
    assert_eq!(next, Some(8));
    assert!(a.answer_bytes > bytes.len() as u64);
    // The answer holds the record bytes as a slice: the client decoded no record.
    assert!(matches!(p.data, PartitionData::Raw(_)));
    // A request partition that the answer does not name stays out; the request holds the offset.
    let seen = &broker.requests_of(1)[0];
    assert!(seen.body.windows(8).any(|w| w == 6i64.to_be_bytes()));
}

#[tokio::test]
async fn fetch_with_read_committed_drops_the_aborted_transaction() {
    let h = Healthy::new();
    let mut tx = testbatch::batch(0, vec![rec(0, None, Some("aborted"))]);
    tx.attributes = 0x10;
    tx.producer_id = 7;
    let mut bytes = testbatch::encode(&tx);
    bytes.extend(testbatch::control(1, 7, 0));
    bytes.extend(testbatch::encode(&testbatch::batch(2, vec![rec(0, None, Some("kept"))])));
    *h.fetch_records.lock().unwrap() = bytes;
    *h.aborted.lock().unwrap() = vec![(7, 0)];
    let broker = h.start().await;
    let c = client(&broker).await;
    let a = c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap();
    let (records, next) = a.partitions[0].decode_all(1 << 20).unwrap();
    assert_eq!(records.iter().map(|r| r.offset).collect::<Vec<_>>(), [2]);
    assert_eq!(next, Some(3));
    // The same data with read_uncommitted keeps the aborted record.
    let mut o = options(vec![broker.broker()]);
    o.isolation = KafkaIsolation::ReadUncommitted;
    let c = WireClient::connect(o).await.unwrap();
    let a = c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap();
    let (records, _) = a.partitions[0].decode_all(1 << 20).unwrap();
    assert_eq!(records.iter().map(|r| r.offset).collect::<Vec<_>>(), [0, 2]);
    // The isolation level is in the request: byte 16 of the body.
    let levels: Vec<u8> = broker.requests_of(1).iter().map(|r| r.body[16]).collect();
    assert_eq!(levels, [1, 0]);
}

#[tokio::test]
async fn the_answer_cap_closes_the_connection_and_a_batch_above_the_cap_is_a_fault_of_the_decoder() {
    let h = Healthy::new();
    let big = "x".repeat(5000);
    *h.fetch_records.lock().unwrap() = testbatch::encode(&testbatch::batch(0, vec![rec(0, None, Some(&big))]));
    let broker = h.start().await;
    let c = client(&broker).await;
    // The client gives the bytes. The decoder of the plan has the cap `max_batch_bytes`.
    let a = c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap();
    assert!(a.partitions[0].decode_all(1 << 20).is_ok());
    let e = a.partitions[0].decode_all(1000).unwrap_err();
    assert_eq!(e, crate::kafka::batch::BatchError::Limit(crate::kafka::batch::BatchLimit::MaxBatchBytes));
    // A cap of the size of the answer: the size prefix is above it, the request is in flight, so the
    // connection closes, and the next request opens a new one.
    let mut tiny = caps();
    tiny.max_answer_bytes = 100;
    let e = c.fetch(BrokerId(0), fetch_request(0), tiny).await.unwrap_err();
    // A Fetch answer above the cap is a first batch above `max_batch_bytes` (KIP-74): `query_limit` (8c.6).
    assert_eq!(e.class, KafkaErrorClass::Limit);
    assert_eq!(e.limit, Some(crate::kafka::iface::KafkaLimit::MaxBatchBytes));
    assert!(broker.wait_closed(1).await);
    c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap();
    assert_eq!(broker.connections(), 2);
}

#[tokio::test]
async fn e2_3_a_fetch_answer_may_pass_the_request_by_one_batch_and_no_more() {
    // `max_batch_bytes` 1,000: the request asks for 1,000 bytes. A broker adds one batch of 999 bytes (Redpanda
    // does so), so the answer holds about 2,000 bytes. The cap is 2 x 1,000 + 65,536.
    let cap = crate::kafka::wire::fetch_answer_cap(1000);
    assert_eq!(cap, 2 * 1000 + 65_536);
    let h = Healthy::new();
    // The record bytes of the answer: the client does not read them. The size is the whole body, with the headers.
    *h.fetch_records.lock().unwrap() = vec![0u8; 1000 + 999];
    let broker = h.start().await;
    let c = client(&broker).await;
    let a = c.fetch(BrokerId(0), fetch_request(0), FetchCaps { max_answer_bytes: cap }).await.unwrap();
    assert!(a.answer_bytes < cap as u64);
    // An answer above the cap is a batch above `max_batch_bytes`: `query_limit`.
    *h.fetch_records.lock().unwrap() = vec![0u8; cap];
    let e = c.fetch(BrokerId(0), fetch_request(0), FetchCaps { max_answer_bytes: cap }).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Limit);
    assert_eq!(e.limit, Some(crate::kafka::iface::KafkaLimit::MaxBatchBytes));
}

#[tokio::test]
async fn fetch_answers_that_break_the_rules_are_decode_faults() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| {
        if r.api_key == 1 {
            // A partition that Hune did not ask for.
            return Action::Answer(testenc::fetch(
                0,
                0,
                &[FP { topic: "orders", partition: 9, error: 0, high: 1, aborted: None, records: None }],
            ));
        }
        base(r)
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    assert_eq!(c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap_err().class, KafkaErrorClass::Decode);
}

#[tokio::test]
async fn a_partition_error_goes_to_the_caller_and_a_top_level_error_is_a_broker_fault() {
    let h = Healthy::new();
    let base = h.handler();
    let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let broker = FakeBroker::start(handler(move |r| {
        if r.api_key == 1 {
            if n.fetch_add(1, Ordering::SeqCst) == 0 {
                return Action::Answer(testenc::fetch(
                    0,
                    0,
                    &[FP { topic: "orders", partition: 0, error: 1, high: 0, aborted: None, records: None }],
                ));
            }
            return Action::Answer(testenc::fetch(6, 0, &[]));
        }
        base(r)
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    let a = c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap();
    assert_eq!(a.partitions[0].error_code, 1);
    let (records, next) = a.partitions[0].decode_all(1 << 20).unwrap();
    assert!(records.is_empty());
    assert_eq!(next, None);
    let e = c.fetch(BrokerId(0), fetch_request(0), caps()).await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(6)));
}

// ---- Lag: FindCoordinator, OffsetFetch, DescribeGroups ----

#[tokio::test]
async fn find_coordinator_gives_the_item_and_a_code_is_an_error() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| {
        if r.api_key == 10 && r.body.len() > 5 {
            return Action::Answer(testenc::find_coordinator(15, -1, "", -1));
        }
        base(r)
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    assert_eq!(c.find_coordinator("g").await.unwrap(), BrokerId(0));
    let e = c.find_coordinator("group-with-a-long-name").await.unwrap_err();
    assert_eq!((e.class, e.code), (KafkaErrorClass::Broker, Some(15)));
}

#[tokio::test]
async fn offset_fetch_gives_the_committed_offsets_and_the_group_code_is_an_error() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| {
        if r.api_key == 9 && r.body.len() > 40 {
            return Action::Answer(testenc::offset_fetch(&[], 30));
        }
        base(r)
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    let a = c.offset_fetch(BrokerId(0), "billing", &[("orders".to_owned(), vec![0, 1])]).await.unwrap();
    assert_eq!(a.topics[0].1[0].committed_offset, 7);
    assert_eq!(a.topics[0].1[1].committed_offset, -1);
    let e = c.offset_fetch(BrokerId(0), "g", &[("orders".to_owned(), (0..30).collect())]).await.unwrap_err();
    assert_eq!(e.code, Some(30));
}

#[tokio::test]
async fn describe_groups_goes_to_the_coordinator_and_a_denied_group_gets_the_code_30() {
    let h = Healthy::new();
    let base = h.handler();
    let broker = FakeBroker::start(handler(move |r| {
        if r.api_key == 10 && r.body.windows(6).any(|w| w == b"denied") {
            return Action::Answer(testenc::find_coordinator(30, -1, "", -1));
        }
        base(r)
    }))
    .await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    let g = c.describe_groups(&["denied".to_owned(), "billing".to_owned()]).await.unwrap();
    assert_eq!(
        (g[0].group_id.as_str(), g[0].error_code, g[0].authorized_operations),
        ("denied", 30, OPERATIONS_UNKNOWN)
    );
    assert_eq!((g[1].group_id.as_str(), g[1].error_code), ("billing", 0));
    // The DescribeGroups request has only the group that was found.
    let d = broker.requests_of(15);
    assert_eq!(d.len(), 1);
    assert!(!d[0].body.windows(6).any(|w| w == b"denied"));
    // A group that the answer does not hold is a decode fault.
    let e = c.describe_groups(&["other".to_owned()]).await.unwrap_err();
    assert_eq!(e.class, KafkaErrorClass::Decode);
}

// ---- The probe on the real client ----

#[tokio::test]
async fn kf01_the_probe_runs_on_the_real_client_against_the_fake_broker() {
    use crate::kafka::erased::ErasedClient;
    use crate::kafka::probe::probe_once;
    use crate::types::SourceState;
    let h = Healthy::new();
    let base = h.handler();
    // The topic has the operations READ and DESCRIBE, the group has DESCRIBE.
    let broker = FakeBroker::start(handler(move |r| base(r))).await;
    h.port.store(broker.addr.port(), Ordering::SeqCst);
    let c = client(&broker).await;
    let mut cfg = crate::kafka::probe::tests_config();
    cfg.brokers = vec![broker.broker()];
    cfg.topics = orders();
    cfg.groups = Some(vec!["billing".to_owned()]);
    let (probe, advice) = probe_once(&c as &dyn ErasedClient, &cfg, SourceState::Unknown).await;
    assert_eq!((probe.state, probe.detail), (SourceState::Up, None));
    assert_eq!(advice, Some(vec![]));
    // The probe used ApiVersions on a connection of its own, then the pool.
    let keys: Vec<i16> = broker.requests().iter().map(|r| r.api_key).collect();
    assert_eq!(keys[0], 18);
    assert!(keys.contains(&3) && keys.contains(&10) && keys.contains(&15));
    // KF18 through the probe: K1 fails when the address is not on the list.
    let list = vec![KafkaBroker { host: "localhost".to_owned(), port: broker.addr.port() }];
    let c = WireClient::connect(options(list.clone())).await.unwrap();
    cfg.brokers = list;
    let (probe, _) = probe_once(&c as &dyn ErasedClient, &cfg, SourceState::Unknown).await;
    assert_eq!(probe.state, SourceState::Misconfigured);
    assert!(probe.detail.unwrap().starts_with("K1: 127.0.0.1:"));
}

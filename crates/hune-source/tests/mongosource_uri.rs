// SPDX-License-Identifier: MIT OR Apache-2.0
//! The case MS21 of 16.9b: the connection string of an operator with a client certificate (8b.4).
//!
//! The server of the case is a replica set of one member (`rsx`). Its certificate has the name `localhost` in its
//! Common Name only, with no subjectAltName, so `rustls` fails the name check. It offers MONGODB-X509, and the user of
//! the client certificate of the test is in `$external` with the role `read` on `analytics`. The script
//! `tests/ci/mongosource.sh` starts it and gives the variables `HUNE_TEST_MGS_X509_*` and `HUNE_TEST_MGS_CLIENT_PEM`.
//! Each test needs the server, so each one is `#[ignore]`: a plain `cargo test` skips them.
#![cfg(feature = "mongo-driver")]

mod mgs;

use hune_source::{
    CERTIFICATE_CODE_NAME, ConnectOptions, MongoClient, MongoDriver, MongoErrorClass, MongoMechanism, SourceState,
};
use mgs::*;

/// The URI of the operator of the owner decision of 2026-12-02, on the server of MS21: MONGODB-X509 with the client
/// certificate, `authSource=$external`, the test CA and the options of the operator. `insecure` adds `tlsInsecure=true`.
fn operator_uri(insecure: bool) -> String {
    format!(
        "mongodb://localhost:{}/{}?authMechanism=MONGODB-X509&authSource=%24external&tls=true&tlsCAFile={}&tlsCertificateKeyFile={}{}&directConnection=true&serverSelectionTimeoutMS=5000",
        port_of("HUNE_TEST_MGS_X509_PORT"),
        database(),
        ca_file(),
        env("HUNE_TEST_MGS_CLIENT_PEM"),
        if insecure { "&tlsInsecure=true" } else { "" },
    )
}

async fn probe_of(text: &str) -> hune_source::Probe {
    make_source(config_with_uri(text)).probe().await
}

/// MS21: the URI of the operator gives `up`. The probe checks M1 to M3 on the user of the certificate in `$external`, and
/// a panel query gives the documents.
#[tokio::test]
#[ignore = "needs a MongoDB container: run tests/ci/mongosource.sh"]
async fn ms21_the_uri_of_the_operator_with_a_client_certificate_gives_up_and_documents() {
    let config = config_with_uri(&operator_uri(true));
    assert_eq!(config.uri.mechanism, MongoMechanism::X509);
    assert_eq!((config.uri.user.as_deref(), config.uri.auth_source.as_str()), (None, "$external"));
    assert_eq!(config.uri.tls_insecure, Some("tlsInsecure"));
    assert!(config.tls_certificate_key_pem.is_some(), "the start read the key file");
    let source = make_source(config);
    let probe = source.probe().await;
    assert_eq!(probe.state, SourceState::Up, "{probe:?}");
    let frame = run(&source, &pipeline("node_load", r#"[{"$sort":{"_id":1}},{"$limit":3}]"#), wide()).await.unwrap();
    assert_eq!(frame.rows, 3);
    assert_eq!(cell(&frame, "_id", 2), serde_json::json!(2));
}

/// MS21: the same URI without `tlsInsecure`. The certificate has no subjectAltName, so the name check fails: the state
/// is `misconfigured`, and the error of the driver module says that the certificate does not hold the host name.
#[tokio::test]
#[ignore = "needs a MongoDB container: run tests/ci/mongosource.sh"]
async fn ms21_without_tls_insecure_the_certificate_with_no_subject_alt_name_fails_the_name_check() {
    let text = operator_uri(false);
    let probe = probe_of(&text).await;
    assert_eq!(probe.state, SourceState::Misconfigured, "{probe:?}");
    let config = config_with_uri(&text);
    let e = MongoDriver::connect(ConnectOptions::from_config(&config)).await.map(|_| ()).unwrap_err();
    assert_eq!((e.class, e.code_name.as_deref()), (MongoErrorClass::Tls, Some(CERTIFICATE_CODE_NAME)), "{e:?}");
    assert_eq!(e.message, "The certificate of the server does not hold the host name in its subjectAltName.", "{e:?}");
}

/// MS21: the URI with `replicaSet` and no `directConnection`: the driver finds the set, and the check M4 passes because
/// the set announces the host of the URI.
#[tokio::test]
#[ignore = "needs a MongoDB container: run tests/ci/mongosource.sh"]
async fn ms21_a_replica_set_uri_with_a_client_certificate_gives_up_with_the_check_m4() {
    let text = operator_uri(true)
        .replace("&directConnection=true", &format!("&replicaSet={}", env("HUNE_TEST_MGS_X509_RS_NAME")));
    let config = config_with_uri(&text);
    assert!(!config.uri.direct_connection);
    let source = make_source(config);
    let probe = source.probe().await;
    assert_eq!(probe.state, SourceState::Up, "{probe:?}");
    let frame = run(&source, &pipeline("node_load", r#"[{"$limit":2}]"#), wide()).await.unwrap();
    assert_eq!(frame.rows, 2);
    // Another set name: the driver drops the member, and the server selection times out (8b.15).
    let other = text.replace(&format!("replicaSet={}", env("HUNE_TEST_MGS_X509_RS_NAME")), "replicaSet=rsother");
    assert_eq!(probe_of(&other).await.state, SourceState::Down);
}

/// MS21: the start refuses a user name with MONGODB-X509 (8b.4). The driver 3.10.0 sends the name in the member
/// `username` of `authenticate`, which the server refuses: with the subject of the certificate as the name, the login
/// fails although the same certificate logs in with no name. The test shows the fault of the driver, so a new release
/// of the driver that fixes it makes the test fail, and the check of the start can then go.
#[tokio::test]
#[ignore = "needs a MongoDB container: run tests/ci/mongosource.sh"]
async fn ms21_a_user_name_with_x509_is_refused_because_the_driver_cannot_send_it() {
    let subject = env("HUNE_TEST_MGS_X509_USER");
    let named = operator_uri(true).replace("mongodb://", &format!("mongodb://{subject}@"));
    let e = hune_source::parse_mongo_uri(&named).unwrap_err();
    assert!(e.starts_with("expected no user name with the login MONGODB-X509"), "{e}");
    // The fault of the driver: the facts of the URI of the operator with the text that has the name, made by hand
    // because the start refuses it. The driver parses the text again, sends the name, and the login fails.
    let good = config_with_uri(&operator_uri(true));
    let mut uri = hune_source::MongoUri::with_text(named);
    uri.hosts.clone_from(&good.uri.hosts);
    uri.direct_connection = true;
    uri.tls = true;
    uri.tls_insecure = good.uri.tls_insecure;
    uri.tls_ca_file.clone_from(&good.uri.tls_ca_file);
    uri.tls_certificate_key_file.clone_from(&good.uri.tls_certificate_key_file);
    uri.mechanism = MongoMechanism::X509;
    uri.user = Some(subject);
    uri.auth_source = "$external".to_owned();
    let named_config = hune_source::MongoSourceConfig { uri, ..good.clone() };
    let e = MongoDriver::connect(ConnectOptions::from_config(&named_config)).await.map(|_| ()).unwrap_err();
    assert_eq!(e.class, MongoErrorClass::Auth, "{e:?}");
    // The same certificate with no name logs in.
    assert!(MongoDriver::connect(ConnectOptions::from_config(&good)).await.is_ok());
}

/// MS21: SCRAM with the user and the password in the URI, on the same server, with `tlsInsecure=true`.
#[tokio::test]
#[ignore = "needs a MongoDB container: run tests/ci/mongosource.sh"]
async fn ms21_a_scram_login_in_the_uri_gives_up() {
    let parts = UriParts {
        topology: direct("localhost", port_of("HUNE_TEST_MGS_X509_PORT")),
        extra: vec!["tlsInsecure=true".to_owned()],
        ..ro_parts()
    };
    let config = config_with_uri(&parts.text());
    assert_eq!((config.uri.mechanism, config.uri.user.as_deref()), (MongoMechanism::Negotiated, Some("hune_ro")));
    assert!(!format!("{config:?}").contains(&env("HUNE_TEST_MGS_RO_PASSWORD")), "the Debug text hides the password");
    let probe = make_source(config).probe().await;
    assert_eq!(probe.state, SourceState::Up, "{probe:?}");
    // The same without `tlsInsecure`: the name check fails.
    let strict = UriParts { extra: Vec::new(), ..parts };
    assert_eq!(probe_of(&strict.text()).await.state, SourceState::Misconfigured);
}

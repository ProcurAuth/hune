// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the PostgreSQL backend that need no server: the options, the TLS settings and the
//! errors of a connection that cannot work.
#![cfg(feature = "conformance")]

mod pg_support;

use std::time::Duration;

use hune_store::{
    PgOpenErrorKind, PgOptions, PgOwnerOptions, PgSslMode, PgStore, SchemaErrorKind, postgres, prepare_schema,
};

fn options(port: u16, sslmode: PgSslMode) -> PgOptions {
    PgOptions {
        host: "127.0.0.1".to_owned(),
        port,
        database: "hune".to_owned(),
        user: "hune_app".to_owned(),
        password: Some("secret-value-123".to_owned()),
        sslmode,
        max_connections: 2,
        connect_timeout: Duration::from_secs(1),
        statement_timeout: Duration::from_secs(1),
        poll_interval: Duration::from_secs(1),
        history_keep: 100,
        check_role: false,
        shared_owner: false,
    }
}

#[test]
fn options_debug_hides_the_password() {
    let o = options(5432, PgSslMode::VerifyFull { ca_pem: b"pem".to_vec(), server_name: "db".to_owned() });
    let text = format!("{o:?}");
    assert!(!text.contains("secret-value-123"), "{text}");
    assert!(text.contains("<hidden>"), "{text}");
}

#[tokio::test]
async fn open_without_server_is_temporary() {
    let port = pg_support::free_port();
    let e = PgStore::open(options(port, PgSslMode::Disable)).await.unwrap_err();
    assert_eq!(e.kind, PgOpenErrorKind::Temporary, "{e}");
    assert!(e.is_temporary());
}

#[tokio::test]
async fn open_waiting_calls_back_on_each_temporary_error() {
    let port = pg_support::free_port();
    let mut seen = 0;
    let fut = PgStore::open_waiting(options(port, PgSslMode::Disable), |_| seen += 1);
    // The call never ends without a server: stop it after the second wait.
    assert!(tokio::time::timeout(Duration::from_millis(2500), fut).await.is_err());
    assert!(seen >= 2, "seen {seen}");
}

#[tokio::test]
async fn a_ca_file_without_certificate_is_permanent() {
    let mode = PgSslMode::VerifyFull { ca_pem: b"no certificate here".to_vec(), server_name: "db".to_owned() };
    let e = PgStore::open(options(1, mode)).await.unwrap_err();
    assert_eq!(e.kind, PgOpenErrorKind::Permanent);
    assert!(e.message.contains("storage.postgres.ca_file"), "{e}");
}

#[tokio::test]
async fn prepare_schema_without_server_is_temporary() {
    let port = pg_support::free_port();
    let owner = PgOwnerOptions {
        host: "127.0.0.1".to_owned(),
        port,
        user: "hune_owner".to_owned(),
        password: Some("owner-secret-123".to_owned()),
        statement_timeout: Duration::from_secs(1),
        lock_timeout: Duration::from_secs(1),
    };
    let e = prepare_schema(&options(port, PgSslMode::Disable), &owner, &mut |_| {}).await.unwrap_err();
    assert_eq!(e.kind, SchemaErrorKind::Temporary, "{e}");
    assert!(e.message.contains(&format!("127.0.0.1:{port}")), "{e}");
    assert!(!e.message.contains("owner-secret-123"), "{e}");
    assert!(!format!("{owner:?}").contains("owner-secret-123"));
}

#[test]
fn schema_constants() {
    // Step 6 changes two keys and drops a table: the binary has M = 6, and K is 6 (26.4 rule 1, 26.17 rule 13).
    assert_eq!(postgres::SCHEMA_VERSION, 6);
    assert_eq!(postgres::MIN_READER, 6);
    assert!(postgres::schema::BASE_SQL.contains("CREATE TABLE public.hune_versions"));
    assert!(postgres::schema::BASE_SQL.starts_with("-- The Hune schema, version 6, for an empty database.\n"));
    let steps: Vec<i32> = postgres::schema::STEP_SQL.iter().map(|s| s.0).collect();
    assert_eq!(steps, vec![2, 3, 4, 5, 6]);
    assert!(postgres::schema::STEP_SQL[1].1.contains("ADD COLUMN min_reader integer CHECK (min_reader >= 1)"));
    // The base is the result of the steps: it has the 16 tables of schema 6 and the keys of step 6 (26.3, 26.3b).
    let base = postgres::schema::BASE_SQL;
    assert_eq!(base.matches("CREATE TABLE public.").count(), 16);
    assert!(!base.contains("hune_alert_channel_targets"));
    assert_eq!(postgres::schema::STEP_SQL[2].1.matches("CREATE TABLE public.").count(), 12);
    assert_eq!(postgres::schema::STEP_SQL[2].1.matches("CREATE INDEX ").count(), 12);
    assert_eq!(postgres::schema::STEP_SQL[3].1.matches("CREATE TABLE public.").count(), 1);
    assert_eq!(postgres::schema::STEP_SQL[3].1.matches("CREATE INDEX ").count(), 0);
    assert_eq!(postgres::schema::STEP_SQL[4].1.matches("CREATE ").count(), 0);
    assert_eq!(postgres::schema::STEP_SQL[4].1.matches("DROP TABLE ").count(), 1);
}

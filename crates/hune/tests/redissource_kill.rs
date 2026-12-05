// SPDX-License-Identifier: MIT OR Apache-2.0
//! The cases of 16.9r that start the binary of the build as a child process:
//!
//! - RD14, the kill part: a stop of the Hune process by the signal KILL during a walk of `big:*` leaves nothing on the
//!   server. The process connects through the proxy of the tests. After the kill, the administrator sees no
//!   connection of `hune_ro`, and the count of keys did not change.
//! - RD01, the configuration: `account_check = "none"` gives the warning W18 at start, and the probe sends no
//!   ACL GETUSER.
//! - RD09, the configuration: the user `default` in the block stops the start (13.13).
//!
//! The tests are `#[ignore]`: `tests/ci/redissource.sh` starts the servers and sets the variables `HUNE_TEST_RDS_*`.

#[path = "../../hune-source/tests/rds/process.rs"]
mod process;
#[path = "../../hune-source/tests/rds/mod.rs"]
mod rds;

use std::time::{Duration, Instant};

use process::{Block, Server, dashboard};
use rds::proxy::Proxy;

/// The connections of the server whose user is `user`, as the administrator sees them in CLIENT LIST.
fn connections_of(user: &str) -> usize {
    let needle = format!(" user={user} ");
    rds::admin("CLIENT LIST\n").lines().filter(|l| format!("{l} ").contains(&needle)).count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd14_a_kill_of_the_process_during_a_walk_leaves_no_connection_and_no_change() {
    let proxy = Proxy::start(rds::plain_port()).await;
    let keys_before = rds::admin_dbsize();
    let ro = rds::ro_user();
    println!("{}: {} connection(s) of {ro} before the start", rds::server(), connections_of(&ro));

    let dir = tempfile::tempdir().expect("tempdir");
    let mut block = Block::plain("127.0.0.1", proxy.port());
    block.scan_count = 10;
    block.max_scan_steps = 1_000_000;
    block.max_execution_time = "10m";
    let dashboards = vec![("rdkill".to_owned(), dashboard("rdkill", "cache", r#"{"count":{"pattern":"big:*"}}"#))];
    let dir_path = dir.path().to_owned();
    let mut server = tokio::task::spawn_blocking(move || Server::start(&dir_path, &block, &dashboards)).await.unwrap();
    server.wait_state("up", Duration::from_secs(30));
    let etag = server.etag("rdkill");

    // Each block of a reply waits 100 ms: the walk of about 20,000 steps is in flight when the test kills the process.
    proxy.delay_replies(Duration::from_millis(100));
    let (listen, query_etag) = (server.listen, etag.clone());
    let query = std::thread::spawn(move || {
        let s = Server { child: None, dir: std::path::PathBuf::new(), listen, ops: listen };
        s.query_panel("rdkill", &query_etag, Duration::from_secs(120))
    });
    assert!(proxy.wait_in_flight("SCAN", Duration::from_secs(30)).await, "no SCAN reached the server");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!query.is_finished(), "the walk ended before the kill");
    // A reply is late by 100 ms, and the process sends the next SCAN at once after it. A single look can fall between two commands, so the test
    // waits for a SCAN in flight, and the kill follows at once.
    assert!(
        proxy.wait_in_flight("SCAN", Duration::from_secs(5)).await,
        "no connection of the process has a command in flight"
    );
    let open: Vec<usize> = proxy.open().iter().map(|c| c.id).collect();
    let start = Instant::now();
    while connections_of(&ro) < 1 {
        assert!(start.elapsed() < Duration::from_secs(5), "the server shows no connection of the walk");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // The signal KILL.
    server.kill();
    let answer = query.join().expect("the thread of the query ends");
    assert!(answer.as_ref().is_none_or(|(s, _)| *s != 200), "the query ended well: {answer:?}");
    let took = proxy.wait_closed(&open, Duration::from_secs(5)).await.expect("the connections close");
    println!("{}: the proxy saw the close of {} connection(s) {took:?} after the kill", rds::server(), open.len());
    proxy.no_delay();

    // As the administrator: no connection of `hune_ro`, and the same count of keys.
    let start = Instant::now();
    while connections_of(&ro) > 0 {
        assert!(start.elapsed() < Duration::from_secs(5), "the server still shows a connection of {ro}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(rds::admin_dbsize(), keys_before);
    assert_eq!(keys_before, rds::dbsize());
    // Each command of the process was a command of 8f.5 on the keys of the block.
    proxy.assert_closed_list(rds::lists().keys());
}

/// RD01, the configuration: with `account_check = "none"`, the start logs the warning W18, and the probe sends no
/// ACL GETUSER. A deviant user then gives `up`: the check of the account does not run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
async fn rd01_account_check_none_gives_w18_and_no_acl_getuser() {
    let proxy = Proxy::start(rds::plain_port()).await;
    let dir = tempfile::tempdir().expect("tempdir");
    let mut block = Block::plain("127.0.0.1", proxy.port());
    block.user = "hune_bad_all".to_owned();
    block.password = rds::bad_password();
    block.account_check = "none";
    let dashboards = vec![("rdw18".to_owned(), dashboard("rdw18", "cache", r#"{"dbsize":{}}"#))];
    let dir_path = dir.path().to_owned();
    let server = tokio::task::spawn_blocking(move || {
        let server = Server::start(&dir_path, &block, &dashboards);
        server.wait_state("up", Duration::from_secs(30));
        server
    })
    .await
    .unwrap();
    let warnings: Vec<_> = server.log().into_iter().filter(|l| l["event"] == "config.warning").collect();
    assert!(
        warnings.iter().any(|w| w["key"] == "redis \"cache\".account_check"
            && w["message"]
                == "redis \"cache\".account_check is none: the probe does not check that the account only reads."),
        "no W18: {warnings:?}"
    );
    // The host is a loopback address: no W19.
    assert!(!warnings.iter().any(|w| w["key"] == "redis \"cache\".tls_mode"), "{warnings:?}");
    assert!(proxy.count("INFO") >= 1);
    assert_eq!(proxy.count("ACL GETUSER"), 0, "the probe read the rules of the account");
    proxy.assert_closed_list(rds::lists().keys());
}

/// RD09, the configuration: the user `default` in the block stops the start (13.13), with the message of 13.13 and
/// the exit code 1. The check of the configuration runs before the server starts, so no connection goes out.
#[test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
fn rd09_the_user_default_in_the_block_stops_the_start() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut block = Block::plain("127.0.0.1", rds::plain_port());
    block.user = "default".to_owned();
    block.password = rds::env("HUNE_TEST_RDS_ADMIN_PASSWORD");
    let (path, _, _) = process::write_files(dir.path(), &block, &[]);
    let (status, err) = process::serve_must_stop(&path);
    assert_eq!(status.code(), Some(1), "{err}");
    assert!(err.contains("expected an ACL user other than \"default\", found \"default\""), "{err}");
    assert!(!err.contains(&block.password), "the error holds the password");
}

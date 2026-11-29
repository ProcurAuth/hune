// SPDX-License-Identifier: MIT OR Apache-2.0
//! The case KF05 of 16.9c, the kill part: a stop of the Hune process by the signal KILL during a scan of 3,000,000
//! offsets leaves nothing on the broker. The test starts the binary of the build as a child process, behind the proxy
//! of the tests. It then checks, as the administrator with read requests only, that no group has the client id of
//! Hune, that the group `g1` kept its offsets and that the end offsets did not change.
//!
//! The test is `#[ignore]`: `tests/ci/kafkasource.sh` starts the brokers and sets the variables `HUNE_TEST_KFS_*`.

#[path = "../../hune-source/tests/kfs/mod.rs"]
mod kfs;
#[path = "../../hune-source/tests/kfs/process.rs"]
mod process;

use std::time::Duration;

use process::{Block, Server, dashboard};

const SCAN: &str = r#"{"messages":{"topic":"scan3m","from":"earliest","until":"end","limit":10,"value":"text","filter":{"value":{"eq":"nothing"}}}}"#;
const KILL_CLIENT_ID: &str = "hune-kfs-kill";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
async fn kf05_a_kill_of_the_process_leaves_no_group_no_commit_and_no_offset_change() {
    let proxy = kfs::proxy::Proxy::start(kfs::plain_port()).await;
    // The state of the broker before the query.
    let groups_before = kfs::admin_groups();
    let g1_before = kfs::admin_committed("g1", "orders").await;
    let orders_before = kfs::admin_offsets("orders").await;
    let scan_before = kfs::admin_offsets("scan3m").await;
    assert_eq!(scan_before[0].2 - scan_before[0].1, 3_000_000);

    let dir = tempfile::tempdir().expect("tempdir");
    let block = Block {
        broker: format!("localhost:{}", proxy.port()),
        tls: false,
        ca_file: String::new(),
        user: kfs::env("HUNE_TEST_KFS_RO_USER"),
        password: kfs::env("HUNE_TEST_KFS_RO_PASSWORD"),
        mechanism: "scram-sha-512",
        client_id: KILL_CLIENT_ID.to_owned(),
        topics: kfs::topics(),
        groups: kfs::groups(),
    };
    let dashboards = vec![("kfkill".to_owned(), dashboard("kfkill", "events", SCAN))];
    let dir_path = dir.path().to_owned();
    let mut server =
        tokio::task::spawn_blocking(move || Server::start(&dir_path, &block, &dashboards, "2m")).await.unwrap();
    server.wait_state("up", Duration::from_secs(30));
    let etag = server.etag("kfkill");

    // Each answer of Fetch takes 1.5 s: the query is in flight when the test kills the process. (A scan of 3,000,000
    // offsets needs many answers. Redpanda sends up to one batch more than `max_bytes`, so a scan of the whole topic
    // can end with `query_limit` on one run: the test does not wait for the later answers.)
    proxy.delay_answers(1, Duration::from_millis(1500));
    let (listen, query_etag) = (server.listen, etag.clone());
    let query = std::thread::spawn(move || {
        let s = Server { child: None, dir: std::path::PathBuf::new(), listen, ops: listen };
        s.query_panel("kfkill", &query_etag, Duration::from_secs(60))
    });
    assert!(proxy.wait_in_flight(1, Duration::from_secs(30)).await, "no Fetch reached the broker");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!query.is_finished(), "the scan ended before the kill");
    let open: Vec<usize> = proxy.in_flight();
    assert!(!open.is_empty(), "no connection of the process has a request in flight");

    // The signal KILL.
    server.kill();
    let answer = query.join().expect("the thread of the query ends");
    assert!(answer.as_ref().is_none_or(|(s, _)| *s != 200), "the query ended well: {answer:?}");
    // The connections of the dead process are closed on the side of the proxy.
    let took = proxy.wait_closed(&open, Duration::from_secs(5)).await.expect("the connections close");
    println!("{}: the proxy saw the close of {} connection(s) {took:?} after the kill", kfs::broker_kind(), open.len());
    proxy.no_delay();

    // As the administrator: no group, the same commits, the same end offsets.
    assert_eq!(kfs::admin_groups(), groups_before);
    let members = kfs::admin_group_members();
    assert!(!members.contains(KILL_CLIENT_ID), "a group has a member with the client id of Hune:\n{members}");
    assert_eq!(kfs::admin_committed("g1", "orders").await, g1_before);
    assert_eq!(kfs::admin_offsets("orders").await, orders_before);
    assert_eq!(kfs::admin_offsets("scan3m").await, scan_before);
    // No request of the process was a request of a group or a write.
    proxy.assert_closed_list(KILL_CLIENT_ID);
}

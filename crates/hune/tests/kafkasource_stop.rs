// SPDX-License-Identifier: MIT OR Apache-2.0
//! The case KF11 of 16.9c: a stopped broker. The panel query fails with a retryable `source_unavailable`, `/readyz`
//! stays 200, and the state is `down`. After the restart of the broker, the state is `up`.
//!
//! The test stops and starts the container of the broker, so it has its own test target: no other test runs next to
//! it. It starts the binary of the build as a child process, with the TLS listener of the broker.
//!
//! The test is `#[ignore]`: `tests/ci/kafkasource.sh` starts the brokers and sets the variables `HUNE_TEST_KFS_*`.

#[path = "../../hune-source/tests/kfs/mod.rs"]
mod kfs;
#[path = "../../hune-source/tests/kfs/process.rs"]
mod process;

use std::time::{Duration, Instant};

use process::{Block, Server, dashboard};

const OFFSETS: &str = r#"{"offsets":{"topic":"orders"}}"#;

#[test]
#[ignore = "needs a broker: run tests/ci/kafkasource.sh"]
fn kf11_a_stopped_broker_gives_down_and_the_restart_gives_up() {
    let dir = tempfile::tempdir().expect("tempdir");
    let block = Block {
        broker: format!("{}:{}", kfs::host(), kfs::tls_port()),
        tls: true,
        ca_file: kfs::ca_file(),
        user: kfs::env("HUNE_TEST_KFS_RO_USER"),
        password: kfs::env("HUNE_TEST_KFS_RO_PASSWORD"),
        mechanism: "scram-sha-512",
        client_id: "hune-kfs-stop".to_owned(),
        topics: kfs::topics(),
        groups: kfs::groups(),
    };
    let dashboards = vec![("kfstop".to_owned(), dashboard("kfstop", "events", OFFSETS))];
    let server = Server::start(dir.path(), &block, &dashboards, "1m");
    server.wait_state("up", Duration::from_secs(30));
    let etag = server.etag("kfstop");
    let query = || server.query_panel("kfstop", &etag, Duration::from_secs(60)).expect("an answer");
    let (status, body) = query();
    assert_eq!(status, 200, "{body}");
    let j: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(j["rows"], 3);

    // The broker stops: the pooled connections die and nothing answers.
    let container = kfs::container();
    assert!(kfs::docker(&["stop", "-t", "3", &container]), "docker stop");
    let (status, body) = query();
    let j: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!((status, j["error"]["code"].as_str()), (503, Some("source_unavailable")), "{body}");
    assert_eq!(j["error"]["retryable"], true);
    // The page of the server stays ready, and the state of the source is `down`.
    assert_eq!(server.state(), (200, "down".to_owned()));
    let (status, _, sources) = process::http(server.listen, "GET", "/api/sources", &[], b"").expect("sources");
    assert_eq!(status, 200);
    assert!(sources.contains("\"down\""), "{sources}");
    assert!(server.log().iter().any(|l| l["event"] == "source.down" && l["source"] == "events"), "no source.down line");

    // The broker starts again. The data stays in the file system of the container.
    assert!(kfs::docker(&["start", &container]), "docker start");
    let start = Instant::now();
    loop {
        let (status, body) = query();
        if status == 200 {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(180), "the broker did not come back: {status} {body}");
        std::thread::sleep(Duration::from_secs(2));
    }
    server.wait_state("up", Duration::from_secs(60));
    assert_eq!(server.state(), (200, "up".to_owned()));
    // One `source.up` line at the start, and one after the restart.
    assert_eq!(server.log().iter().filter(|l| l["event"] == "source.up" && l["source"] == "events").count(), 2);
}

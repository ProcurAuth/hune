// SPDX-License-Identifier: MIT OR Apache-2.0
//! The case RD11 of 16.9r: a stopped server. The panel query fails with a retryable `source_unavailable`, `/readyz`
//! stays 200, and the state is `down`. After the restart of the server, the state is `up`.
//!
//! The test stops and starts the container of the server, so it has its own test target: no other test runs next to
//! it. The users stay after the restart (the ACL file of the container), and the data does not (the server saves
//! nothing to disk). At its end, and also after a failure, the test applies the fixture again, so the tests that
//! come after it find the data. It starts the binary of the build as a child process, with the port with TLS.
//!
//! The test is `#[ignore]`: `tests/ci/redissource.sh` starts the servers and sets the variables `HUNE_TEST_RDS_*`.

#[path = "../../hune-source/tests/rds/process.rs"]
mod process;
#[path = "../../hune-source/tests/rds/mod.rs"]
mod rds;

use std::time::{Duration, Instant};

use process::{Block, Server, dashboard};

/// Starts the container again and applies the fixture of `tests/fixtures/redis-source/apply.sh`. The drop does it,
/// so a failure of the test does not leave a stopped server or a server with no data.
struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        let container = rds::container();
        let _ = rds::docker(&["start", &container]);
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/redis-source/apply.sh");
        let out = std::process::Command::new(script)
            .args(["--server", &rds::server(), "--container", &container])
            .env("DOCKER", rds::env("HUNE_TEST_RDS_DOCKER"))
            .env("RDS_ADMIN_PASSWORD", rds::env("HUNE_TEST_RDS_ADMIN_PASSWORD"))
            .env("RDS_RO_PASSWORD", rds::ro_password())
            .env("RDS_BAD_PASSWORD", rds::bad_password())
            .output()
            .expect("apply.sh runs");
        if !std::thread::panicking() {
            assert!(
                out.status.success(),
                "apply.sh failed\n{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[test]
#[ignore = "needs a server: run tests/ci/redissource.sh"]
fn rd11_a_stopped_server_gives_down_and_the_restart_gives_up() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut block = Block::plain(&rds::host(), rds::tls_port());
    block.ca_file = Some(rds::ca_file());
    let dashboards = vec![("rdstop".to_owned(), dashboard("rdstop", "cache", r#"{"dbsize":{}}"#))];
    let server = Server::start(dir.path(), &block, &dashboards);
    server.wait_state("up", Duration::from_secs(30));
    let etag = server.etag("rdstop");
    let query = || server.query_panel("rdstop", &etag, Duration::from_secs(60)).expect("an answer");
    let (status, body) = query();
    assert_eq!(status, 200, "{body}");
    let j: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!(j["values"][0][0].as_u64(), Some(rds::dbsize()));

    // The server stops: the pooled connections die and nothing answers.
    let container = rds::container();
    let restore = Restore;
    assert!(rds::docker(&["stop", "-t", "3", &container]), "docker stop");
    let (status, body) = query();
    let j: serde_json::Value = serde_json::from_str(&body).expect("json");
    assert_eq!((status, j["error"]["code"].as_str()), (503, Some("source_unavailable")), "{body}");
    assert_eq!(j["error"]["retryable"], true);
    // The page of the server stays ready, and the state of the source is `down`. The server copies the state of the
    // source to `/readyz` in its own task, so the test waits for the copy: it does not read it at the same instant.
    server.wait_state("down", Duration::from_secs(10));
    assert_eq!(server.state(), (200, "down".to_owned()));
    let (status, _, sources) = process::http(server.listen, "GET", "/api/sources", &[], b"").expect("sources");
    assert_eq!(status, 200);
    assert!(sources.contains("\"down\""), "{sources}");
    assert!(server.log().iter().any(|l| l["event"] == "source.down" && l["source"] == "cache"), "no source.down line");

    // The server starts again, with its users and no data.
    assert!(rds::docker(&["start", &container]), "docker start");
    let start = Instant::now();
    loop {
        let (status, body) = query();
        if status == 200 {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "the server did not come back: {status} {body}");
        std::thread::sleep(Duration::from_millis(500));
    }
    // A good query sets the state `up` when the last probe passed; else the next probe of the process does it.
    server.wait_state("up", Duration::from_secs(60));
    assert_eq!(server.state().0, 200);
    assert!(server.log().iter().filter(|l| l["event"] == "source.up" && l["source"] == "cache").count() >= 2);
    // The fixture again, for the tests that come next.
    drop(restore);
    assert_eq!(rds::admin_dbsize(), rds::dbsize());
}

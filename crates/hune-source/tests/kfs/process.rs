// SPDX-License-Identifier: MIT OR Apache-2.0
//! The binary of the build as a child process of a test (16.9c): a configuration with one `kafka` block, a volume with
//! one dashboard, and a small blocking HTTP client. Tests are not product code: they can start a process.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The dashboard file of the fixtures of Hune: the panel of the kafka block is made from its first panel.
const NODES: &str = include_str!("../../../../tests/fixtures/dashboards/nodes.json");

/// The text of a dashboard with one table panel on `source`.
pub fn dashboard(uid: &str, source: &str, sql: &str) -> String {
    let mut doc: Value = serde_json::from_str(NODES).expect("nodes.json");
    doc["uid"] = json!(uid);
    doc["title"] = json!("Kafka panel");
    doc["variables"] = json!([]);
    let mut panel = doc["sections"][0]["panels"][0].clone();
    panel["data"]["query"]["source"] = json!(source);
    panel["data"]["query"]["format"] = json!("table");
    panel["data"]["query"]["sql"] = json!([sql]);
    panel["data"]["query"]["min_interval"] = Value::Null;
    doc["sections"] = json!([{"title": null, "collapsed": false, "panels": [panel]}]);
    serde_json::to_string_pretty(&doc).expect("json")
}

/// The settings of the block `kafka "events"` of a process.
pub struct Block {
    pub broker: String,
    pub tls: bool,
    pub ca_file: String,
    pub user: String,
    pub password: String,
    pub mechanism: &'static str,
    pub client_id: String,
    pub topics: Vec<String>,
    pub groups: Vec<String>,
}

pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").expect("bind").local_addr().expect("addr").port()
}

fn list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(", "))
}

/// A running `hune serve`. The drop kills the process and waits for it.
pub struct Server {
    pub child: Option<Child>,
    pub dir: PathBuf,
    pub listen: SocketAddr,
    pub ops: SocketAddr,
}

impl Server {
    /// Writes the files and starts the process. `dashboards` are `(uid, text)`.
    pub fn start(dir: &Path, block: &Block, dashboards: &[(String, String)], max_execution_time: &str) -> Server {
        let (listen, ops) = (free_port(), free_port());
        let volume = dir.join("volume");
        std::fs::create_dir_all(volume.join("transit")).expect("volume");
        std::fs::write(
            volume.join("transit/_folder.json"),
            "{\n  \"format_version\": 1,\n  \"title\": \"Transit desk\"\n}\n",
        )
        .expect("folder");
        for (uid, text) in dashboards {
            std::fs::write(volume.join(format!("transit/{uid}.json")), text).expect("dashboard");
        }
        let password = dir.join("password");
        std::fs::write(&password, format!("{}\n", block.password)).expect("password");
        let tls = if block.tls {
            format!("  tls_mode = \"verify-full\"\n  tls {{\n    ca_file = \"{}\"\n  }}\n", block.ca_file)
        } else {
            "  tls_mode = \"disable\"\n".to_owned()
        };
        let config = format!(
            r#"server {{
  listen                  = "127.0.0.1:{listen}"
  ops_listen              = "127.0.0.1:{ops}"
  base_path               = "/"
  history                 = true
  export                  = true
  max_connections         = 1024
  idle_timeout            = "75s"
  shutdown_grace          = "5s"
  max_request_bytes       = 8388608
  max_result_memory_bytes = 536870912
}}

log {{
  level = "info"
}}

telemetry {{
  enabled = false
}}

storage {{
  volume "main" {{
    path            = "{volume}"
    primary         = true
    rescan_interval = "5s"
    history_keep    = 100
  }}
}}

alerting {{
  enabled = false
}}

access {{
  mode = "open"
}}

kafka "events" {{
  label                      = "Events"
  brokers                    = ["{broker}"]
{tls}  sasl_mechanism             = "{mechanism}"
  user                       = "{user}"
  password_file              = "{password}"
  client_id                  = "{client_id}"
  topics                     = {topics}
  groups                     = {groups}
  isolation                  = "read_committed"
  connect_timeout            = "5s"
  max_execution_time         = "{max_execution_time}"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_scan_offsets           = 100000000
  max_fetch_bytes            = 1073741824
  max_batch_bytes            = 8388608
  max_partitions             = 256
  max_concurrent             = 4
  queue_wait                 = "5s"
}}
"#,
            volume = std::fs::canonicalize(&volume).expect("volume").display(),
            broker = block.broker,
            mechanism = block.mechanism,
            user = block.user,
            password = password.display(),
            client_id = block.client_id,
            topics = list(&block.topics),
            groups = list(&block.groups),
        );
        let path = dir.join("hune.hcl");
        std::fs::write(&path, config).expect("config");
        let out = std::fs::File::create(dir.join("hune.log")).expect("log");
        let err = std::fs::File::create(dir.join("hune.err")).expect("err");
        let child = Command::new(env!("CARGO_BIN_EXE_hune"))
            .args(["serve", "--config"])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .expect("hune starts");
        let server = Server {
            child: Some(child),
            dir: dir.to_owned(),
            listen: format!("127.0.0.1:{listen}").parse().expect("addr"),
            ops: format!("127.0.0.1:{ops}").parse().expect("addr"),
        };
        let start = Instant::now();
        loop {
            if matches!(http(server.ops, "GET", "/readyz", &[], b""), Some((200, _, _))) {
                return server;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "hune does not become ready: {}", server.stderr());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }

    pub fn stderr(&self) -> String {
        std::fs::read_to_string(self.dir.join("hune.err")).unwrap_or_default()
    }

    /// The lines of the log as JSON objects.
    pub fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.join("hune.log"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// The state of the source `events` in `/readyz`, and the status of the answer.
    pub fn state(&self) -> (u16, String) {
        match http(self.ops, "GET", "/readyz", &[], b"") {
            Some((status, _, body)) => {
                let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                (status, v["sources"]["events"].as_str().unwrap_or("").to_owned())
            }
            None => (0, String::new()),
        }
    }

    pub fn wait_state(&self, state: &str, within: Duration) {
        let start = Instant::now();
        loop {
            if self.state().1 == state {
                return;
            }
            assert!(start.elapsed() < within, "the source did not get the state {state}: {:?}", self.state());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The etag of a dashboard.
    pub fn etag(&self, uid: &str) -> String {
        let (status, headers, body) =
            http(self.listen, "GET", &format!("/api/dashboards/{uid}"), &[], b"").expect("get");
        assert_eq!(status, 200, "{body}");
        headers
            .lines()
            .find_map(|l| l.to_ascii_lowercase().strip_prefix("etag:").map(|v| v.trim().trim_matches('"').to_owned()))
            .expect("the ETag header")
    }

    /// Runs the query of the panel 1. It gives the status, and the text of the answer.
    pub fn query_panel(&self, uid: &str, etag: &str, timeout: Duration) -> Option<(u16, String)> {
        let body = json!({
            "etag": etag,
            "from_ms": 1_794_211_200_000_i64,
            "to_ms": 1_794_232_800_000_i64,
            "max_data_points": 1200,
            "variables": {}
        });
        http_timeout(
            self.listen,
            "POST",
            &format!("/api/dashboards/{uid}/panels/1/query"),
            &[("Content-Type", "application/json")],
            body.to_string().as_bytes(),
            timeout,
        )
        .map(|(s, _, b)| (s, b))
    }

    /// Sends the signal KILL and waits for the end of the process.
    pub fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            c.kill().expect("SIGKILL");
            let status = c.wait().expect("wait");
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(status.signal(), Some(9), "the process ended by the signal KILL: {status:?}");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

pub fn http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Option<(u16, String, String)> {
    http_timeout(addr, method, path, headers, body, Duration::from_secs(10))
}

/// A request on a new connection. It gives the status, the head of the answer and the body.
pub fn http_timeout(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Option<(u16, String, String)> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(timeout)).ok()?;
    let mut head =
        format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).ok()?;
    s.write_all(body).ok()?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text.split(' ').nth(1)?.parse().ok()?;
    let (head, body) = text.split_once("\r\n\r\n").map(|(h, b)| (h.to_owned(), b.to_owned()))?;
    Some((status, head, body))
}

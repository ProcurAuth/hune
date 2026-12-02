// SPDX-License-Identifier: MIT OR Apache-2.0
//! Black-box tests of the PostgreSQL backend through the real binary: the schema work of `serve`, `import`
//! and `copy-store` (5.28), `serve`, `copy-store`, `export`, `import`, `restore` and `import-grafana`
//! (5.25 to 5.30, 5.37 to 5.40).
//!
//! The tests that need a server are ignored. `tests/ci/pgwire.sh` starts PostgreSQL 15 and 18 in
//! containers, sets the variables that `pg_env` reads, and runs them. A database is empty and owned by the
//! owner role: the commands make the schema themselves.

#[path = "../src/server/tests/pg_env.rs"]
mod pg_env;

use pg_env::{ALL_ROWS, FIXTURES, PgEnv, Role, legacy_rows};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_hune");
const DASHBOARD: &str = include_str!("../../../tests/fixtures/dashboards/nodes.json");

fn run(args: &[&str]) -> Output {
    Command::new(BIN).args(args).stdin(Stdio::null()).output().unwrap()
}

fn run_path(command: &str, config: &Path, rest: &[&str]) -> Output {
    Command::new(BIN).arg(command).arg("-c").arg(config).args(rest).stdin(Stdio::null()).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Owns a child process: the drop kills it, also when a test fails.
struct ChildGuard(Option<std::process::Child>);

impl ChildGuard {
    fn id(&self) -> u32 {
        self.0.as_ref().map_or(0, std::process::Child::id)
    }

    fn exited(&mut self) -> bool {
        self.0.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some())
    }

    fn finish(mut self) -> Output {
        self.0.take().expect("the child runs").wait_with_output().unwrap()
    }

    /// Sends SIGTERM and waits for the exit.
    fn terminate(self) -> Output {
        let kill = Command::new("kill").args(["-TERM", &self.id().to_string()]).status().unwrap();
        assert!(kill.success());
        self.finish()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.body))
    }
}

fn http(addr: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Option<Answer> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(1)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = String::new();
    s.read_to_string(&mut raw).ok()?;
    let (head, body) = raw.split_once("\r\n\r\n")?;
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let headers =
        lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).collect();
    Some(Answer { status, headers, body: body.to_owned() })
}

fn key(n: u32) -> String {
    format!("0194b3c6-6f1e-7d2a-9b4c-{n:012x}")
}

/// A running `hune serve`.
struct Server {
    child: ChildGuard,
    api: SocketAddr,
    ops: SocketAddr,
}

impl Server {
    fn start(config: &Path, ports: (u16, u16)) -> Server {
        let child = ChildGuard(Some(
            Command::new(BIN)
                .args(["serve", "-c"])
                .arg(config)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ));
        let mut server = Server {
            child,
            api: format!("127.0.0.1:{}", ports.0).parse().unwrap(),
            ops: format!("127.0.0.1:{}", ports.1).parse().unwrap(),
        };
        let started = Instant::now();
        loop {
            assert!(!server.child.exited(), "the server stopped before it was ready");
            if matches!(http(server.ops, "GET", "/readyz", &[], ""), Some(a) if a.status == 200) {
                return server;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "the server is not ready");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn call(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        http(self.api, method, path, headers, body).expect("an answer")
    }

    fn stop(self) -> Output {
        self.child.terminate()
    }
}

/// A `hune serve` that the test does not wait for. The log goes to a file, so a test reads it while the process runs.
struct Live {
    child: ChildGuard,
    log: PathBuf,
    api: SocketAddr,
    ops: SocketAddr,
}

impl Live {
    fn spawn(config: &Path, ports: (u16, u16), log: &Path) -> Live {
        let out = std::fs::File::create(log).unwrap();
        let err = std::fs::File::create(log.with_extension("err")).unwrap();
        let child = ChildGuard(Some(
            Command::new(BIN)
                .args(["serve", "-c"])
                .arg(config)
                .stdin(Stdio::null())
                .stdout(out)
                .stderr(err)
                .spawn()
                .unwrap(),
        ));
        Live {
            child,
            log: log.to_owned(),
            api: format!("127.0.0.1:{}", ports.0).parse().unwrap(),
            ops: format!("127.0.0.1:{}", ports.1).parse().unwrap(),
        }
    }

    /// The events that the process wrote until now.
    fn events(&self) -> Vec<serde_json::Value> {
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    fn names(&self) -> Vec<String> {
        self.events().iter().map(|e| e["event"].as_str().unwrap().to_owned()).collect()
    }

    fn readyz(&self) -> Option<u16> {
        http(self.ops, "GET", "/readyz", &[], "").map(|a| a.status)
    }

    /// Waits until `/readyz` answers 200. It fails when the process stops first.
    fn wait_ready(&mut self) {
        let started = Instant::now();
        loop {
            assert!(!self.child.exited(), "the server stopped before it was ready: {:?}", self.names());
            if self.readyz() == Some(200) {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "the server is not ready: {:?}", self.names());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for the end of the process and gives its exit code.
    fn wait_exit(&mut self, limit: Duration) -> i32 {
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.0.as_mut().and_then(|c| c.try_wait().ok().flatten()) {
                return status.code().unwrap_or(-1);
            }
            assert!(started.elapsed() < limit, "the server does not stop: {:?}", self.names());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Ends the process with SIGKILL, as an out-of-memory kill does.
    fn kill9(&mut self) {
        let child = self.child.0.as_mut().expect("the child runs");
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// Sends SIGTERM and gives the exit code.
    fn terminate(&mut self) -> i32 {
        let id = self.child.id().to_string();
        assert!(Command::new("kill").args(["-TERM", &id]).status().unwrap().success());
        self.wait_exit(Duration::from_secs(35))
    }
}

/// The events of a log, in order.
fn events(stdout: &[u8]) -> Vec<serde_json::Value> {
    text(stdout).lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}"))).collect()
}

fn names(list: &[serde_json::Value]) -> Vec<&str> {
    list.iter().map(|e| e["event"].as_str().unwrap()).collect()
}

/// Reads each file below `root`: the path relative to the root gives the bytes.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            // The lock of a volume is not data.
            if path.file_name().is_some_and(|n| n == ".hune") {
                continue;
            }
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.insert(path.strip_prefix(root).unwrap().display().to_string(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// Checks that two trees hold the same files with the same bytes. A difference shows the first byte.
fn assert_same_tree(want: &BTreeMap<String, Vec<u8>>, got: &BTreeMap<String, Vec<u8>>, what: &str) {
    assert_eq!(want.keys().collect::<Vec<_>>(), got.keys().collect::<Vec<_>>(), "{what}: the files");
    for (name, bytes) in want {
        let other = &got[name];
        if bytes != other {
            let at = bytes.iter().zip(other).position(|(a, b)| a != b).unwrap_or(bytes.len().min(other.len()));
            panic!(
                "{what}: {name} differs at byte {at}\nwant: {}\ngot:  {}",
                String::from_utf8_lossy(&bytes[at.saturating_sub(40)..bytes.len().min(at + 60)]),
                String::from_utf8_lossy(&other[at.saturating_sub(40)..other.len().min(at + 60)])
            );
        }
    }
}

/// The text of the configuration of a volume.
fn volume_config(dir: &Path, name: &str, volume: &Path) -> PathBuf {
    std::fs::write(dir.join("ch.pw"), "chpass-marker\n").unwrap();
    std::fs::copy(Path::new(FIXTURES).join("ca-a.pem"), dir.join("ch-ca.pem")).unwrap();
    let text = std::fs::read_to_string(Path::new(FIXTURES).join("local.hcl"))
        .unwrap()
        .replace("/run/secrets/clickhouse/password", &dir.join("ch.pw").display().to_string())
        .replace("/run/secrets/clickhouse/ca.pem", &dir.join("ch-ca.pem").display().to_string())
        .replace("/var/lib/hune/dashboards", &volume.display().to_string());
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// A volume with two folders and two dashboards.
fn seeded_volume(dir: &Path, name: &str) -> PathBuf {
    let root = dir.join(name);
    for (folder, title) in [("transit", "Transit desk"), ("ops", "Operations")] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(
            root.join(folder).join("_folder.json"),
            format!("{{\n  \"format_version\": 1,\n  \"title\": \"{title}\"\n}}\n"),
        )
        .unwrap();
    }
    std::fs::write(root.join("transit/nodes.json"), DASHBOARD).unwrap();
    let second = DASHBOARD
        .replace("\"uid\": \"nodes\"", "\"uid\": \"second\"")
        .replace("\"title\": \"Nodes\"", "\"title\": \"Second\"");
    std::fs::write(root.join("ops/second.json"), second).unwrap();
    std::fs::canonicalize(&root).unwrap()
}

fn empty_volume(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir.join(name)).unwrap();
    std::fs::canonicalize(dir.join(name)).unwrap()
}

/// Makes a database that has its schema and no row: the import of an empty directory makes the schema.
fn prepared_database(env: &PgEnv, dir: &Path, label: &str) -> String {
    let db = env.fresh_database(label);
    let config = env.write_config(dir, &format!("{label}-prepare.hcl"), &db, Role::App, false, (18080, 19090));
    let empty = dir.join(format!("{label}-empty"));
    std::fs::create_dir_all(&empty).unwrap();
    let out = run_path("import", &config, &["--from", empty.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    db
}

/// The lines of the standard output of a store command that are not events: the report.
fn report_of(stdout: &[u8]) -> String {
    text(stdout).lines().filter(|l| !l.starts_with('{')).map(|l| format!("{l}\n")).collect()
}

/// The events (JSON lines) of the standard output of a store command.
fn events_of_command(stdout: &[u8]) -> Vec<serde_json::Value> {
    text(stdout).lines().filter(|l| l.starts_with('{')).map(|l| serde_json::from_str(l).unwrap()).collect()
}

const SIXTEEN_TABLES: &str = "DO $$ BEGIN ASSERT (SELECT count(*) FROM pg_tables WHERE schemaname = 'public' \
                              AND tablename LIKE 'hune_%') = 16, 'the sixteen tables'; END $$";
/// Drops the sixteen tables of schema 4 (26.4 rule 1).
const DROP_ALL_TABLES: &str = "DROP TABLE public.hune_alert_outbox, public.hune_alert_incident_channels, public.hune_alert_members, \
     public.hune_alert_transitions, public.hune_alert_incidents, public.hune_alert_series, public.hune_alert_values, \
     public.hune_alert_run_log, public.hune_alert_runs, public.hune_alert_silences, public.hune_alert_versions, \
     public.hune_alerts, public.hune_versions, public.hune_dashboards, public.hune_folders, public.hune_schema";
const NO_TABLE: &str = "DO $$ BEGIN ASSERT (SELECT count(*) FROM pg_tables WHERE schemaname = 'public' \
                        AND tablename LIKE 'hune_%') = 0, 'no table'; END $$";

// ---- Tests without a server ----

#[test]
fn the_commands_that_made_the_schema_before_are_unknown_commands() {
    for name in ["migrate-store", "migrate-documents"] {
        for args in [vec![name], vec![name, "-c", "/a"]] {
            let out = run(&args);
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert!(out.stdout.is_empty());
            let err = text(&out.stderr);
            assert!(err.starts_with(&format!("hune: unknown command \"{name}\"\nusage: hune <command>")), "{err}");
            assert!(!err.lines().skip(1).any(|l| l.contains("migrate")), "the usage names no such command: {err}");
        }
    }
}

fn env_without_server() -> PgEnv {
    PgEnv {
        docker: "unused".to_owned(),
        container: "unused".to_owned(),
        host: "127.0.0.1".to_owned(),
        port: free_port(),
        owner_user: "hune_owner".to_owned(),
        owner_password: "ownerpw".to_owned(),
        app_user: "hune_app".to_owned(),
        app_password: "apppw".to_owned(),
        ca_file: PathBuf::new(),
        server_name: "localhost".to_owned(),
    }
}

#[test]
fn the_commands_stop_with_1_when_postgres_does_not_answer() {
    // No server: the port is closed. A command does not wait, unlike `serve` (5.29, step 1).
    let env = env_without_server();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let app = env.write_config(&d, "app.hcl", "hune", Role::App, false, (18080, 19090));
    let started = Instant::now();
    let want = format!("storage.postgres: cannot connect to 127.0.0.1:{}", env.port);
    for (command, rest) in [("export", vec!["--to", d.join("out").to_str().unwrap()]), ("restore", vec!["--uid", "x"])]
    {
        let out = run_path(command, &app, &rest);
        assert_eq!(out.status.code(), Some(1), "{command}");
        assert!(text(&out.stderr).starts_with(&want), "{command}: {}", text(&out.stderr));
        assert!(!text(&out.stderr).contains("apppw"));
    }
    // The commands that write run the schema work first: the owner connection fails, and no command waits.
    let empty = d.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let out = run_path("import", &app, &["--from", empty.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let want_owner = format!("storage.postgres.owner: cannot connect to 127.0.0.1:{} as hune_owner", env.port);
    assert!(text(&out.stderr).starts_with(&want_owner), "{}", text(&out.stderr));
    assert!(!text(&out.stderr).contains("ownerpw"));
    let events = events_of_command(&out.stdout);
    assert!(events.is_empty(), "no plan: the connection failed before it: {events:?}");
    let volume = empty_volume(&d, "v");
    let vol_cfg = volume_config(&d, "v.hcl", &volume);
    let out = Command::new(BIN).args(["copy-store", "--from"]).arg(&vol_cfg).arg("--to").arg(&app).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).starts_with(&format!("target: {want_owner}")), "{}", text(&out.stderr));
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn print_config_shows_the_owner_block_with_its_sources_and_hides_the_secrets() {
    let env = env_without_server();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let app = env.write_config(&d, "app.hcl", "hune", Role::App, false, (18080, 19090));
    let out = run_path("print-config", &app, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let shown = text(&out.stdout);
    assert!(!shown.contains("ownerpw") && !shown.contains("apppw"), "{shown}");
    let line = |key: &str| {
        shown.lines().find(|l| l.starts_with(&format!("{key} "))).unwrap_or_else(|| panic!("{key}: {shown}")).to_owned()
    };
    assert!(line("storage.postgres.owner.password").contains("<hidden>"), "{shown}");
    assert!(line("storage.postgres.owner.password").contains("file:"), "{shown}");
    assert!(line("storage.postgres.owner.user").contains("hune_owner"), "{shown}");
    assert!(line("storage.postgres.owner.host").contains("127.0.0.1"), "{shown}");
    assert!(line("storage.postgres.schema_lock_timeout").contains("10s"), "{shown}");
    assert!(line("storage.postgres.schema_version").contains("= 4"), "{shown}");
    // The database is never contacted: nothing listens on the port.
}

// ---- Tests with a server (ignored) ----

/// `import` into an empty database that the owner role owns makes the schema. The events are JSON lines before the
/// report.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_import_into_an_empty_database_makes_the_schema() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let a = seeded_volume(&d, "a");
    let db = env.fresh_database("import_empty");
    let pg = env.write_config(&d, "pg.hcl", &db, Role::App, true, (18080, 19090));
    env.admin(&db, NO_TABLE);
    let out = run_path("import", &pg, &["--from", a.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
    let events = events_of_command(&out.stdout);
    assert_eq!(names(&events), ["store.schema.plan", "store.schema.created"], "{}", text(&out.stdout));
    assert_eq!(
        (events[0]["from"].as_i64(), events[0]["to"].as_i64(), events[0]["steps"].as_str()),
        (Some(0), Some(4), Some(""))
    );
    assert_eq!((events[1]["from"].as_i64(), events[1]["to"].as_i64()), (Some(0), Some(4)));
    assert!(events[1]["ts"].as_str().unwrap().ends_with('Z'));
    assert_eq!(report_of(&out.stdout), "folders: 2\ndashboards: 2\nversions: 0\nalerts: 0\nalert_versions: 0\n");
    env.admin(&db, SIXTEEN_TABLES);
    assert_eq!(env.query(&db, "SELECT version || ',' || min_reader FROM public.hune_schema"), "4,3");
    // The target is not empty now: the second import stops with 1, and the schema work reports `current`.
    let again = run_path("import", &pg, &["--from", a.to_str().unwrap()]);
    assert_eq!(again.status.code(), Some(1));
    assert_eq!(names(&events_of_command(&again.stdout)), ["store.schema.plan", "store.schema.current"]);
}

/// `export`, `restore` and `copy-store` (the source) of a database with no schema stop with 1 and make nothing.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_the_commands_that_read_never_make_the_schema() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let db = env.fresh_database("no_schema_read");
    let pg = env.write_config(&d, "pg.hcl", &db, Role::App, false, (18080, 19090));
    let want = "storage.postgres: the database has no Hune schema; a start of serve, import or copy-store with a binary of schema number 4 makes it\n";
    let export_dir = d.join("exported");
    let out = run_path("export", &pg, &["--to", export_dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), want);
    assert!(out.stdout.is_empty());
    env.admin(&db, NO_TABLE);
    assert!(!export_dir.join("transit").exists());
    let out = run_path("restore", &pg, &["--uid", "nodes"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), want);
    env.admin(&db, NO_TABLE);
    let volume = empty_volume(&d, "v");
    let vol_cfg = volume_config(&d, "v.hcl", &volume);
    let out = Command::new(BIN).args(["copy-store", "--from"]).arg(&pg).arg("--to").arg(&vol_cfg).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), format!("source: {want}"));
    env.admin(&db, NO_TABLE);
    // The schema of an older number is not upgraded by these commands either.
    let old = env.legacy_database("read_old", 2, "SELECT 1");
    let old_cfg = env.write_config(&d, "old.hcl", &old, Role::App, false, (18080, 19090));
    let out = run_path("export", &old_cfg, &["--to", d.join("exported-old").to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr)
            .starts_with("storage.postgres: database schema number 2 is lower than the schema number 4 of this binary"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(env.query(&old, "SELECT version FROM public.hune_schema"), "2");
    assert_eq!(env.query(&old, "SELECT count(*) FROM information_schema.columns WHERE table_name = 'hune_schema' AND column_name = 'min_reader'"), "0");
}

/// `serve` as a process: the schema is made at start, the log has the events, the API works, and a stop gives 0.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_serve_binary_makes_the_schema_runs_the_api_and_refuses_the_owner_role() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let db = env.fresh_database("serve_bin");
    let ports = (free_port(), free_port());
    let app = env.write_config(&d, "app.hcl", &db, Role::App, true, ports);
    let server = Server::start(&app, ports);
    let json = ("Content-Type", "application/json");
    let a = server.call("POST", "/api/folders", &[json], r#"{"id":"transit","title":"Transit desk"}"#);
    assert_eq!(a.status, 201, "{}", a.body);
    let body = format!("{{\"folder\":\"transit\",\"document\":{DASHBOARD}}}");
    let k1 = key(1);
    let created = server.call("POST", "/api/dashboards", &[json, ("Idempotency-Key", &k1)], &body);
    assert_eq!(created.status, 201, "{}", created.body);
    let e1 = created.header("etag").unwrap().to_owned();
    let doc2 = DASHBOARD.replace("\"title\": \"Nodes\"", "\"title\": \"Nodes v2\"");
    let (k2, k3) = (key(2), key(3));
    let save = |if_match: &str, doc: &str, id: &str| {
        let body = format!("{{\"message\":\"m\",\"document\":{doc}}}");
        server.call("PUT", "/api/dashboards/nodes", &[json, ("If-Match", if_match), ("Idempotency-Key", id)], &body)
    };
    let saved = save(&e1, &doc2, &k2);
    assert_eq!(saved.status, 200, "{}", saved.body);
    assert_eq!(saved.json()["version"], 2);
    let doc3 = DASHBOARD.replace("\"title\": \"Nodes\"", "\"title\": \"Nodes v3\"");
    let stale = save(&e1, &doc3, &k3);
    assert_eq!(stale.status, 409, "{}", stale.body);
    assert_eq!(stale.json()["error"]["code"], "conflict");
    assert_eq!(stale.json()["error"]["current_version"], 2);
    let hist = server.call("GET", "/api/dashboards/nodes/history", &[], "").json();
    assert_eq!(hist["items"].as_array().unwrap().len(), 2);
    let stopped = server.stop();
    assert_eq!(stopped.status.code(), Some(0), "{}", text(&stopped.stderr));
    let log = events(&stopped.stdout);
    let list = names(&log);
    for want in [
        "server.config",
        "store.schema.plan",
        "store.schema.created",
        "store.loaded",
        "server.listening",
        "server.ready",
        "server.stopped",
    ] {
        assert!(list.contains(&want), "{want} in {list:?}");
    }
    let at = |n: &str| list.iter().position(|x| *x == n).unwrap();
    assert!(at("store.schema.plan") < at("store.schema.created") && at("store.schema.created") < at("server.ready"));
    let loaded = log.iter().find(|e| e["event"] == "store.loaded").unwrap();
    assert_eq!(loaded["backend"], "postgres");
    assert!(!text(&stopped.stdout).contains("apppw"), "the log holds no password");
    assert!(!text(&stopped.stdout).contains("ownerpw"), "the log holds no owner password");
    // The effective configuration of the start log shows the owner block, its source and the hidden password.
    let config = log.iter().find(|e| e["event"] == "server.config").unwrap();
    assert_eq!(config["config"]["storage.postgres.owner.password"], "<hidden>");
    assert_eq!(config["config"]["storage.postgres.owner.user"], env.owner_user.as_str());
    // The owner role as the user of the application: C37 stops the start at the load of the file.
    let owner_serve = env.write_config(&d, "owner-serve.hcl", &db, Role::Owner, false, (free_port(), free_port()));
    let out = run_path("serve", &owner_serve, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("storage.postgres.owner.user"), "{}", text(&out.stderr));
    assert!(!names(&events(&out.stdout)).contains(&"server.ready"));
}

/// A refusal of the schema work stops the process with 1 at once: `store.schema.refused` with the key,
/// `server.start_failed`, no plan, no `server.ready`, no retry.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_serve_binary_stops_with_1_on_a_foreign_table() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let db = env.fresh_database("serve_foreign");
    env.admin(&db, "CREATE TABLE public.not_hune (id integer)");
    let ports = (free_port(), free_port());
    let cfg = env.write_config(&d, "pg.hcl", &db, Role::App, false, ports);
    let started = Instant::now();
    let out = run_path("serve", &cfg, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(started.elapsed() < Duration::from_secs(10), "no retry");
    let log = events(&out.stdout);
    let list = names(&log);
    let tail: Vec<&str> = list.iter().copied().skip_while(|n| !n.starts_with("store.schema.")).collect();
    assert_eq!(tail, ["store.schema.refused", "server.start_failed"], "no plan, no retry: {list:?}");
    let refused = log.iter().find(|e| e["event"] == "store.schema.refused").unwrap();
    assert_eq!(
        (refused["level"].as_str(), refused["key"].as_str()),
        (Some("error"), Some("storage.postgres.database"))
    );
    assert!(refused["reason"].as_str().unwrap().contains("not_hune"), "{refused}");
    let failed = log.last().unwrap();
    assert_eq!((failed["step"].as_str(), failed["error"].as_str()), (Some("store.open"), refused["reason"].as_str()));
    env.admin(&db, NO_TABLE);
}

/// A role that is neither the owner nor the application role has CONNECT and TEMPORARY on the database through
/// PUBLIC. The start of `serve` makes the rights exact: the role cannot connect any more ("permission denied for
/// database"), and the application role can.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_serve_binary_takes_the_database_rights_from_public_and_other_roles() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let db = env.fresh_database("serve_acl");
    let third = env.plain_role("acl", "thirdpw");
    // Before the start the role reaches the database through PUBLIC.
    env.connect_as(&third, "thirdpw", &db).expect("the third role connects before the start");
    let has = |role: &str, right: &str| {
        env.query("postgres", &format!("SELECT has_database_privilege('{role}', '{db}', '{right}')"))
    };
    assert_eq!((has(&third, "CONNECT").as_str(), has(&third, "TEMP").as_str()), ("t", "t"));
    let ports = (free_port(), free_port());
    let cfg = env.write_config(&d, "pg.hcl", &db, Role::App, false, ports);
    let mut live = Live::spawn(&cfg, ports, &d.join("run.log"));
    live.wait_ready();
    let refused = env.connect_as(&third, "thirdpw", &db).expect_err("the third role cannot connect after the start");
    assert!(refused.contains("permission denied for database"), "{refused}");
    assert_eq!((has(&third, "CONNECT").as_str(), has(&third, "TEMP").as_str()), ("f", "f"));
    env.connect_as(&env.app_user, &env.app_password, &db).expect("the application role connects");
    assert_eq!(has(&env.app_user, "CONNECT"), "t");
    assert_eq!((has(&env.app_user, "TEMP").as_str(), has(&env.app_user, "CREATE").as_str()), ("f", "f"));
    assert_eq!(live.terminate(), 0);
    env.admin("postgres", &format!("DROP ROLE \"{third}\""));
}

/// The binary is killed with SIGKILL while a step of the schema work waits for a lock: the version does not
/// change, and the next start finishes the upgrade with the rows unchanged.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_serve_binary_killed_in_the_middle_of_the_schema_work_finishes_at_the_next_start() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let (rows, _) = legacy_rows();
    let db = env.legacy_database("serve_kill9", 2, &rows);
    let rows_before = env.query(&db, ALL_ROWS);
    // A session holds a lock on `hune_schema`: the step 3 (ALTER TABLE) waits for it.
    let holder = env.hold_schema_table(&db);
    let ports = (free_port(), free_port());
    let cfg = env.write_config_lock(&d, "pg.hcl", &db, Role::App, false, ports, "30s");
    let mut first = Live::spawn(&cfg, ports, &d.join("first.log"));
    let waiting = format!(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = '{db}' AND wait_event_type = 'Lock' \
         AND query LIKE '%ALTER TABLE public.hune_schema ADD COLUMN%' AND pid <> pg_backend_pid()"
    );
    let started = Instant::now();
    while env.query("postgres", &waiting) != "1" {
        assert!(!first.child.exited(), "the server stopped: {:?}", first.names());
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the step does not wait: {:?}",
            first.events().iter().skip(3).collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(first.names().contains(&"store.schema.plan".to_owned()));
    assert!(!first.names().contains(&"store.schema.migrated".to_owned()));
    first.kill9();
    drop(holder);
    // The server of PostgreSQL ends the orphan session when the lock is free.
    let sessions =
        format!("SELECT count(*) FROM pg_stat_activity WHERE datname = '{db}' AND application_name = 'hune'");
    let started = Instant::now();
    while env.query("postgres", &sessions) != "0" {
        assert!(started.elapsed() < Duration::from_secs(40), "an orphan session stays");
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(env.query(&db, "SELECT version FROM public.hune_schema"), "2", "the version did not change");
    assert_eq!(
        env.query(&db, "SELECT count(*) FROM information_schema.columns WHERE table_name = 'hune_schema' AND column_name = 'min_reader'"),
        "0"
    );
    assert_eq!(env.query(&db, ALL_ROWS), rows_before);
    // The next start finishes the upgrade.
    let mut second = Live::spawn(&cfg, ports, &d.join("second.log"));
    second.wait_ready();
    let list = second.names();
    let schema: Vec<&String> = list.iter().filter(|n| n.starts_with("store.schema.")).collect();
    assert_eq!(schema, ["store.schema.plan", "store.schema.migrated", "store.schema.migrated"], "{list:?}");
    assert_eq!(env.query(&db, "SELECT version || ',' || min_reader FROM public.hune_schema"), "4,3");
    assert_eq!(env.query(&db, ALL_ROWS), rows_before);
    assert_eq!(second.terminate(), 0);
}

/// A running `serve` of schema 3: the admin applies an expand-only step 4 and moves the row to N = 4 and K = 3. The
/// process keeps serving (the window holds) and its API still writes. Then K moves to 4: the next poll writes
/// `store.schema.refused`, the process stops and the exit code is 1.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_serve_binary_keeps_serving_in_the_window_and_exits_with_1_outside_it() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let db = env.fresh_database("serve_window");
    let ports = (free_port(), free_port());
    let cfg = env.write_config(&d, "pg.hcl", &db, Role::App, false, ports);
    let mut live = Live::spawn(&cfg, ports, &d.join("run.log"));
    live.wait_ready();
    env.admin(
        &db,
        "CREATE TABLE public.hune_x (id integer); UPDATE public.hune_schema SET version = 5, min_reader = 3",
    );
    std::thread::sleep(Duration::from_millis(3500));
    assert_eq!(live.readyz(), Some(200), "the process keeps serving inside the window");
    assert!(!live.child.exited());
    let created = http(
        live.api,
        "POST",
        "/api/folders",
        &[("Content-Type", "application/json")],
        r#"{"id":"transit","title":"Transit desk"}"#,
    )
    .unwrap();
    assert_eq!(created.status, 201, "{}", created.body);
    assert!(!live.names().contains(&"store.schema.refused".to_owned()));
    env.admin(&db, "UPDATE public.hune_schema SET min_reader = 5");
    assert_eq!(live.wait_exit(Duration::from_secs(40)), 1);
    let log = live.events();
    let list = live.names();
    let refused = log.iter().find(|e| e["event"] == "store.schema.refused").expect("store.schema.refused");
    assert_eq!(refused["key"], "storage.postgres.database");
    assert!(refused["reason"].as_str().unwrap().contains("left the window"), "{refused}");
    let at = |n: &str| list.iter().position(|x| x == n).unwrap();
    assert!(
        at("store.schema.refused") < at("server.stopping") && at("server.stopping") < at("server.stopped"),
        "{list:?}"
    );
    assert!(!list.contains(&"server.start_failed".to_owned()));
}

/// The table of the schema is dropped under a running `serve`: the exit code is 1 and the process never makes the
/// schema again.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_serve_binary_exits_with_1_when_the_schema_is_dropped() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let db = env.fresh_database("serve_dropped");
    let ports = (free_port(), free_port());
    let cfg = env.write_config(&d, "pg.hcl", &db, Role::App, false, ports);
    let mut live = Live::spawn(&cfg, ports, &d.join("run.log"));
    live.wait_ready();
    env.admin(&db, DROP_ALL_TABLES);
    assert_eq!(live.wait_exit(Duration::from_secs(40)), 1);
    assert!(live.names().contains(&"store.schema.refused".to_owned()), "{:?}", live.names());
    env.admin(&db, NO_TABLE);
}

#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_copy_store_volume_to_postgres_to_volume_is_byte_equal() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let a = seeded_volume(&d, "a");
    let cfg_a = volume_config(&d, "a.hcl", &a);
    let db = env.fresh_database("copy_roundtrip");
    let pg = env.write_config(&d, "pg.hcl", &db, Role::App, false, (18080, 19090));
    let copy = |from: &Path, to: &Path| {
        Command::new(BIN)
            .args(["copy-store", "--from"])
            .arg(from)
            .arg("--to")
            .arg(to)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    // Volume to PostgreSQL: the target is empty and has no schema, so the copy makes it (the events come first).
    let out = copy(&cfg_a, &pg);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(report_of(&out.stdout), "folders: 2\ndashboards: 2\nversions: 0\nalerts: 0\nalert_versions: 0\n");
    assert_eq!(names(&events_of_command(&out.stdout)), ["store.schema.plan", "store.schema.created"]);
    // PostgreSQL to a second volume.
    let c = empty_volume(&d, "c");
    let cfg_c = volume_config(&d, "c.hcl", &c);
    let out = copy(&pg, &cfg_c);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "folders: 2\ndashboards: 2\nversions: 0\nalerts: 0\nalert_versions: 0\n");
    let (before, after) = (tree(&a), tree(&c));
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        ["ops/_folder.json", "ops/second.json", "transit/_folder.json", "transit/nodes.json"]
    );
    assert_same_tree(&before, &after, "volume to PostgreSQL to volume");
    // The target is not empty now: the copy stops with 1 and changes nothing.
    let out = copy(&cfg_a, &pg);
    assert_eq!(out.status.code(), Some(1));
    assert!(!text(&out.stderr).is_empty());
    // PostgreSQL to PostgreSQL.
    let db2 = env.fresh_database("copy_pg2pg");
    let pg2 = env.write_config(&d, "pg2.hcl", &db2, Role::App, false, (18080, 19090));
    assert_eq!(copy(&pg, &pg2).status.code(), Some(0));
    let e = empty_volume(&d, "e");
    assert_eq!(copy(&pg2, &volume_config(&d, "e.hcl", &e)).status.code(), Some(0));
    assert_same_tree(&before, &tree(&e), "PostgreSQL to PostgreSQL to volume");
    // A source database without a schema: the copy stops and does not make the schema of a source.
    let bare = env.fresh_database("copy_bare");
    let bare_cfg = env.write_config(&d, "bare.hcl", &bare, Role::App, false, (18080, 19090));
    let out = copy(&bare_cfg, &cfg_c);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        text(&out.stderr),
        "source: storage.postgres: the database has no Hune schema; a start of serve, import or copy-store \
         with a binary of schema number 4 makes it\n"
    );
    env.admin(&bare, NO_TABLE);
}

#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_export_import_and_restore() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let a = seeded_volume(&d, "a");
    let want = tree(&a);
    let cfg_a = volume_config(&d, "a.hcl", &a);
    let db1 = env.fresh_database("exim1");
    let pg1 = env.write_config(&d, "pg1.hcl", &db1, Role::App, false, (18080, 19090));
    let out = Command::new(BIN).args(["copy-store", "--from"]).arg(&cfg_a).arg("--to").arg(&pg1).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // Export from PostgreSQL.
    let export_dir = d.join("exported");
    let out = run_path("export", &pg1, &["--to", export_dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "folders: 2\ndashboards: 2\nversions: 0\nalerts: 0\nalert_versions: 0\n");
    assert_same_tree(&want, &tree(&export_dir), "export");
    // Import into the empty store of a second database, and into a store that is not empty.
    let db2 = env.fresh_database("exim2");
    let pg2 = env.write_config(&d, "pg2.hcl", &db2, Role::App, false, (18080, 19090));
    let out = run_path("import", &pg2, &["--from", export_dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("dashboards: 2"));
    let again = run_path("import", &pg2, &["--from", export_dir.to_str().unwrap()]);
    assert_eq!(again.status.code(), Some(1));
    let second_export = d.join("exported2");
    assert_eq!(run_path("export", &pg2, &["--to", second_export.to_str().unwrap()]).status.code(), Some(0));
    assert_same_tree(&want, &tree(&second_export), "export after import");
    // `restore` never changes the schema: the version row (with its time) and the objects stay as they are.
    let schema_state = "SELECT (SELECT version || ',' || min_reader || ',' || updated_at FROM public.hune_schema) || '#' || \
         (SELECT string_agg(c.relname || ':' || c.relowner::regrole::text || ':' || coalesce(c.relacl::text, ''), ',' ORDER BY c.relname) \
          FROM pg_class c WHERE c.relnamespace = 'public'::regnamespace)";
    let schema_before = env.query(&db1, schema_state);
    // Restore: the dashboard exists, so the command refuses.
    let out = run_path("restore", &pg1, &["--uid", "nodes"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), "the dashboard exists; restore a version in the editor\n");
    // Delete it through `serve`, then restore it.
    let ports = (free_port(), free_port());
    let serve_cfg = env.write_config(&d, "serve1.hcl", &db1, Role::App, false, ports);
    let server = Server::start(&serve_cfg, ports);
    let got = server.call("GET", "/api/dashboards/nodes", &[], "");
    assert_eq!(got.status, 200);
    let etag = got.header("etag").unwrap().to_owned();
    let id = key(9);
    let del = server.call("DELETE", "/api/dashboards/nodes", &[("If-Match", &etag), ("Idempotency-Key", &id)], "");
    assert_eq!(del.status, 200, "{}", del.body);
    assert_eq!(server.stop().status.code(), Some(0));
    let out = run_path("restore", &pg1, &["--uid", "nodes"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).starts_with("version: 3\netag: "), "{}", text(&out.stdout));
    // A uid that never existed, and an unknown version.
    assert_eq!(run_path("restore", &pg1, &["--uid", "never-seen"]).status.code(), Some(1));
    assert_eq!(env.query(&db1, schema_state), schema_before, "restore did not change the schema");
    // The restored store exports the same bytes again.
    let third = d.join("exported3");
    assert_eq!(run_path("export", &pg1, &["--to", third.to_str().unwrap()]).status.code(), Some(0));
    let mut exported = tree(&third);
    // The versions of the history come with the export: 1 (the import), 2 (the tombstone) and 3 (the restore).
    let history: Vec<String> = exported.keys().filter(|k| k.starts_with(".history/")).cloned().collect();
    assert_eq!(
        history,
        [
            ".history/nodes/1.json",
            ".history/nodes/1.meta.json",
            ".history/nodes/2.meta.json",
            ".history/nodes/3.json",
            ".history/nodes/3.meta.json"
        ]
    );
    assert_eq!(exported[".history/nodes/3.json"], want["transit/nodes.json"], "the restored version");
    exported.retain(|k, _| !k.starts_with(".history/"));
    assert_same_tree(&want, &exported, "export after restore");
    // The owner role as the user of the application: C37 stops the command at the load of the file.
    let owner = env.write_config(&d, "owner1.hcl", &db1, Role::Owner, false, (18080, 19090));
    let out = run_path("export", &owner, &["--to", d.join("by-owner").to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("storage.postgres.owner.user"), "{}", text(&out.stderr));
}

/// A row of format 1 on PostgreSQL (4.42): the commands read it in memory. `export` and `copy-store` show the
/// document of the current format, and the row keeps its bytes and its etag.
#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_a_row_of_format_1_is_read_in_memory_and_exported_as_format_3() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let a = seeded_volume(&d, "a");
    let cfg_a = volume_config(&d, "a.hcl", &a);
    let db = env.fresh_database("fmt1");
    let pg = env.write_config(&d, "pg.hcl", &db, Role::App, false, (18080, 19090));
    let out = Command::new(BIN).args(["copy-store", "--from"]).arg(&cfg_a).arg("--to").arg(&pg).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    // Put the document `second` back in format 1, as a store written by an earlier binary holds it.
    let old = include_str!("../../../tests/fixtures/dashboards/format1/nodes.json")
        .replace("\"uid\": \"nodes\"", "\"uid\": \"second\"")
        .replace("\"title\": \"Nodes\"", "\"title\": \"Second\"");
    let etag = hune_store::Etag::of(old.as_bytes()).to_hex();
    env.admin(
        &db,
        &format!(
            "UPDATE hune_dashboards SET document = $doc${old}$doc$, etag = '{etag}', format_version = 1 WHERE uid = 'second'"
        ),
    );
    let want = DASHBOARD
        .replace("\"uid\": \"nodes\"", "\"uid\": \"second\"")
        .replace("\"title\": \"Nodes\"", "\"title\": \"Second\"");
    // The export shows the upgraded document, and the history of the row has no version of its own.
    let export_dir = d.join("exported");
    let out = run_path("export", &pg, &["--to", export_dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let got = tree(&export_dir);
    assert_eq!(text(&got["ops/second.json"]), want);
    // A copy into a volume does the same, and the volume verifies its copy against the source.
    let target = empty_volume(&d, "copy");
    let cfg_t = volume_config(&d, "t.hcl", &target);
    let out = Command::new(BIN).args(["copy-store", "--from"]).arg(&pg).arg("--to").arg(&cfg_t).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(std::fs::read_to_string(target.join("ops/second.json")).unwrap(), want);
    // Neither command wrote the row.
    env.admin(
        &db,
        &format!(
            "DO $$ BEGIN ASSERT (SELECT etag FROM hune_dashboards WHERE uid = 'second') = '{etag}' \
             AND (SELECT document FROM hune_dashboards WHERE uid = 'second') = $doc${old}$doc$ \
             AND (SELECT format_version FROM hune_dashboards WHERE uid = 'second') = 1, 'the row is unchanged'; END $$"
        ),
    );
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
#[ignore = "needs PostgreSQL: tests/ci/pgwire.sh"]
fn pg_import_grafana_writes_the_same_documents_as_the_volume() {
    let env = PgEnv::from_env();
    let dir = tempfile::tempdir().unwrap();
    let d = std::fs::canonicalize(dir.path()).unwrap();
    let fixtures = Path::new(FIXTURES).join("..");
    let export = d.join("export");
    copy_dir(&fixtures.join("grafana/export"), &export);
    let folders = d.join("folders.map.json");
    std::fs::rename(export.join("folders.map.json"), &folders).unwrap();
    let accept = fixtures.join("grafana/accept.txt");
    let import = |config: &Path, write: bool| {
        let mut cmd = Command::new(BIN);
        cmd.arg("import-grafana").arg("--in").arg(&export).args(["--source-map", "clickhouse=prod", "--folders"]);
        cmd.arg(&folders).arg("--accept").arg(&accept).args(["--link-prefix", "/grafana/=/dashboards/", "-c"]);
        cmd.arg(config);
        if write {
            cmd.arg("--write");
        }
        cmd.stdin(Stdio::null()).output().unwrap()
    };
    // The volume gives the reference.
    let volume = empty_volume(&d, "v");
    let volume_cfg = volume_config(&d, "v.hcl", &volume);
    let out = import(&volume_cfg, true);
    assert_eq!(out.status.code(), Some(0), "{}{}", text(&out.stdout), text(&out.stderr));
    let mut want = tree(&volume);
    want.retain(|k, _| !k.starts_with(".history/"));
    assert!(want.keys().any(|k| k.ends_with(".json") && !k.contains("_folder")), "the import wrote documents");
    // PostgreSQL: a dry run reads only, the write makes the same documents.
    let db = prepared_database(&env, &d, "grafana");
    let pg = env.write_config(&d, "pg.hcl", &db, Role::App, false, (18080, 19090));
    let dry = import(&pg, false);
    assert_eq!(dry.status.code(), Some(0), "{}{}", text(&dry.stdout), text(&dry.stderr));
    let empty_export = d.join("empty-export");
    assert_eq!(run_path("export", &pg, &["--to", empty_export.to_str().unwrap()]).status.code(), Some(0));
    assert!(tree(&empty_export).is_empty(), "the dry run wrote nothing");
    let out = import(&pg, true);
    assert_eq!(out.status.code(), Some(0), "{}{}", text(&out.stdout), text(&out.stderr));
    let exported = d.join("exported");
    assert_eq!(run_path("export", &pg, &["--to", exported.to_str().unwrap()]).status.code(), Some(0));
    let mut got = tree(&exported);
    got.retain(|k, _| !k.starts_with(".history/"));
    assert_same_tree(&want, &got, "import-grafana on PostgreSQL");
    // A second write changes nothing (the plan finds each dashboard unchanged).
    let again = import(&pg, true);
    assert_eq!(again.status.code(), Some(0), "{}{}", text(&again.stdout), text(&again.stderr));
}

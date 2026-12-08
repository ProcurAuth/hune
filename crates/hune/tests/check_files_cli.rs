// SPDX-License-Identifier: MIT OR Apache-2.0
//! Black-box tests of `hune check-files` (13.19a) with the real binary: K27 and AL-K17 of 32.11.
//!
//! The configuration files name secret files and CA files that do not exist: the command reads none of them. Each
//! test copies the volume `tests/fixtures/volumes/check-files/good` to a temporary directory and adds its faults.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Out {
    /// The lines of the standard error that are not warnings: the faults and the errors.
    fn faults(&self) -> Vec<&str> {
        self.stderr.lines().filter(|l| !l.starts_with("warning: ")).collect()
    }

    /// The lines of the standard error that are warnings.
    fn warnings(&self) -> Vec<&str> {
        self.stderr.lines().filter(|l| l.starts_with("warning: ")).collect()
    }
}

fn repo(path: &str) -> PathBuf {
    Path::new(REPO).join(path)
}

fn s(path: &Path) -> String {
    path.to_str().expect("utf-8 path").to_owned()
}

/// Run the binary with an empty environment, so no variable of the test process leaks in.
fn hune<S: AsRef<OsStr>>(args: &[S]) -> Out {
    let out = Command::new(env!("CARGO_BIN_EXE_hune"))
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .expect("run the binary");
    Out {
        code: out.status.code().expect("an exit code"),
        stdout: String::from_utf8(out.stdout).expect("utf-8"),
        stderr: String::from_utf8(out.stderr).expect("utf-8"),
    }
}

fn check_files(config: &Path) -> Out {
    hune(&["check-files", "--config", &s(config)])
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The name, the size and the time of change of each entry under `root`, by the path relative to the root.
fn tree(root: &Path) -> BTreeMap<String, (bool, u64, SystemTime)> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, (bool, u64, SystemTime)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let meta = fs::symlink_metadata(entry.path()).unwrap();
            let rel = entry.path().strip_prefix(root).unwrap().display().to_string();
            out.insert(rel, (meta.is_dir(), meta.len(), meta.modified().unwrap()));
            if meta.is_dir() {
                walk(root, &entry.path(), out);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

struct Fx {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fx {
    fn new() -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        Fx { _dir: dir, root }
    }

    /// A copy of the good fixture volume at `<root>/<name>`.
    fn volume(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        copy_dir(&repo("tests/fixtures/volumes/check-files/good"), &path);
        path
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::write(&path, text).unwrap();
        path
    }

    /// The local file (13.16) with its primary volume at `volume`. The password file and the CA file of its
    /// `clickhouse` block do not exist, and its user comes from a variable that is not set.
    fn local(&self, volume: &Path) -> String {
        let text = fs::read_to_string(repo("tests/fixtures/config/local.hcl"))
            .unwrap()
            .replace("/var/lib/hune/dashboards", &s(volume))
            .replace("/run/secrets/clickhouse/password", &s(&self.root.join("missing/password")))
            .replace("/run/secrets/clickhouse/ca.pem", &s(&self.root.join("missing/ca.pem")))
            .replace("user               = \"hune\"", "user_env           = \"HUNE_TEST_NOT_SET\"");
        assert!(text.contains("user_env"), "the replacement of the user must apply");
        text
    }

    /// The read-only example of 29.11 with its volume `lab` at `volume`. No secret file and no CA file exists.
    fn read_only(&self, volume: &Path) -> String {
        let text = fs::read_to_string(repo("tests/fixtures/config/read-only.hcl"))
            .unwrap()
            .replace("/var/lib/hune/dashboards", &s(volume));
        assert!(text.contains(&s(volume)));
        text
    }
}

// ---------------------------------------------------------------------------------------
// K27: the command, its faults, its exit codes and its read mode.
// ---------------------------------------------------------------------------------------

#[test]
fn k27_a_good_volume_gives_no_fault_and_the_exit_code_0() {
    let fx = Fx::new();
    let volume = fx.volume("volume");
    let config = fx.write("hune.hcl", &fx.local(&volume));
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    // The configuration warnings of 13.15 only: the module is off, so the alert file is an ignored entry (13.19a item
    // 8).
    assert_eq!(out.faults(), Vec::<&str>::new());
    assert_eq!(
        out.warnings(),
        [
            "warning: access.mode: access.mode is open: Hune checks no identity and asks no PDP. A proxy that authenticates the users must guard each route of server.listen.".to_owned(),
            format!(
                "warning: storage.volume: the entry {}/otel/api-errors.alert.json is ignored: file that is not a dashboard file",
                s(&volume)
            ),
        ]
    );
    // `check-config` refuses the same file: it reads the secret files and the CA files.
    let strict = hune(&["check-config", "-c", &s(&config)]);
    assert_eq!(strict.code, 1, "{}", strict.stderr);
}

#[test]
fn k27_each_fault_is_one_line_in_the_order_of_13_19a() {
    let fx = Fx::new();
    let main = fx.volume("main");
    // The volume: a dashboard that is not valid, a folder with no `_folder.json` and one uid in two folders.
    fs::write(main.join("otel/broken.json"), "{").unwrap();
    fs::create_dir(main.join("nofolder")).unwrap();
    fs::copy(main.join("otel/minimal.json"), main.join("nofolder/other.json")).unwrap();
    fs::create_dir(main.join("team")).unwrap();
    fs::write(main.join("team/_folder.json"), "{\"format_version\": 1, \"title\": \"Team\"}\n").unwrap();
    fs::copy(main.join("otel/minimal.json"), main.join("otel/twice.json")).unwrap();
    fs::copy(main.join("otel/minimal.json"), main.join("team/twice.json")).unwrap();
    let config = fx.write("hune.hcl", &fx.local(&main));
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    let m = s(&main);
    assert_eq!(
        out.faults(),
        [
            format!(
                "storage.volume: the folder file {m}/nofolder/_folder.json is not valid:  missing_member: the folder file _folder.json is absent"
            ),
            format!(
                "storage.volume: the file {m}/nofolder/other.json is not valid:  not_permitted: the folder nofolder has no valid folder file: the folder file _folder.json is absent"
            ),
            format!(
                "storage.volume: the file {m}/otel/broken.json is not valid:  syntax: expected a member name (a string); found the end of the document (line 1, column 2)"
            ),
            format!(
                "storage.volume: the file {m}/otel/twice.json is not valid:  not_unique: the uid twice is in more than one place"
            ),
            format!(
                "storage.volume: the file {m}/team/twice.json is not valid:  not_unique: the uid twice is in more than one place"
            ),
        ]
    );
}

#[test]
fn k27_a_volume_that_does_not_exist_or_holds_nothing_is_a_fault() {
    let fx = Fx::new();
    // No root (5.21 item 2).
    let gone = fx.root.join("gone");
    let out = check_files(&fx.write("gone.hcl", &fx.local(&gone)));
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(out.faults(), [format!("storage.volume: {}: the root does not exist", s(&gone))]);
    // A read-only volume with no dashboard and no alert (5.43 item 3). A writable volume can be empty.
    let empty = fx.root.join("empty");
    fs::create_dir(&empty).unwrap();
    let out = check_files(&fx.write("empty-rw.hcl", &fx.local(&empty)));
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.faults(), Vec::<&str>::new());
    let read_only = fx
        .local(&empty)
        .replace("  read_only = false\n", "  read_only = true\n")
        .replace("  history                 = true\n", "")
        .replace("    history_keep    = 100\n", "");
    let out = check_files(&fx.write("empty-ro.hcl", &read_only));
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(out.faults(), ["storage.volume is a read-only store and has no dashboard and no alert"]);
}

#[test]
fn k27_a_configuration_error_opens_no_volume() {
    let fx = Fx::new();
    let volume = fx.volume("volume");
    let before = tree(&volume);
    // An unknown key, and a volume path that does not exist: the command stops before it opens a volume.
    let text = fx.local(&volume).replace("  listen ", "  zz_unknown              = 1\n  listen ");
    let config = fx.write("hune.hcl", &text);
    let out = check_files(&config);
    assert_eq!(out.code, 1);
    assert_eq!(out.stdout, "");
    assert_eq!(out.stderr.lines().count(), 1, "{}", out.stderr);
    assert!(out.stderr.starts_with("server.zz_unknown: unknown attribute"), "{}", out.stderr);
    assert!(!out.stderr.contains("storage.volume"), "{}", out.stderr);
    assert_eq!(tree(&volume), before);
    // A missing file is a configuration error too.
    let out = check_files(&fx.root.join("absent.hcl"));
    assert_eq!(out.code, 1);
    assert!(out.stderr.starts_with("cannot read the configuration file "), "{}", out.stderr);
}

#[test]
fn k27_a_postgres_file_with_no_seed_path_stops_the_command() {
    let fx = Fx::new();
    // The distributed file: a PostgreSQL store with no `seed_path`, and secret files and CA files that do not exist.
    let text = fs::read_to_string(repo("tests/fixtures/config/distributed.hcl")).unwrap();
    let config = fx.write("hune.hcl", &text);
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    assert_eq!(
        out.faults(),
        [
            "storage: the file has no block `storage.volume` and no key `storage.postgres.seed_path`, so check-files has no file to check"
        ]
    );
    assert!(!out.stderr.contains("cannot read the file"), "{}", out.stderr);
}

#[test]
fn k27_a_postgres_file_with_a_seed_path_checks_the_seed_directory() {
    let fx = Fx::new();
    let seed = fx.volume("seed");
    let distributed = fs::read_to_string(repo("tests/fixtures/config/distributed.hcl")).unwrap();
    let anchor = "    history_keep        = 100\n";
    assert_eq!(distributed.matches(anchor).count(), 1);
    let text = distributed.replace(anchor, &format!("{anchor}    seed_path           = \"{}\"\n", s(&seed)));
    let config = fx.write("hune.hcl", &text);
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    assert_eq!(out.faults(), Vec::<&str>::new());
    // A fault of the seed directory is named with the key `storage.postgres.seed_path`.
    fs::write(seed.join("otel/broken.json"), "{").unwrap();
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(
        out.faults(),
        [format!(
            "storage.postgres.seed_path: the file {}/otel/broken.json is not valid:  syntax: expected a member name (a string); found the end of the document (line 1, column 2)",
            s(&seed)
        )]
    );
}

#[test]
fn k27_the_command_line_needs_the_option_config() {
    for args in [&["check-files"][..], &["check-files", "--config"], &["check-files", "-c", "/a", "extra"]] {
        let out = hune(args);
        assert_eq!(out.code, 2, "{args:?}");
        assert_eq!(out.stdout, "", "{args:?}");
        assert!(out.stderr.starts_with("hune: check-files: "), "{args:?}: {}", out.stderr);
    }
}

#[test]
fn k27_the_command_runs_while_another_process_holds_the_lock_and_changes_nothing() {
    let fx = Fx::new();
    let volume = fx.volume("volume");
    let config = fx.write("hune.hcl", &fx.local(&volume));
    // A writer holds the lock of the primary volume (5.16), as a running `serve` does.
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let options = |read_only| hune_store::VolumeOptions {
        root: volume.clone(),
        read_only,
        rescan_interval: Duration::from_secs(5),
        history_keep: 100,
        alerts: true,
    };
    let holder = runtime.block_on(hune_store::VolumeStore::open(options(false))).expect("the writer opens");
    let second = runtime.block_on(hune_store::VolumeStore::open(options(false)));
    assert_eq!(second.map(|_| ()).unwrap_err().kind, hune_store::OpenErrorKind::LockHeld);
    // The age of each entry is more than the resolution of a time of change, so a write would show.
    std::thread::sleep(Duration::from_millis(20));
    let before = tree(&volume);
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(tree(&volume), before, "the names, the sizes and the times of change are the same");
    drop(holder);
    // With no writer, the read-only open makes no `.hune` and no `.history`.
    let clean = fx.volume("clean");
    let config = fx.write("clean.hcl", &fx.local(&clean));
    let before = tree(&clean);
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(tree(&clean), before);
    assert!(!clean.join(".hune").exists() && !clean.join(".history").exists());
}

// ---------------------------------------------------------------------------------------
// AL-K17: the alert files (13.19a, 22.5, 22.10, 33.30), on the read-only example of 29.11 with no secret file.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k17_a_good_alert_file_and_a_class_c_fault_pass_and_nothing_connects() {
    let fx = Fx::new();
    let volume = fx.volume("lab");
    // The fake server of the state database: a listener that never accepts. A connection would wait in its queue.
    let fake = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    fake.set_nonblocking(true).unwrap();
    let port = fake.local_addr().unwrap().port();
    let text = fx
        .read_only(&volume)
        .replace("host                = \"hune-alerting-rw\"", "host                = \"127.0.0.1\"")
        .replace("host              = \"hune-alerting-rw\"", "host              = \"127.0.0.1\"")
        .replace(
            "    tls_mode            = \"verify-full\"\n",
            "    tls_mode            = \"verify-full\"\n    server_name         = \"hune-alerting-rw\"\n",
        )
        .replace("port                = 5432", &format!("port                = {port}"))
        .replace("port              = 5432", &format!("port              = {port}"));
    assert_eq!(text.matches(&format!("= {port}\n")).count(), 2, "the two ports of the block");
    let config = fx.write("hune.hcl", &text);
    // The alert file names the sources `logs` and `metrics` and channels that the file does not have: class C faults,
    // which the start does not stop for (22.5). The command runs no class C check.
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    assert_eq!(out.faults(), Vec::<&str>::new());
    assert!(!out.stderr.contains("alerting.postgres") && !out.stderr.contains("cannot read"), "{}", out.stderr);
    // No connection to the fake server. A probe connection proves that the check sees one.
    match fake.accept() {
        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock, "{e}"),
        Ok((_, peer)) => panic!("check-files connected to the state database from {peer}"),
    }
    let _probe = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let seen = (0..100).any(|_| {
        let accepted = fake.accept().is_ok();
        if !accepted {
            std::thread::sleep(Duration::from_millis(10));
        }
        accepted
    });
    assert!(seen, "the probe connection");
}

#[test]
fn al_k17_each_class_s_error_of_an_alert_file_is_one_line() {
    let fx = Fx::new();
    let volume = fx.volume("lab");
    let alert = fs::read_to_string(volume.join("otel/api-errors.alert.json")).unwrap();
    // Two errors of 22.6 in one file.
    let bad = alert.replace("\"every\": \"1m\"", "\"every\": \"1x\"").replace("\"unit\": \"percent\"", "\"unit\": 7");
    assert_ne!(bad, alert);
    fs::write(volume.join("otel/api-errors.alert.json"), bad).unwrap();
    let config = fx.write("hune.hcl", &fx.read_only(&volume));
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    let file = format!("storage.volume: the file {}/otel/api-errors.alert.json is not valid: ", s(&volume));
    let faults = out.faults();
    assert_eq!(faults.len(), 2, "{faults:#?}");
    assert!(faults.iter().all(|l| l.starts_with(&file)), "{faults:#?}");
    assert!(faults.iter().any(|l| l.starts_with(&format!("{file}/every "))), "{faults:#?}");
    assert!(faults.iter().any(|l| l.starts_with(&format!("{file}/unit "))), "{faults:#?}");
}

#[test]
fn al_k17_the_layout_rules_of_the_alert_files() {
    let fx = Fx::new();
    let volume = fx.volume("lab");
    let v = s(&volume);
    let alert = fs::read_to_string(volume.join("otel/api-errors.alert.json")).unwrap();
    // An alert file at the root of the volume.
    fs::write(volume.join("at-root.alert.json"), alert.replace("\"uid\": \"api-errors\"", "\"uid\": \"at-root\""))
        .unwrap();
    // One uid in two folders.
    fs::create_dir(volume.join("team")).unwrap();
    fs::write(volume.join("team/_folder.json"), "{\"format_version\": 1, \"title\": \"Team\"}\n").unwrap();
    let twice = alert.replace("\"uid\": \"api-errors\"", "\"uid\": \"twice\"");
    fs::write(volume.join("otel/twice.alert.json"), &twice).unwrap();
    fs::write(volume.join("team/twice.alert.json"), &twice).unwrap();
    // A file above MAX_ALERT_BYTES (1 MiB, 22.22).
    let big = alert.replace("\"uid\": \"api-errors\"", "\"uid\": \"big\"");
    let big = format!("{}{}", big, " ".repeat(1_048_577 - big.len()));
    fs::write(volume.join("team/big.alert.json"), big).unwrap();
    let config = fx.write("hune.hcl", &fx.read_only(&volume));
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(
        out.faults(),
        [
            format!(
                "storage.volume: the file {v}/at-root.alert.json is not valid:  not_permitted: an alert needs a folder: an alert file at the root of a volume is not valid"
            ),
            format!(
                "storage.volume: the file {v}/otel/twice.alert.json is not valid:  not_unique: the uid twice is in more than one place"
            ),
            format!(
                "storage.volume: the file {v}/team/big.alert.json is not valid:  too_large: the file has more than 1048576 bytes"
            ),
            format!(
                "storage.volume: the file {v}/team/twice.alert.json is not valid:  not_unique: the uid twice is in more than one place"
            ),
        ]
    );
}

#[test]
fn al_k17_with_the_module_off_each_alert_file_is_an_ignored_entry() {
    let fx = Fx::new();
    let volume = fx.volume("lab");
    // A bad alert file and an alert file at the root: with the module off, the scan ignores them (22.10 item 3).
    fs::write(volume.join("otel/broken.alert.json"), "{").unwrap();
    fs::copy(volume.join("otel/api-errors.alert.json"), volume.join("api-errors.alert.json")).unwrap();
    let text = fx.read_only(&volume);
    let (head, rest) = text.split_once("alerting {\n").unwrap();
    let off = format!("{head}alerting {{\n  enabled = false\n}}\n");
    assert!(rest.contains("channel \"portal-oncall\""));
    let config = fx.write("hune.hcl", &off);
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.faults(), Vec::<&str>::new());
    let v = s(&volume);
    let volume_warnings: Vec<&str> =
        out.warnings().into_iter().filter(|l| l.starts_with("warning: storage.volume:")).collect();
    assert_eq!(
        volume_warnings,
        [
            format!(
                "warning: storage.volume: the entry {v}/api-errors.alert.json is ignored: file with a name that is not a folder id"
            ),
            format!(
                "warning: storage.volume: the entry {v}/otel/api-errors.alert.json is ignored: file that is not a dashboard file"
            ),
            format!(
                "warning: storage.volume: the entry {v}/otel/broken.alert.json is ignored: file that is not a dashboard file"
            ),
        ]
    );
}

// ---------------------------------------------------------------------------------------
// The save checks (7.18, 7.59, 22.5): the same verdict as the save of the page.
// ---------------------------------------------------------------------------------------

/// Writes the dashboard `queries` of the fixtures in the folder `otel`, with the source `prod` for each query. It is
/// a `clickhouse` block of the file. With `instant`, the member `instant` is `true` on the query of the panel 1.
fn queries_dashboard(volume: &Path, instant: bool) {
    let text =
        fs::read_to_string(repo("tests/fixtures/dashboards/queries.json")).unwrap().replace("\"conf\"", "\"prod\"");
    let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    if instant {
        doc["sections"][0]["panels"][0]["data"]["query"]["instant"] = serde_json::Value::Bool(true);
    }
    fs::write(volume.join("otel/queries.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
}

#[test]
fn a_dashboard_with_instant_on_a_clickhouse_query_is_a_fault_as_in_the_save() {
    let fx = Fx::new();
    let volume = fx.volume("volume");
    let config = fx.write("hune.hcl", &fx.local(&volume));
    // The dashboard passes before the change.
    queries_dashboard(&volume, false);
    let out = check_files(&config);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.faults(), Vec::<&str>::new());
    queries_dashboard(&volume, true);
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(out.stdout, "");
    // The pointer, the code and the message are those of the save (`instant_fault`).
    assert_eq!(
        out.faults(),
        [format!(
            "storage.volume: the file {}/otel/queries.json fails the save checks: /sections/0/panels/0/data/query/instant not_permitted: the member instant is valid only on a query of a prometheus source (7.51)",
            s(&volume)
        )]
    );
}

#[test]
fn a_dashboard_with_a_source_that_the_file_does_not_declare_is_a_fault_as_in_the_save() {
    let fx = Fx::new();
    let volume = fx.volume("volume");
    let config = fx.write("hune.hcl", &fx.local(&volume));
    // The fixture names the source `conf`, which `local.hcl` does not declare (item 9 of 7.18).
    fs::copy(repo("tests/fixtures/dashboards/queries.json"), volume.join("otel/queries.json")).unwrap();
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    let file = format!("storage.volume: the file {}/otel/queries.json fails the save checks: ", s(&volume));
    let faults = out.faults();
    assert_eq!(faults.len(), 3, "{faults:#?}");
    assert!(
        faults.iter().all(|l| l.starts_with(&file)
            && l.ends_with("bad_reference: source must be a source id of the configuration; value conf")),
        "{faults:#?}"
    );
}

#[test]
fn an_alert_with_instant_on_a_clickhouse_query_is_a_fault_as_in_the_save() {
    let fx = Fx::new();
    let volume = fx.volume("lab");
    let path = volume.join("otel/api-errors.alert.json");
    let alert = fs::read_to_string(&path).unwrap();
    // The query `A` of the good file is a range query on the source `logs`. Declare the source and set `instant`.
    let bad = alert.replacen("\"time_from\": \"now-10m\"", "\"instant\": true,\n      \"time_from\": \"now-10m\"", 1);
    assert_ne!(bad, alert);
    fs::write(&path, bad).unwrap();
    let text = fx.read_only(&volume).replace("clickhouse \"prod\"", "clickhouse \"logs\"");
    assert!(text.contains("clickhouse \"logs\""));
    let config = fx.write("hune.hcl", &text);
    let out = check_files(&config);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert_eq!(
        out.faults(),
        [format!(
            "storage.volume: the file {}/otel/api-errors.alert.json fails the save checks: /queries/0/instant not_permitted: the member instant is valid only on a query of a prometheus source (7.51)",
            s(&volume)
        )]
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The subcommands that work on a store: `export`, `import`, `copy-store` and `restore` (5.37 to 5.40).
//!
//! Each command reads the configuration file with the checks of section 13, opens the store
//! through `hune-store` and calls its functions. The file has one store: the volume or PostgreSQL, as
//! the block `storage` says. `copy-store` takes two files, one for each store. A command that writes refuses a file
//! with `storage.read_only = true`. The commands that write take the lock of the volume (5.16). A
//! command that only reads opens the volume read-only, so it takes no lock. A PostgreSQL store
//! gets the start checks of 5.29 and no retry: any failure stops the command with exit code 1.
//! `import` and `copy-store` (for its target) run the schema work of 5.28 one time before they open a
//! PostgreSQL store. They write its events on the standard output as JSON lines, before the report.
//! `export`, `restore` and `copy-store` (for its source) never change the schema.
//!
//! The commands carry the dashboards and the alerts with their versions, whatever the value of `alerting.enabled`,
//! and never the state of the alert module (22.20). `restore --alert` restores a deleted alert.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use hune_core::ids::Uid;
use hune_store::{
    AnyStore, DocKey, DocKind, ImportReport, Message, PgStore, Store, StoreError, Subject, TransferError, UtcMillis,
    VolumeOptions, VolumeStore, WriteMeta, copy_store, export_to_dir, import_from_dir, prepare_schema,
};

use super::{EXIT_CONFIG, EXIT_OK};
use crate::config::{self, CapturedEnvironment, LogLevel, PostgresConfig, StorageConfig, StoreConfig};
use crate::log::Logger;
use crate::server::startup::{owner_options, pg_options};

/// A parsed command of this module.
#[derive(Debug, PartialEq, Eq)]
pub enum StoreCommand {
    /// `hune export -c <file> --to <dir>` (5.38).
    Export { config: PathBuf, to: PathBuf },
    /// `hune import -c <file> --from <dir>` (5.39).
    Import { config: PathBuf, from: PathBuf },
    /// `hune copy-store --from <file> --to <file>` (5.37).
    CopyStore { from: PathBuf, to: PathBuf },
    /// `hune restore -c <file> --uid <uid> [--version <n>]` (5.40), or `--alert <uid>` for an alert (22.20 item 7).
    Restore { config: PathBuf, kind: DocKind, uid: String, version: Option<u64> },
}

/// The names of the commands of this module.
pub const NAMES: [&str; 4] = ["export", "import", "copy-store", "restore"];

/// How an option takes its value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opt {
    Value,
}

/// Reads the options of a command. `spec` lists the long names, without `--`. `--config` also
/// has the short form `-c`. A value can follow as the next argument or after `=`.
fn parse_named(
    name: &str,
    args: &[OsString],
    spec: &[(&str, Opt)],
) -> Result<BTreeMap<String, Option<String>>, String> {
    let mut out: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_str().ok_or_else(|| format!("{name}: an argument is not valid UTF-8"))?;
        let (flag, inline) = match text.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_owned())),
            _ => (text, None),
        };
        let long = if flag == "-c" { "--config" } else { flag };
        let Some((key, kind)) = spec.iter().find(|(k, _)| long.strip_prefix("--") == Some(*k)) else {
            return Err(if text.starts_with('-') {
                format!("{name}: unknown option {flag}")
            } else {
                format!("{name}: unexpected argument {text}")
            });
        };
        let value = match (kind, inline) {
            (Opt::Value, Some(v)) => Some(v),
            (Opt::Value, None) => match iter.next() {
                Some(v) => Some(
                    v.to_str().ok_or_else(|| format!("{name}: the value of --{key} is not valid UTF-8"))?.to_owned(),
                ),
                None => return Err(format!("{name}: the option --{key} needs a value")),
            },
        };
        if value.as_deref() == Some("") {
            return Err(format!("{name}: the value of --{key} is empty"));
        }
        if out.insert((*key).to_owned(), value).is_some() {
            return Err(format!("{name}: the option --{key} is given two times"));
        }
    }
    Ok(out)
}

fn need(name: &str, map: &BTreeMap<String, Option<String>>, key: &str) -> Result<String, String> {
    map.get(key).and_then(Clone::clone).ok_or_else(|| format!("{name}: the option --{key} is necessary"))
}

/// Reads the command line of one command of this module. `name` is in `NAMES`.
pub fn parse(name: &str, rest: &[OsString]) -> Result<StoreCommand, String> {
    use Opt::Value;
    Ok(match name {
        "export" => {
            let m = parse_named(name, rest, &[("config", Value), ("to", Value)])?;
            StoreCommand::Export { config: need(name, &m, "config")?.into(), to: need(name, &m, "to")?.into() }
        }
        "import" => {
            let m = parse_named(name, rest, &[("config", Value), ("from", Value)])?;
            StoreCommand::Import { config: need(name, &m, "config")?.into(), from: need(name, &m, "from")?.into() }
        }
        "copy-store" => {
            let m = parse_named(name, rest, &[("from", Value), ("to", Value)])?;
            StoreCommand::CopyStore { from: need(name, &m, "from")?.into(), to: need(name, &m, "to")?.into() }
        }
        "restore" => {
            let m =
                parse_named(name, rest, &[("config", Value), ("uid", Value), ("alert", Value), ("version", Value)])?;
            let version = match m.get("version").and_then(Clone::clone) {
                None => None,
                Some(v) => match v.parse::<u64>() {
                    Ok(n) if n >= 1 && !v.starts_with('0') && !v.starts_with('+') => Some(n),
                    _ => return Err(format!("{name}: --version must be a whole number from 1; value {v:?}")),
                },
            };
            // The command line gives exactly one of `--uid` and `--alert` (22.20 item 7).
            let (kind, uid) = match (m.contains_key("uid"), m.contains_key("alert")) {
                (true, false) => (DocKind::Dashboard, need(name, &m, "uid")?),
                (false, true) => (DocKind::Alert, need(name, &m, "alert")?),
                (true, true) => return Err(format!("{name}: give --uid or --alert, not both")),
                (false, false) => return Err(format!("{name}: the option --uid or --alert is necessary")),
            };
            StoreCommand::Restore { config: need(name, &m, "config")?.into(), kind, uid, version }
        }
        other => return Err(format!("unknown command {other:?}")),
    })
}

/// Loads a configuration file with the read mode of the store commands (13.18): it reads only
/// the `_env` and `_file` values of the block `storage`. Each error goes to the standard error.
fn load(path: &Path, env: &CapturedEnvironment, err: &mut dyn Write) -> Option<config::LoadedConfig> {
    match config::load_with(path, env, config::ReadMode::StoreCommands) {
        Ok(loaded) => Some(loaded),
        Err(errors) => {
            for e in &errors {
                let _ = writeln!(err, "{e}");
            }
            None
        }
    }
}

/// Opens the PostgreSQL store of a configuration with the start checks of 5.29. The role check
/// of step 6 is for `serve` only. The text `<file>` of an error becomes `config_path`. The
/// function does not wait: a temporary error is an error here.
pub(super) async fn open_postgres(pg: &PostgresConfig, config_path: &Path) -> Result<AnyStore, String> {
    let options = pg_options(pg, false)?;
    PgStore::open(options)
        .await
        .map(AnyStore::Postgres)
        .map_err(|e| e.with_config_file(&config_path.display().to_string()).message)
}

/// Runs the schema work of 5.28 one time for a command that writes to a PostgreSQL store: it makes the schema of an
/// empty database or upgrades an older one. The function does not wait and does not retry: a temporary error is an
/// error here. Each event of the work is written on `out` as a JSON line (14.7), also when the work fails. The error
/// is the message of the schema work: it names the key, the value and the reason.
pub(super) async fn prepare_postgres(pg: &PostgresConfig, out: &mut dyn Write) -> Result<(), String> {
    let options = pg_options(pg, false)?;
    let owner = owner_options(&pg.connection);
    let log = Logger::memory(LogLevel::Info);
    let result =
        prepare_schema(&options, &owner, &mut |event| log.store_schema_event(&event, "storage.postgres")).await;
    for line in log.memory_lines() {
        let _ = writeln!(out, "{line}");
    }
    result.map_err(|e| e.message)
}

/// The text of the error of a command that writes when the file has `storage.read_only = true` (5.42).
pub(super) const READ_ONLY_STORE: &str =
    "storage.read_only: expected false for a command that writes to the store, found true";

/// Gives the error of a command that writes when the store of the file is read-only.
pub(super) fn writable(storage: &StorageConfig) -> Result<(), String> {
    if storage.read_only { Err(READ_ONLY_STORE.to_owned()) } else { Ok(()) }
}

/// Opens the store of a configuration for a command that writes: `import` and the target of `copy-store`. A file with
/// `storage.read_only = true` gives an error. A PostgreSQL store gets the schema work first ([`prepare_postgres`]). A
/// volume opens with the lock.
async fn open_for_write(storage: &StorageConfig, config_path: &Path, out: &mut dyn Write) -> Result<AnyStore, String> {
    writable(storage)?;
    if let Some(pg) = storage.postgres() {
        prepare_postgres(pg, out).await?;
    }
    open(storage, false, config_path).await
}

/// Opens the store of a configuration: a command works on this store only (5.42). `read_only` opens a volume without
/// the lock and with no write. `config_path` is the file that gave `storage`: it names the file in the errors of
/// PostgreSQL.
async fn open(storage: &StorageConfig, read_only: bool, config_path: &Path) -> Result<AnyStore, String> {
    match &storage.store {
        StoreConfig::Volume(v) => {
            let options = VolumeOptions {
                root: v.path.clone(),
                read_only,
                rescan_interval: v.rescan_interval,
                history_keep: v.history_keep.unwrap_or(crate::server::startup::NO_HISTORY_KEEP),
                // The tools carry the alerts whatever the value of `alerting.enabled` (22.20 item 8).
                alerts: true,
            };
            VolumeStore::open(options).await.map(AnyStore::from).map_err(|e| format!("storage.volume: {e}"))
        }
        StoreConfig::Postgres(pg) => open_postgres(pg, config_path).await,
    }
}

fn now() -> UtcMillis {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    UtcMillis::from_millis(ms)
}

/// Prints the counts of 5.37 item 9 and of 22.20 item 9.
fn print_report(out: &mut dyn Write, r: &ImportReport) {
    let _ = writeln!(out, "folders: {}", r.folders);
    let _ = writeln!(out, "dashboards: {}", r.dashboards);
    let _ = writeln!(out, "versions: {}", r.versions);
    let _ = writeln!(out, "alerts: {}", r.alerts);
    let _ = writeln!(out, "alert_versions: {}", r.alert_versions);
}

fn fail(err: &mut dyn Write, message: impl std::fmt::Display) -> u8 {
    let _ = writeln!(err, "{message}");
    EXIT_CONFIG
}

fn transfer_failed(err: &mut dyn Write, e: &TransferError) -> u8 {
    fail(err, e)
}

/// Runs a command of this module and gives the exit code.
pub fn run(cmd: StoreCommand, env: &CapturedEnvironment, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => return fail(err, format!("hune: cannot build the runtime: {e}")),
    };
    runtime.block_on(run_async(cmd, env, out, err))
}

async fn run_async(cmd: StoreCommand, env: &CapturedEnvironment, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    match cmd {
        StoreCommand::Export { config, to } => {
            let Some(loaded) = load(&config, env, err) else { return EXIT_CONFIG };
            // A volume source is read without the lock (5.38, item 3).
            let store = match open(&loaded.config.storage, true, &config).await {
                Ok(s) => s,
                Err(e) => return fail(err, e),
            };
            match export_to_dir(&store, &to).await {
                Ok(report) => {
                    print_report(out, &report);
                    EXIT_OK
                }
                Err(e) => transfer_failed(err, &e),
            }
        }
        StoreCommand::Import { config, from } => {
            let Some(loaded) = load(&config, env, err) else { return EXIT_CONFIG };
            let store = match open_for_write(&loaded.config.storage, &config, out).await {
                Ok(s) => s,
                Err(e) => return fail(err, e),
            };
            match import_from_dir(&from, &store).await {
                Ok(report) => {
                    print_report(out, &report);
                    EXIT_OK
                }
                Err(e) => transfer_failed(err, &e),
            }
        }
        StoreCommand::CopyStore { from, to } => {
            let Some(source_cfg) = load(&from, env, err) else { return EXIT_CONFIG };
            let Some(target_cfg) = load(&to, env, err) else { return EXIT_CONFIG };
            let source = match open(&source_cfg.config.storage, true, &from).await {
                Ok(s) => s,
                Err(e) => return fail(err, format!("source: {e}")),
            };
            let target = match open_for_write(&target_cfg.config.storage, &to, out).await {
                Ok(s) => s,
                Err(e) => return fail(err, format!("target: {e}")),
            };
            match copy_store(&source, &target).await {
                Ok(report) => {
                    print_report(out, &report);
                    EXIT_OK
                }
                Err(e) => transfer_failed(err, &e),
            }
        }
        StoreCommand::Restore { config, kind, uid, version } => {
            let Some(loaded) = load(&config, env, err) else { return EXIT_CONFIG };
            restore(&loaded, &config, kind, &uid, version, out, err).await
        }
    }
}

/// `hune restore` (5.40) of a dashboard, or of an alert (22.20 item 7).
async fn restore(
    loaded: &config::LoadedConfig,
    config_path: &Path,
    kind: DocKind,
    uid_text: &str,
    version: Option<u64>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let uid = match Uid::parse(uid_text) {
        Ok(u) => DocKey { kind, uid: u },
        Err(e) if kind == DocKind::Alert => return fail(err, format!("--alert: {e}")),
        Err(e) => return fail(err, format!("--uid: {e}")),
    };
    if let Err(e) = writable(&loaded.config.storage) {
        return fail(err, e);
    }
    let store = match open(&loaded.config.storage, false, config_path).await {
        Ok(s) => s,
        Err(e) => return fail(err, e),
    };
    match store.get(&uid).await {
        Err(StoreError::NotFound) => {}
        Err(StoreError::Unavailable(e)) => return fail(err, format!("the store does not answer: {e}")),
        Ok(_) | Err(_) if kind == DocKind::Alert => {
            return fail(err, "the alert exists; restore a version in the page");
        }
        Ok(_) | Err(_) => return fail(err, "the dashboard exists; restore a version in the editor"),
    }
    let number = match version {
        Some(n) => n,
        None => match highest_version_with_document(&store, &uid).await {
            Ok(Some(n)) => n,
            Ok(None) => return fail(err, format!("the {kind} {} has no version with a document", uid.uid)),
            Err(e) => return fail(err, e),
        },
    };
    let message = Message::parse(&format!("restore of version {number} by hune restore")).unwrap_or_default();
    let meta = WriteMeta { saved_by: Subject::anonymous(), saved_at: now(), message, save_id: None };
    match store.restore(&uid, number, None, None, &meta).await {
        Ok(saved) => {
            let _ = writeln!(out, "version: {}", saved.version);
            let _ = writeln!(out, "etag: {}", saved.etag.map_or_else(String::new, |e| e.to_hex()));
            EXIT_OK
        }
        Err(e) => fail(err, e),
    }
}

/// Finds the highest version of the uid that has a document (5.40, item 3).
async fn highest_version_with_document(store: &AnyStore, uid: &DocKey) -> Result<Option<u64>, StoreError> {
    let mut before = None;
    loop {
        let page = store.history(uid, before, hune_store::MAX_HISTORY_PAGE).await?;
        if let Some(found) = page.iter().find(|m| m.etag.is_some() && m.size.is_some()) {
            return Ok(Some(found.version));
        }
        match page.last() {
            Some(last) if page.len() == hune_store::MAX_HISTORY_PAGE as usize => before = Some(last.version),
            _ => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::run_with;
    use std::path::Path;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures");

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn run_text(list: &[&str]) -> (u8, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with(args(list), &CapturedEnvironment::default(), &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    /// Writes a configuration file for a volume.
    /// A configuration of the volume `volume`. With `read_only`, the file has `storage.read_only = true`: no history.
    fn config_for(dir: &Path, name: &str, volume: &Path, read_only: bool) -> PathBuf {
        crate::tests::files::put(dir.join("pw"), "pw\n");
        crate::tests::files::duplicate(Path::new(FIXTURES).join("config/ca-a.pem"), dir.join("ca.pem"));
        let mut text = std::fs::read_to_string(Path::new(FIXTURES).join("config/local.hcl"))
            .unwrap()
            .replace("/run/secrets/clickhouse/password", &dir.join("pw").display().to_string())
            .replace("/run/secrets/clickhouse/ca.pem", &dir.join("ca.pem").display().to_string())
            .replace("/var/lib/hune/dashboards", &volume.display().to_string());
        if read_only {
            text = text
                .replace("  read_only = false\n", "  read_only = true\n")
                .replace("  history                 = true\n", "")
                .replace("    history_keep    = 100\n", "");
        }
        let path = dir.join(name);
        crate::tests::files::put(&path, text);
        path
    }

    fn seed(volume: &Path) {
        crate::tests::files::mkdirs(volume.join("transit"));
        crate::tests::files::put(
            volume.join("transit/_folder.json"),
            "{\n  \"format_version\": 1,\n  \"title\": \"Transit desk\"\n}\n",
        );
        crate::tests::files::put(
            volume.join("transit/nodes.json"),
            std::fs::read_to_string(Path::new(FIXTURES).join("dashboards/nodes.json")).unwrap(),
        );
    }

    fn volume(dir: &Path, name: &str) -> PathBuf {
        let v = dir.join(name);
        crate::tests::files::mkdirs(&v);
        std::fs::canonicalize(v).unwrap()
    }

    #[test]
    fn parses_the_commands() {
        let p = |name: &str, list: &[&str]| parse(name, &args(list));
        assert_eq!(
            p("export", &["-c", "/a", "--to", "/d"]),
            Ok(StoreCommand::Export { config: "/a".into(), to: "/d".into() })
        );
        assert_eq!(
            p("import", &["--config=/a", "--from", "/d"]),
            Ok(StoreCommand::Import { config: "/a".into(), from: "/d".into() })
        );
        assert_eq!(
            p("copy-store", &["--from", "/a", "--to=/b"]),
            Ok(StoreCommand::CopyStore { from: "/a".into(), to: "/b".into() })
        );
        assert_eq!(
            p("restore", &["-c", "/a", "--uid", "x", "--version", "7"]),
            Ok(StoreCommand::Restore {
                config: "/a".into(),
                kind: DocKind::Dashboard,
                uid: "x".into(),
                version: Some(7)
            })
        );
        assert_eq!(
            p("restore", &["-c", "/a", "--uid", "x"]),
            Ok(StoreCommand::Restore { config: "/a".into(), kind: DocKind::Dashboard, uid: "x".into(), version: None })
        );
        assert_eq!(
            p("restore", &["-c", "/a", "--alert", "x", "--version", "2"]),
            Ok(StoreCommand::Restore { config: "/a".into(), kind: DocKind::Alert, uid: "x".into(), version: Some(2) })
        );
    }

    #[test]
    fn refuses_a_bad_command_line() {
        let cases: &[(&str, &[&str])] = &[
            ("export", &[]),
            ("export", &["-c", "/a"]),
            ("export", &["--to", "/d"]),
            ("export", &["-c", "/a", "--to", "/d", "extra"]),
            ("export", &["-c", "/a", "--to", "/d", "--to", "/e"]),
            ("export", &["-c", "/a", "--to"]),
            ("export", &["-c", "/a", "--to", ""]),
            ("export", &["-c", "/a", "--from", "/d"]),
            ("import", &["-c", "/a"]),
            ("copy-store", &["--from", "/a"]),
            ("copy-store", &["-c", "/a", "--from", "/a", "--to", "/b"]),
            ("restore", &["-c", "/a"]),
            ("restore", &["-c", "/a", "--uid", "x", "--version", "0"]),
            ("restore", &["-c", "/a", "--uid", "x", "--version", "x"]),
            ("restore", &["-c", "/a", "--uid", "x", "--version", "01"]),
            // Exactly one of --uid and --alert (22.20 item 7).
            ("restore", &["-c", "/a", "--uid", "x", "--alert", "x"]),
            ("restore", &["-c", "/a", "--version", "2"]),
            ("restore", &["-c", "/a", "--alert", ""]),
        ];
        for (name, list) in cases {
            assert!(parse(name, &args(list)).is_err(), "{name} {list:?}");
        }
        for case in [&["export"][..], &["copy-store", "--to", "/b"][..]] {
            let (code, out, err) = run_text(case);
            assert_eq!((code, out.as_str()), (2, ""), "{case:?}");
            assert!(err.starts_with("hune: ") && err.contains("usage: hune"), "{err}");
        }
    }

    #[test]
    fn export_import_and_copy_store_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        let cfg_a = config_for(&d, "a.hcl", &a, false);
        let export_dir = d.join("exported");
        let (code, out, err) =
            run_text(&["export", "-c", cfg_a.to_str().unwrap(), "--to", export_dir.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.contains("folders: 1") && out.contains("dashboards: 1"), "{out}");
        assert_eq!(
            std::fs::read(export_dir.join("transit/nodes.json")).unwrap(),
            std::fs::read(a.join("transit/nodes.json")).unwrap()
        );
        assert!(export_dir.join("transit/_folder.json").exists());
        // The export of a directory that is not empty stops with 1.
        let (code, _, err) = run_text(&["export", "-c", cfg_a.to_str().unwrap(), "--to", export_dir.to_str().unwrap()]);
        assert_eq!(code, 1, "{err}");
        // Import into an empty volume, then a copy into another one.
        let b = volume(&d, "b");
        let cfg_b = config_for(&d, "b.hcl", &b, false);
        let (code, out, err) =
            run_text(&["import", "-c", cfg_b.to_str().unwrap(), "--from", export_dir.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.contains("dashboards: 1"), "{out}");
        assert_eq!(
            std::fs::read(b.join("transit/nodes.json")).unwrap(),
            std::fs::read(a.join("transit/nodes.json")).unwrap()
        );
        // The target is not empty now: import and copy stop with 1.
        let (code, _, _) = run_text(&["import", "-c", cfg_b.to_str().unwrap(), "--from", export_dir.to_str().unwrap()]);
        assert_eq!(code, 1);
        let c = volume(&d, "c");
        let cfg_c = config_for(&d, "c.hcl", &c, false);
        let (code, out, err) =
            run_text(&["copy-store", "--from", cfg_a.to_str().unwrap(), "--to", cfg_c.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.contains("folders: 1"), "{out}");
        assert_eq!(
            std::fs::read(c.join("transit/nodes.json")).unwrap(),
            std::fs::read(a.join("transit/nodes.json")).unwrap()
        );
        let (code, _, _) =
            run_text(&["copy-store", "--from", cfg_a.to_str().unwrap(), "--to", cfg_c.to_str().unwrap()]);
        assert_eq!(code, 1, "the target is not empty");
    }

    /// Writes the alert of the fixture of 22.23 with the uid `uid` into the folder `transit` of a volume, with one
    /// version of the kind `create` in `.history-alert`, as `hune export` writes them (22.20).
    fn seed_alert(volume: &Path, uid: &str) -> Vec<u8> {
        let text = std::fs::read_to_string(Path::new(FIXTURES).join("alerts/api-errors.alert.json")).unwrap().replacen(
            "  \"uid\": \"api-errors\",",
            &format!("  \"uid\": \"{uid}\","),
            1,
        );
        let bytes = text.into_bytes();
        let etag = hune_store::Etag::of(&bytes).to_hex();
        crate::tests::files::put(volume.join(format!("transit/{uid}.alert.json")), &bytes);
        let history = volume.join(format!(".history-alert/{uid}"));
        crate::tests::files::mkdirs(&history);
        crate::tests::files::put(history.join("1.alert.json"), &bytes);
        let meta = format!(
            "{{\n  \"format_version\": 1,\n  \"uid\": \"{uid}\",\n  \"version\": 1,\n  \"kind\": \"create\",\n  \
             \"folder\": \"transit\",\n  \"etag\": \"{etag}\",\n  \"saved_at\": \"2026-11-01T10:00:00.000Z\",\n  \
             \"saved_by\": \"alice\",\n  \"message\": \"\",\n  \"save_id\": null\n}}\n"
        );
        crate::tests::files::put(history.join("1.meta.json"), meta);
        bytes
    }

    /// 22.20: export, import and copy-store carry the alerts and their versions, whatever the value of
    /// `alerting.enabled`, and print their counts (item 9). `restore --alert` on a volume gives `ReadOnly` (item 7).
    #[test]
    fn the_tools_carry_the_alerts() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        let bytes = seed_alert(&a, "al-one");
        let cfg_a = config_for(&d, "a.hcl", &a, false);
        let export_dir = d.join("exported");
        let (code, out, err) =
            run_text(&["export", "-c", cfg_a.to_str().unwrap(), "--to", export_dir.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert_eq!(out, "folders: 1\ndashboards: 1\nversions: 0\nalerts: 1\nalert_versions: 1\n");
        assert_eq!(std::fs::read(export_dir.join("transit/al-one.alert.json")).unwrap(), bytes);
        for name in ["1.alert.json", "1.meta.json"] {
            let rel = format!(".history-alert/al-one/{name}");
            assert_eq!(std::fs::read(export_dir.join(&rel)).unwrap(), std::fs::read(a.join(&rel)).unwrap(), "{rel}");
        }
        let b = volume(&d, "b");
        let cfg_b = config_for(&d, "b.hcl", &b, false);
        let (code, out, err) =
            run_text(&["import", "-c", cfg_b.to_str().unwrap(), "--from", export_dir.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.ends_with("alerts: 1\nalert_versions: 1\n"), "{out}");
        assert_eq!(std::fs::read(b.join("transit/al-one.alert.json")).unwrap(), bytes);
        let c = volume(&d, "c");
        let cfg_c = config_for(&d, "c.hcl", &c, false);
        let (code, out, err) =
            run_text(&["copy-store", "--from", cfg_a.to_str().unwrap(), "--to", cfg_c.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.ends_with("alerts: 1\nalert_versions: 1\n"), "{out}");
        assert!(c.join(".history-alert/al-one/1.meta.json").exists());
        // A volume writes alerts as it writes dashboards: `restore --alert` of an alert that exists stops with 1.
        let (code, out, err) = run_text(&["restore", "-c", cfg_a.to_str().unwrap(), "--alert", "al-one"]);
        assert_eq!((code, out.as_str()), (1, ""), "{err}");
        assert!(err.contains("the alert exists; restore a version in the page"), "{err}");
        let (code, _, err) = run_text(&["restore", "-c", cfg_a.to_str().unwrap(), "--alert", "Not-A-Uid"]);
        assert_eq!(code, 1);
        assert!(err.starts_with("--alert: "), "{err}");
    }

    #[test]
    fn an_invalid_source_stops_before_any_write() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        crate::tests::files::put(a.join("transit/broken.json"), b"{ not json");
        let cfg_a = config_for(&d, "a.hcl", &a, false);
        let export_dir = d.join("exported");
        let (code, _, err) = run_text(&["export", "-c", cfg_a.to_str().unwrap(), "--to", export_dir.to_str().unwrap()]);
        assert_eq!(code, 1);
        assert!(err.contains("broken"), "{err}");
        assert!(!export_dir.join("transit").exists(), "nothing is written");
    }

    #[test]
    fn restore_brings_a_deleted_dashboard_back() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        let cfg = config_for(&d, "a.hcl", &a, false);
        let cfg = cfg.to_str().unwrap();
        // The dashboard exists: stop with 1.
        let (code, _, err) = run_text(&["restore", "-c", cfg, "--uid", "nodes"]);
        assert_eq!(code, 1);
        assert!(err.contains("the dashboard exists; restore a version in the editor"), "{err}");
        // Delete it through the store, then restore the highest version with a document.
        let deleted = delete_through_the_store(&a);
        assert!(deleted);
        let (code, out, err) = run_text(&["restore", "-c", cfg, "--uid", "nodes"]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.starts_with("version: 3\netag: "), "{out}");
        assert_eq!(
            std::fs::read(a.join("transit/nodes.json")).unwrap(),
            std::fs::read(Path::new(FIXTURES).join("dashboards/nodes.json")).unwrap()
        );
        // A uid that never existed, and a bad uid.
        let (code, _, _) = run_text(&["restore", "-c", cfg, "--uid", "never-seen"]);
        assert_eq!(code, 1);
        let (code, _, err) = run_text(&["restore", "-c", cfg, "--uid", "Bad_Uid"]);
        assert_eq!(code, 1);
        assert!(err.starts_with("--uid:"), "{err}");
        // A version that does not exist.
        delete_through_the_store(&a);
        let (code, _, _) = run_text(&["restore", "-c", cfg, "--uid", "nodes", "--version", "99"]);
        assert_eq!(code, 1);
        let (code, out, _) = run_text(&["restore", "-c", cfg, "--uid", "nodes", "--version", "1"]);
        assert_eq!(code, 0, "{out}");
    }

    fn delete_through_the_store(root: &Path) -> bool {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let store: AnyStore = VolumeStore::open(VolumeOptions {
                root: root.to_owned(),
                read_only: false,
                rescan_interval: std::time::Duration::from_secs(5),
                history_keep: 100,
                alerts: true,
            })
            .await
            .unwrap()
            .into();
            let uid = Uid::parse("nodes").unwrap();
            let current = store.get(&uid).await.unwrap();
            let meta = WriteMeta {
                saved_by: Subject::anonymous(),
                saved_at: now(),
                message: Message::default(),
                save_id: None,
            };
            store.delete(&uid, &current.etag, &current.folder, &meta).await.is_ok()
        })
    }

    #[test]
    fn restore_stops_when_serve_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        let cfg = config_for(&d, "a.hcl", &a, false);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let holder = rt.block_on(VolumeStore::open(VolumeOptions {
            root: a.clone(),
            read_only: false,
            rescan_interval: std::time::Duration::from_secs(5),
            history_keep: 100,
            alerts: true,
        }));
        assert!(holder.is_ok());
        let (code, _, err) = run_text(&["restore", "-c", cfg.to_str().unwrap(), "--uid", "nodes"]);
        assert_eq!(code, 1);
        assert!(err.contains("lock"), "{err}");
        // A read-only command takes no lock: the export works while the lock is held.
        let (code, _, err) = run_text(&["export", "-c", cfg.to_str().unwrap(), "--to", d.join("e").to_str().unwrap()]);
        assert_eq!(code, 0, "{err}");
        drop(holder);
    }

    fn format1_text(uid: &str) -> String {
        std::fs::read_to_string(Path::new(FIXTURES).join("dashboards/format1/nodes.json"))
            .unwrap()
            .replace("\"uid\": \"nodes\"", &format!("\"uid\": \"{uid}\""))
    }

    fn format2_text(uid: &str) -> String {
        std::fs::read_to_string(Path::new(FIXTURES).join("dashboards/format2/nodes.json"))
            .unwrap()
            .replace("\"uid\": \"nodes\"", &format!("\"uid\": \"{uid}\""))
    }

    /// Puts a document of format 1 in `transit` with one history version that holds the same bytes.
    fn seed_format1(volume: &Path, uid: &str) -> String {
        seed_text(volume, uid, format1_text(uid))
    }

    /// Puts a document of format 2 in `transit` with one history version that holds the same bytes.
    fn seed_format2(volume: &Path, uid: &str) -> String {
        seed_text(volume, uid, format2_text(uid))
    }

    fn seed_text(volume: &Path, uid: &str, text: String) -> String {
        crate::tests::files::put(volume.join(format!("transit/{uid}.json")), &text);
        let hist = volume.join(format!(".history/{uid}"));
        crate::tests::files::mkdirs(&hist);
        crate::tests::files::put(hist.join("1.json"), &text);
        let etag = hune_store::Etag::of(text.as_bytes()).to_hex();
        crate::tests::files::put(
            hist.join("1.meta.json"),
            format!(
                "{{\n  \"format_version\": 1,\n  \"uid\": \"{uid}\",\n  \"version\": 1,\n  \"kind\": \"save\",\n  \"folder\": \"transit\",\n  \"etag\": \"{etag}\",\n  \"saved_at\": \"2026-11-02T09:00:00.000Z\",\n  \"saved_by\": \"user:bob\",\n  \"message\": \"old\",\n  \"save_id\": null\n}}\n"
            ),
        );
        text
    }

    fn open_volume(root: &Path) -> AnyStore {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(VolumeStore::open(VolumeOptions {
            root: root.to_owned(),
            read_only: true,
            rescan_interval: std::time::Duration::from_secs(5),
            history_keep: 100,
            alerts: true,
        }))
        .unwrap()
        .into()
    }

    /// Waits until nobody holds the lock of the volume at `root`, for 5 s at most. A task of a store that blocks a thread can keep the
    /// volume for a short time after the store is dropped, so a command that runs at once after the drop could find the lock still taken.
    fn wait_until_unlocked(root: &Path) {
        // The file is open for reading only: a lock of flock needs no write right.
        let file = std::fs::File::open(root.join(".hune/lock")).unwrap();
        for _ in 0..100 {
            if file.try_lock().is_ok() {
                file.unlock().unwrap();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the volume stays locked for 5 s after the store was dropped");
    }

    fn history_of(root: &Path, uid: &str) -> Vec<hune_store::VersionMeta> {
        let store = open_volume(root);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(store.history(&Uid::parse(uid).unwrap(), None, 100)).unwrap()
    }

    /// The golden file of format 3 with another uid.
    fn current_text(uid: &str) -> String {
        std::fs::read_to_string(Path::new(FIXTURES).join("dashboards/nodes.json"))
            .unwrap()
            .replace("\"uid\": \"nodes\"", &format!("\"uid\": \"{uid}\""))
    }

    #[test]
    fn export_writes_the_documents_of_the_current_format_and_leaves_the_volume() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        let old = seed_format1(&a, "old");
        let mid = seed_format2(&a, "mid");
        let cfg = config_for(&d, "a.hcl", &a, false);
        let export_dir = d.join("exported");
        let (code, out, err) = run_text(&["export", "-c", cfg.to_str().unwrap(), "--to", export_dir.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.contains("dashboards: 3"), "{out}");
        for uid in ["old", "mid"] {
            // The export shows the upgraded form, and each history version agrees with its etag.
            let expected = current_text(uid);
            assert_eq!(std::fs::read_to_string(export_dir.join(format!("transit/{uid}.json"))).unwrap(), expected);
            let version = std::fs::read_to_string(export_dir.join(format!(".history/{uid}/1.json"))).unwrap();
            assert_eq!(version, expected, "{uid}");
            let meta = std::fs::read_to_string(export_dir.join(format!(".history/{uid}/1.meta.json"))).unwrap();
            assert!(meta.contains(&hune_store::Etag::of(expected.as_bytes()).to_hex()), "{meta}");
        }
        // The volume keeps the stored bytes, the stored history and its etags.
        assert_eq!(std::fs::read_to_string(a.join("transit/old.json")).unwrap(), old);
        assert_eq!(std::fs::read_to_string(a.join("transit/mid.json")).unwrap(), mid);
        assert_eq!(std::fs::read_to_string(a.join(".history/old/1.json")).unwrap(), old);
        let h = history_of(&a, "old");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].etag.unwrap(), hune_store::Etag::of(old.as_bytes()));
    }

    #[test]
    fn import_of_an_export_of_an_older_format_gives_the_current_format() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        // The directory is an export that a release of the older format wrote: the layout of 5.9 to 5.11.
        let a = volume(&d, "a");
        seed(&a);
        seed_format1(&a, "old");
        seed_format2(&a, "mid");
        let b = volume(&d, "b");
        let cfg_b = config_for(&d, "b.hcl", &b, false);
        let (code, out, err) = run_text(&["import", "-c", cfg_b.to_str().unwrap(), "--from", a.to_str().unwrap()]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.contains("dashboards: 3"), "{out}");
        for uid in ["old", "mid"] {
            let expected = current_text(uid);
            assert_eq!(std::fs::read_to_string(b.join(format!("transit/{uid}.json"))).unwrap(), expected);
            let h = history_of(&b, uid);
            assert_eq!(h.len(), 1, "{h:?}");
            assert_eq!(h[0].etag.unwrap(), hune_store::Etag::of(expected.as_bytes()));
        }
    }

    #[test]
    fn restore_writes_the_current_format_for_a_version_of_format_2() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        seed_format2(&a, "mid");
        let cfg = config_for(&d, "a.hcl", &a, false);
        let cfg = cfg.to_str().unwrap();
        // Remove the dashboard through the store: the history keeps the version of format 2.
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let store: AnyStore = VolumeStore::open(VolumeOptions {
                root: a.clone(),
                read_only: false,
                rescan_interval: std::time::Duration::from_secs(5),
                history_keep: 100,
                alerts: true,
            })
            .await
            .unwrap()
            .into();
            let uid = Uid::parse("mid").unwrap();
            let current = store.get(&uid).await.unwrap();
            let meta = WriteMeta {
                saved_by: Subject::anonymous(),
                saved_at: now(),
                message: Message::default(),
                save_id: None,
            };
            store.delete(&uid, &current.etag, &current.folder, &meta).await.unwrap();
        });
        wait_until_unlocked(&a);
        let (code, out, err) = run_text(&["restore", "-c", cfg, "--uid", "mid", "--version", "1"]);
        assert_eq!((code, err.as_str()), (0, ""), "{err}");
        assert!(out.starts_with("version: 3\netag: "), "{out}");
        let expected = current_text("mid");
        assert_eq!(std::fs::read_to_string(a.join("transit/mid.json")).unwrap(), expected);
        assert!(out.contains(&hune_store::Etag::of(expected.as_bytes()).to_hex()), "{out}");
        // The version of format 2 keeps its bytes.
        assert_eq!(std::fs::read_to_string(a.join(".history/mid/1.json")).unwrap(), format2_text("mid"));
    }

    #[test]
    fn a_command_that_writes_refuses_a_file_with_storage_read_only_true() {
        let dir = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(dir.path()).unwrap();
        let a = volume(&d, "a");
        seed(&a);
        let old = seed_format1(&a, "old");
        let cfg = config_for(&d, "a.hcl", &a, true);
        let cfg = cfg.to_str().unwrap();
        let (code, _, err) = run_text(&["restore", "-c", cfg, "--uid", "old"]);
        assert_eq!(code, 1);
        assert!(err.contains(READ_ONLY_STORE), "{err}");
        let (code, _, err) = run_text(&["import", "-c", cfg, "--from", d.join("none").to_str().unwrap()]);
        assert_eq!(code, 1);
        assert!(err.contains(READ_ONLY_STORE), "{err}");
        assert_eq!(std::fs::read_to_string(a.join("transit/old.json")).unwrap(), old);
    }
}

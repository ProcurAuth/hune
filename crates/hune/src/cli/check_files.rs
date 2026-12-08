// SPDX-License-Identifier: MIT OR Apache-2.0
//! `hune check-files --config <path>` (13.19a): the checks of the start on the files of the store, before a deploy.
//!
//! The command reads the configuration with the read mode of `check-files` (13.18): no `_env` value, no `_file` value
//! and no CA file. The files are those of the block `storage.volume`, or those of the directory
//! `storage.postgres.seed_path` of a PostgreSQL store. The command opens the directory read-only (5.19): no lock, no
//! directory, no write and no removal. It reads the directory with the scan of `serve` and lists each fault of 5.21
//! items 1 to 4 and of 5.43 items 2 to 6, where the start stops at the first one. It also runs the checks of the save
//! that read the configuration (13.19a item 5): for a dashboard, the checks of 7.18 with the sources of the file, and
//! for an alert, K3 of 22.5. It opens no connection to PostgreSQL, to a source, to a channel or to the PDP, and it
//! binds no port.
//!
//! The standard output stays empty. Each warning and each fault is one line on the standard error. The exit code is 0
//! when the configuration and each file pass, and 1 otherwise.

use std::io::Write;
use std::path::PathBuf;

use hune_core::alert::AlertConfig;
use hune_core::error::ValidationError;
use hune_store::{
    AnyStore, CanonicalAlert, CanonicalDocument, OpenStore, SaveChecks, StoreEvent, VolumeOptions, VolumeStore,
};

use super::{EXIT_CONFIG, EXIT_OK};
use crate::alerting::ConfigChecks;
use crate::config::{self, AlertingConfig, CapturedEnvironment, Config, StoreConfig};

/// The error of a file with no files to check (13.19a item 2): a PostgreSQL store with no `seed_path`.
const NO_FILES: &str = "storage: the file has no block `storage.volume` and no key `storage.postgres.seed_path`, so check-files has no file to check";

/// The lines of the directory, in the order of 13.19a.
#[derive(Default)]
struct Lines {
    /// The warnings of the entries that the scan ignored (13.19a item 8), in the byte order of their paths.
    ignored: Vec<String>,
    /// The faults: 5.21, or the files and item 3 of 5.43.
    faults: Vec<String>,
}

/// The directory to check: its path, the name of the key in the lines, and the options of the volume.
struct Target {
    /// The name that the lines show: `storage.volume`, or `storage.postgres.seed_path` for the seed.
    shown: &'static str,
    options: VolumeOptions,
    /// True for a read-only store and for a seed: a directory with no dashboard and no alert is a fault (5.43 item 3).
    needs_files: bool,
}

/// Runs the command. Each line goes to `err`: the command writes nothing on the standard output.
pub(super) fn run(path: &std::path::Path, env: &CapturedEnvironment, err: &mut dyn Write) -> u8 {
    let loaded = match config::load_with(path, env, config::ReadMode::Files) {
        Ok(loaded) => loaded,
        Err(errors) => {
            for error in &errors {
                let _ = writeln!(err, "{error}");
            }
            return EXIT_CONFIG;
        }
    };
    for warning in &loaded.warnings {
        let _ = writeln!(err, "warning: {}: {}", warning.key, warning.message);
    }
    // The scan reads the alert files only with the module on, as `serve` does (22.10 item 3).
    let alerts = matches!(loaded.config.alerting, AlertingConfig::Enabled(_));
    let history_keep = crate::server::startup::NO_HISTORY_KEEP;
    // 5.19: `check-files` opens the directory read-only, a writable volume too.
    let target = match &loaded.config.storage.store {
        StoreConfig::Volume(v) => Target {
            needs_files: loaded.config.storage.read_only,
            shown: "storage.volume",
            options: VolumeOptions {
                root: v.path.clone(),
                read_only: true,
                rescan_interval: v.rescan_interval,
                history_keep: v.history_keep.unwrap_or(history_keep),
                alerts,
            },
        },
        StoreConfig::Postgres(pg) => match &pg.seed_path {
            Some(seed) => Target {
                needs_files: true,
                shown: "storage.postgres.seed_path",
                options: VolumeOptions {
                    root: seed.clone(),
                    read_only: true,
                    rescan_interval: pg.poll_interval,
                    history_keep,
                    alerts,
                },
            },
            None => {
                let _ = writeln!(err, "{NO_FILES}");
                return EXIT_CONFIG;
            }
        },
    };
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(err, "hune: cannot build the runtime: {e}");
            return EXIT_CONFIG;
        }
    };
    let lines = runtime.block_on(check(target, &loaded.config));
    for line in &lines.ignored {
        let _ = writeln!(err, "{line}");
    }
    for line in &lines.faults {
        let _ = writeln!(err, "{line}");
    }
    if lines.faults.is_empty() { EXIT_OK } else { EXIT_CONFIG }
}

/// The checks of the save with the configuration of the file (13.19a item 5). A dashboard gets the function that the
/// save of the server and `import-grafana` call. An alert gets K3 of 22.5 from the function that the save calls.
struct ConfigSaveChecks<'a> {
    config: &'a Config,
    /// The view of the configuration for the alert checks. `None` with the module off: the scan reads no alert then.
    alerts: Option<ConfigChecks<'a>>,
}

impl SaveChecks for ConfigSaveChecks<'_> {
    fn dashboard(&self, doc: &CanonicalDocument) -> Vec<ValidationError> {
        crate::server::save_check_errors(doc.document(), self.config)
    }

    fn alert(&self, alert: &CanonicalAlert) -> Vec<ValidationError> {
        match &self.alerts {
            Some(checks) => hune_core::alert::instant_faults(alert.alert(), checks as &dyn AlertConfig),
            None => Vec::new(),
        }
    }
}

/// Opens the directory read-only and checks it.
async fn check(target: Target, config: &Config) -> Lines {
    let Target { shown, options, needs_files } = target;
    let root: PathBuf = options.root.clone();
    let interval = options.rescan_interval;
    let volume = match VolumeStore::open(options).await {
        Ok(volume) => volume,
        // 5.21 items 1 to 4, in the form of the start.
        Err(e) => return Lines { faults: vec![format!("{shown}: {e}")], ..Default::default() },
    };
    let store = OpenStore::new(AnyStore::Volume(volume.clone()), Some(root.clone()), interval, needs_files);
    // The texts of the store name the block `storage.volume`: the seed directory shows its own key.
    let name = |text: String| match text.strip_prefix("storage.volume") {
        Some(rest) if shown != "storage.volume" => format!("{shown}{rest}"),
        _ => text,
    };
    let alerts = match &config.alerting {
        AlertingConfig::Enabled(keys) => Some(ConfigChecks::new(config, keys)),
        AlertingConfig::Disabled => None,
    };
    let save = ConfigSaveChecks { config, alerts };
    let faults: Vec<String> = store.check_files_with(Some(&save)).await.into_iter().map(|f| name(f.0)).collect();
    let root = root.display().to_string();
    let mut ignored: Vec<(String, String)> = volume
        .drain_events()
        .into_iter()
        .filter_map(|event| match event {
            StoreEvent::EntryIgnored { path, reason } => Some((path, reason)),
            _ => None,
        })
        .collect();
    ignored.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let ignored = ignored
        .into_iter()
        .map(|(path, reason)| format!("warning: {shown}: the entry {root}/{path} is ignored: {reason}"))
        .collect();
    Lines { ignored, faults }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! `hune check-files --config <path>` (13.19a): the checks of the start on the files of each volume, before a deploy.
//!
//! The command reads the configuration with the read mode of `check-files` (13.18): no `_env` value, no `_file` value
//! and no CA file. It opens each `storage.volume` block read-only, the primary volume too (5.19): no lock, no
//! directory, no write and no removal. It reads each volume with the scan of `serve` and lists each fault of 5.21
//! items 1 to 4 and of 5.43 items 2 to 6, where the start stops at the first one. It opens no connection to
//! PostgreSQL, to a source, to a channel or to the PDP, and it binds no port.
//!
//! The standard output stays empty. Each warning and each fault is one line on the standard error. The exit code is 0
//! when the configuration, each volume and each file pass, and 1 otherwise.

use std::io::Write;
use std::path::Path;

use hune_store::{AnyStore, StoreEvent, StoreInfo, StoreKind, StoreSpec, Stores, VolumeOptions, VolumeStore};

use super::{EXIT_CONFIG, EXIT_OK};
use crate::config::{self, AlertingConfig, CapturedEnvironment, StorageConfig};

/// The error of a file with no block `storage.volume` (13.19a item 2).
const NO_VOLUME: &str = "storage: the file has no block `storage.volume`, so check-files has no file to check";

/// The lines of one volume, in the order of 13.19a.
#[derive(Default)]
struct VolumeLines {
    /// The warnings of the entries that the scan ignored (13.19a item 8), in the byte order of their paths.
    ignored: Vec<String>,
    /// The faults: 5.21, or the files and item 3 of 5.43.
    faults: Vec<String>,
}

/// Runs the command. Each line goes to `err`: the command writes nothing on the standard output.
pub(super) fn run(path: &Path, env: &CapturedEnvironment, err: &mut dyn Write) -> u8 {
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
    let storage = &loaded.config.storage;
    if storage.volumes.is_empty() {
        let _ = writeln!(err, "{NO_VOLUME}");
        return EXIT_CONFIG;
    }
    let alerts = matches!(loaded.config.alerting, AlertingConfig::Enabled(_));
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(err, "hune: cannot build the runtime: {e}");
            return EXIT_CONFIG;
        }
    };
    let (volumes, across) = runtime.block_on(check(storage, alerts));
    let mut faults = 0usize;
    for lines in &volumes {
        for line in &lines.ignored {
            let _ = writeln!(err, "{line}");
        }
        for line in &lines.faults {
            let _ = writeln!(err, "{line}");
        }
        faults += lines.faults.len();
    }
    for line in &across {
        let _ = writeln!(err, "{line}");
    }
    faults += across.len();
    if faults == 0 { EXIT_OK } else { EXIT_CONFIG }
}

/// Opens each volume read-only and checks it. The result has the lines of each volume in the order of the file, and
/// the faults across the volumes (5.43 items 4 to 6).
async fn check(storage: &StorageConfig, alerts: bool) -> (Vec<VolumeLines>, Vec<String>) {
    let mut lines: Vec<VolumeLines> = Vec::with_capacity(storage.volumes.len());
    // The volumes that opened: the index of their lines, the store for the events, and the spec of the checks.
    let mut opened: Vec<(usize, VolumeStore)> = Vec::new();
    let mut specs: Vec<StoreSpec> = Vec::new();
    for v in &storage.volumes {
        let options = VolumeOptions {
            root: v.path.clone(),
            // 5.19: `check-files` opens each volume read-only, the primary volume too.
            read_only: true,
            rescan_interval: v.rescan_interval,
            history_keep: v.history_keep.unwrap_or(crate::server::startup::NO_HISTORY_KEEP),
            // The scan reads the alert files only with the module on, as `serve` does (22.10 item 3).
            alerts,
        };
        match VolumeStore::open(options).await {
            Ok(volume) => {
                opened.push((lines.len(), volume.clone()));
                specs.push(StoreSpec {
                    info: StoreInfo {
                        id: v.id.clone(),
                        kind: StoreKind::Volume,
                        title: v.title.clone(),
                        primary: v.primary,
                    },
                    path: Some(v.path.clone()),
                    interval: v.rescan_interval,
                    store: AnyStore::Volume(volume),
                });
                lines.push(VolumeLines::default());
            }
            // 5.21 items 1 to 4, in the form of the start.
            Err(e) => lines
                .push(VolumeLines { faults: vec![format!("storage.volume \"{}\": {e}", v.id)], ..Default::default() }),
        }
    }
    if specs.is_empty() {
        return (lines, Vec::new());
    }
    let report = Stores::new(specs).check_files().await;
    for ((at, volume), faults) in opened.iter().zip(report.stores) {
        let id = &storage.volumes[*at].id;
        let root = volume.root().display().to_string();
        let mut ignored: Vec<(String, String)> = volume
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                StoreEvent::EntryIgnored { path, reason } => Some((path, reason)),
                _ => None,
            })
            .collect();
        ignored.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        lines[*at].ignored = ignored
            .into_iter()
            .map(|(path, reason)| {
                format!("warning: storage.volume \"{id}\": the entry {root}/{path} is ignored: {reason}")
            })
            .collect();
        lines[*at].faults = faults.into_iter().map(|f| f.0).collect();
    }
    (lines, report.across.into_iter().map(|f| f.0).collect())
}

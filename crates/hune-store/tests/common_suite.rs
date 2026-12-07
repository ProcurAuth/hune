// SPDX-License-Identifier: MIT OR Apache-2.0
//! The common tests of 5.34 on the volume backend (5.33, item 4). SC-44 and SC-47 need
//! PostgreSQL. The tests `transfer_*` in `transfer.rs` run the same round trips on volumes.
#![cfg(feature = "conformance")]

use std::sync::Mutex;

use hune_store::conformance::{Backend, Fixture, Hooks, alerts, common, formats};
use hune_store::volume::testing::VolumeHooks;
use hune_store::volume::{Faults, VolumeOptions, VolumeStore};
use hune_store::{AnyStore, Store};

struct VolumeBackend {
    dirs: Mutex<Vec<tempfile::TempDir>>,
}

impl VolumeBackend {
    fn new() -> Self {
        VolumeBackend { dirs: Mutex::new(Vec::new()) }
    }
}

impl Backend for VolumeBackend {
    async fn new_store(&self, history_keep: u32) -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical root");
        self.dirs.lock().unwrap().push(dir);
        let faults = Faults::new();
        let opts = VolumeOptions {
            root: root.clone(),
            read_only: false,
            rescan_interval: std::time::Duration::from_secs(1),
            history_keep,
            alerts: true,
        };
        let store = VolumeStore::open_with_faults(opts, faults.clone()).await.expect("open");
        Fixture { store: AnyStore::Volume(store), hooks: Hooks::Volume(VolumeHooks::new(&root, faults)) }
    }
}

macro_rules! sc_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            async fn $name() {
                common::$name(&VolumeBackend::new()).await;
            }
        )*
    };
}

sc_tests!(
    sc_01, sc_02, sc_03, sc_04, sc_05, sc_06, sc_07, sc_08, sc_09, sc_10, sc_11, sc_12, sc_13, sc_14, sc_15, sc_16,
    sc_17, sc_18, sc_19, sc_20, sc_21, sc_22, sc_23, sc_24, sc_25, sc_26, sc_27, sc_28, sc_29, sc_30, sc_31, sc_32,
    sc_33, sc_34, sc_35, sc_36, sc_37, sc_38, sc_39, sc_40, sc_41, sc_42, sc_43, sc_45, sc_46, sc_48, sc_49, sc_50,
    sc_51, sc_52, sc_53,
);

macro_rules! sf_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            async fn $name() {
                formats::$name(&VolumeBackend::new()).await;
            }
        )*
    };
}

sf_tests!(sf_01, sf_02, sf_03, sf_04, sf_05, sf_07, sf_08_volume);

/// SF-06 from volume to volume.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sf_06() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = std::fs::canonicalize(dir.path()).expect("canonical path");
    formats::sf_06(&VolumeBackend::new(), &VolumeBackend::new(), &path).await;
}

macro_rules! al_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            async fn $name() {
                alerts::$name(&VolumeBackend::new()).await;
            }
        )*
    };
}

// AL-T07 and AL-T10: the common tests of 5.34 for an alert (32.8). The volume writes alerts since 0.10.0.
al_tests!(
    al_t07_the_worked_example,
    al_t07_create_and_save,
    al_t07_create_refusals,
    al_t07_move_delete_restore,
    al_t07_save_ids,
    al_t07_concurrent_saves,
    al_t07_max_alerts,
    al_t07_poll_and_catalog,
    al_t07_invalid_stored_alert,
    al_t10_history,
);

/// AL-T08: the folder rule of 22.16, with 200 rounds of a folder delete and an alert create at the same time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_t08_the_folder_rule() {
    alerts::al_t08_the_folder_rule(&VolumeBackend::new(), 200).await;
}

/// AL-T09: the volume reads the alert files, and a change outside Hune gives no `external` version (22.10, 22.15).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_t09_the_volume_reads_alert_files() {
    alerts::al_t09_the_volume_reads_alert_files(&VolumeBackend::new()).await;
}

/// AL-T09: the scan rules of the alert files (22.10 items 3 to 8).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_t09_the_scan_rules_of_alert_files() {
    alerts::al_t09_the_scan_rules_of_alert_files(&VolumeBackend::new()).await;
}

/// 22.10 item 3: with `alerting.enabled = false` the scan ignores an alert file.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_t09_the_alert_files_are_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("canonical root");
    let opts = VolumeOptions {
        root: root.clone(),
        read_only: false,
        rescan_interval: std::time::Duration::from_secs(1),
        history_keep: 100,
        alerts: false,
    };
    let store = AnyStore::Volume(VolumeStore::open(opts).await.expect("open"));
    alerts::al_t09_the_alert_files_are_off(&store, &VolumeHooks::new(&root, Faults::new())).await;
}

/// AL-T16 and AL-T17 from volume to volume: a volume with alert files and their versions exports, imports into a new
/// volume and exports again with the same bytes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn al_t17_volume_to_volume() {
    let backend = VolumeBackend::new();
    let src = backend.new_store(100).await;
    let Hooks::Volume(h) = &src.hooks else { panic!("volume hooks") };
    src.store
        .create_folder(&hune_store::conformance::fid("f"), &hune_store::FolderTitle::parse("F").unwrap())
        .await
        .unwrap();
    let a = alerts::alert("a1", "One");
    let b = alerts::alert("a1", "Two");
    h.write_alert(&hune_store::conformance::fid("f"), &hune_store::conformance::uid("a1"), b.bytes()).unwrap();
    for (n, doc) in [(1u64, &a), (2, &b)] {
        let m = hune_store::VersionMeta {
            uid: hune_store::conformance::uid("a1"),
            version: n,
            kind: if n == 1 { hune_store::VersionKind::Create } else { hune_store::VersionKind::Disable },
            folder: hune_store::conformance::fid("f"),
            etag: Some(*doc.etag()),
            saved_at: hune_store::conformance::meta(n).saved_at,
            saved_by: hune_store::Subject::anonymous(),
            message: hune_store::Message::default(),
            save_id: None,
            size: None,
        };
        h.inject_alert_version(&m, Some(doc.bytes())).unwrap();
    }
    let scratch = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(scratch.path()).unwrap();
    let (one, two) = (base.join("one"), base.join("two"));
    let r = hune_store::export_to_dir(&src.store, &one).await.expect("export");
    assert_eq!((r.alerts, r.alert_versions), (1, 2), "AL-T16 counts");
    let dst = backend.new_store(100).await;
    hune_store::import_from_dir(&one, &dst.store).await.expect("import");
    hune_store::export_to_dir(&dst.store, &two).await.expect("second export");
    hune_store::conformance::transfer::assert_dirs_equal(&one, &two, "AL-T17");
}

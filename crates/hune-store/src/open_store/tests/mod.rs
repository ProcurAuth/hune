// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tests of `OpenStore` on the volume backend: the read-only flag, the checked first load (5.43), `check-files`
//! (13.19a), the stale tracking (5.44) and the events. The tests change files of a volume with plain file calls, as
//! `git pull` does.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hune_core::document::{CanonicalDocument, validate};

use super::*;
use crate::catalog::{Catalog, Source};
use crate::types::{CanonicalAlert, Message, SaveId, Subject, UtcMillis};
use crate::volume::{VolumeOptions, VolumeStore};

const NODES_JSON: &str = include_str!("../../../../../tests/fixtures/dashboards/nodes.json");
const ALERT_JSON: &str = include_str!("../../../../../tests/fixtures/alerts/api-errors.alert.json");

fn uid(s: &str) -> Uid {
    Uid::parse(s).expect("test uid")
}

fn fid(s: &str) -> FolderId {
    FolderId::parse(s).expect("test folder id")
}

fn title(s: &str) -> FolderTitle {
    FolderTitle::parse(s).expect("test folder title")
}

fn doc_text(uid: &str, title: &str) -> String {
    NODES_JSON.replacen("  \"uid\": \"nodes\",", &format!("  \"uid\": \"{uid}\","), 1).replacen(
        "  \"title\": \"Nodes\",",
        &format!("  \"title\": \"{title}\","),
        1,
    )
}

fn doc(uid: &str, title: &str) -> CanonicalDocument {
    validate(doc_text(uid, title).as_bytes(), None).expect("the fixture is valid")
}

fn alert_text(uid: &str) -> String {
    ALERT_JSON.replacen("  \"uid\": \"api-errors\",", &format!("  \"uid\": \"{uid}\","), 1)
}

fn alert(uid: &str) -> CanonicalAlert {
    CanonicalAlert::read_stored(alert_text(uid).as_bytes(), None).expect("the fixture alert is valid").0
}

fn meta(n: u64) -> WriteMeta {
    let mut id = [0u8; 16];
    id[8..].copy_from_slice(&n.to_be_bytes());
    id[6] = 0x40;
    id[8] |= 0x80;
    WriteMeta {
        saved_by: Subject::parse("alice").expect("subject"),
        saved_at: UtcMillis::from_millis(1_794_211_200_000 + i64::try_from(n).unwrap_or(0) * 1000 + 123),
        message: Message::parse(&format!("write {n}")).expect("message"),
        save_id: Some(SaveId::from_bytes(id)),
    }
}

fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(d.path()).unwrap();
    (d, root)
}

async fn volume(root: &Path, read_only: bool) -> AnyStore {
    let opts = VolumeOptions {
        root: root.to_path_buf(),
        read_only,
        rescan_interval: Duration::from_secs(1),
        history_keep: 100,
        alerts: true,
    };
    AnyStore::Volume(VolumeStore::open(opts).await.unwrap())
}

/// Writes a folder with dashboards in a volume, through a writable store that closes at the end.
async fn seed(root: &Path, folder: &str, folder_title: &str, dashboards: &[(&str, &str)]) {
    let s = volume(root, false).await;
    s.create_folder(&fid(folder), &title(folder_title)).await.unwrap();
    for (n, (u, t)) in dashboards.iter().enumerate() {
        s.create(&fid(folder), &doc(u, t), VersionKind::Create, &meta(n as u64 + 1)).await.unwrap();
    }
}

async fn open(root: &Path, read_only: bool) -> OpenStore {
    OpenStore::new(volume(root, read_only).await, Some(root.to_path_buf()), Duration::ZERO, read_only)
}

/// A volume with the folder `ops` and the dashboard `one`, opened read-only or not.
async fn one(read_only: bool) -> (OpenStore, tempfile::TempDir, PathBuf) {
    let (d, root) = dir();
    seed(&root, "ops", "Operations", &[("one", "One")]).await;
    (open(&root, read_only).await, d, root)
}

fn rejected(events: &[StoreEvent]) -> Vec<&StoreEvent> {
    events.iter().filter(|e| matches!(e, StoreEvent::RescanRejected { .. })).collect()
}

#[tokio::test]
async fn the_first_load_counts_the_store_and_the_catalog_takes_it_without_a_second_read() {
    let (store, _d, _root) = one(false).await;
    let report = store.open_checked().await.unwrap();
    assert_eq!(report, StoreReport { folders: 1, dashboards: 1, alerts: 0, invalid: 0 });
    let catalog = Catalog::load(&store).await.unwrap();
    assert_eq!(catalog.entries().len(), 1);
    assert_eq!(catalog.folders().len(), 1);
    assert_eq!(store.backend_name(), "volume");
    assert!(store.pg().is_none());
    assert!(store.path().is_some());
}

#[tokio::test]
async fn a_read_only_store_refuses_each_write_of_the_dashboards() {
    let (store, _d, root) = one(true).await;
    store.open_checked().await.unwrap();
    assert!(store.read_only());
    let etag = store.get(&uid("one")).await.unwrap().etag;
    let ro = |r: Result<(), StoreError>| assert!(matches!(r, Err(StoreError::ReadOnly)), "{r:?}");
    ro(store.save(&doc("one", "Changed"), &etag, &fid("ops"), VersionKind::Save, &meta(9)).await.map(|_| ()));
    ro(store.delete(&uid("one"), &etag, &fid("ops"), &meta(9)).await.map(|_| ()));
    ro(store.move_to(&uid("one"), &FolderId::root(), &etag, &fid("ops"), &meta(9)).await.map(|_| ()));
    ro(store.restore(&uid("one"), 1, None, None, &meta(9)).await.map(|_| ()));
    ro(store.create(&fid("ops"), &doc("new-one", "New"), VersionKind::Create, &meta(9)).await.map(|_| ()));
    ro(store.create_folder(&fid("more"), &title("More")).await);
    ro(store.rename_folder(&fid("ops"), &title("Renamed")).await);
    ro(store.delete_folder(&fid("ops")).await);
    ro(store.import_begin().await.map(|_| ()));
    // The reads work, and nothing changed on the disk.
    assert!(store.get(&uid("one")).await.is_ok());
    assert!(store.export_begin().await.is_ok());
    assert!(store.history(&uid("one"), None, 10).await.is_ok());
    assert!(store.check_consistency().await.unwrap().is_empty());
    assert!(!root.join("ops/new-one.json").exists());
    assert!(root.join("ops/one.json").is_file());
}

#[tokio::test]
async fn a_read_only_store_refuses_each_write_of_the_alerts() {
    let (store, _d, _root) = one(true).await;
    let ro = |r: Result<(), StoreError>| assert!(matches!(r, Err(StoreError::ReadOnly)), "{r:?}");
    ro(store.create(&fid("ops"), &alert("an-alert"), VersionKind::Create, &meta(9)).await.map(|_| ()));
    let etag = store.get(&uid("one")).await.unwrap().etag;
    ro(store.save(&alert("an-alert"), &etag, &fid("ops"), VersionKind::Save, &meta(9)).await.map(|_| ()));
    let key = DocKey::alert(uid("an-alert"));
    ro(store.delete(&key, &etag, &fid("ops"), &meta(9)).await.map(|_| ()));
    ro(store.move_to(&key, &fid("ops"), &etag, &fid("ops"), &meta(9)).await.map(|_| ()));
    ro(store.restore(&key, 1, None, None, &meta(9)).await.map(|_| ()));
}

#[tokio::test]
async fn a_writable_store_writes_and_keeps_the_history() {
    let (store, _d, root) = one(false).await;
    store.open_checked().await.unwrap();
    assert!(!store.read_only());
    store.create(&fid("ops"), &doc("two", "Two"), VersionKind::Create, &meta(10)).await.unwrap();
    let c = store.get(&uid("two")).await.unwrap();
    store.save(&doc("two", "Two b"), &c.etag, &fid("ops"), VersionKind::Save, &meta(11)).await.unwrap();
    store.create_folder(&fid("more"), &title("More")).await.unwrap();
    assert_eq!(store.history(&uid("two"), None, 10).await.unwrap().len(), 2);
    assert!(root.join("more/_folder.json").is_file());
    // A dashboard at the root of the volume.
    let created = store.create(&FolderId::root(), &doc("top", "Top"), VersionKind::Create, &meta(12)).await.unwrap();
    assert!(created.folder.is_root());
    assert!(root.join("top.json").is_file());
    store.delete_folder(&fid("more")).await.unwrap();
}

#[tokio::test]
async fn a_dashboard_at_the_root_is_counted_and_follows_the_read_only_flag() {
    let (d, root) = dir();
    seed(&root, "ops", "Operations", &[("one", "One")]).await;
    fs::write(root.join("top.json"), doc_text("top", "Top")).unwrap();
    let store = open(&root, true).await;
    let report = store.open_checked().await.unwrap();
    assert_eq!((report.folders, report.dashboards), (1, 2));
    let etag = store.get(&uid("top")).await.unwrap().etag;
    let r = store.save(&doc("top", "Changed"), &etag, &FolderId::root(), VersionKind::Save, &meta(9)).await;
    assert!(matches!(r, Err(StoreError::ReadOnly)), "{r:?}");
    let r = store.move_to(&uid("top"), &fid("ops"), &etag, &FolderId::root(), &meta(9)).await;
    assert!(matches!(r, Err(StoreError::ReadOnly)), "{r:?}");
    drop(d);
}

#[tokio::test]
async fn a_read_only_store_with_no_document_stops_the_start_and_a_writable_store_can_be_empty() {
    let (d, root) = dir();
    let report = open(&root, false).await.open_checked().await.unwrap();
    assert_eq!(report, StoreReport::default());
    let issue = open(&root, true).await.open_checked().await.unwrap_err();
    assert_eq!(issue.0, "storage.volume is a read-only store and has no dashboard and no alert");
    // A folder with no document does not count: the store still has nothing to show.
    seed(&root, "ops", "Operations", &[]).await;
    let issue = open(&root, true).await.open_checked().await.unwrap_err();
    assert_eq!(issue.0, "storage.volume is a read-only store and has no dashboard and no alert");
    drop(d);
}

#[tokio::test]
async fn a_file_that_is_not_valid_stops_the_start_with_its_block_file_and_reason() {
    for read_only in [false, true] {
        let (d, root) = dir();
        seed(&root, "ops", "Operations", &[("good", "Good")]).await;
        fs::write(root.join("ops/bad.json"), b"{").unwrap();
        let issue = open(&root, read_only).await.open_checked().await.unwrap_err().0;
        let file = root.join("ops/bad.json");
        assert!(issue.starts_with(&format!("storage.volume: the file {} is not valid: ", file.display())), "{issue}");
        drop(d);
    }
}

#[tokio::test]
async fn an_alert_file_that_is_not_valid_stops_the_start() {
    let (d, root) = dir();
    seed(&root, "ops", "Operations", &[("good", "Good")]).await;
    fs::write(root.join("ops/bad.alert.json"), b"{").unwrap();
    let issue = open(&root, false).await.open_checked().await.unwrap_err().0;
    let file = root.join("ops/bad.alert.json");
    assert!(issue.starts_with(&format!("storage.volume: the file {} is not valid: ", file.display())), "{issue}");
    drop(d);
}

/// `check-files` (13.19a): `OpenStore::check_files` lists each fault of 5.43 items 2 and 3, where the start stops at
/// the first one, with the texts of the start.
#[tokio::test]
async fn check_files_lists_each_fault_of_the_start_in_the_order_of_13_19a() {
    let (d, root) = dir();
    // The folder `ops` with two files that are not valid, and a folder with no folder file that holds a file.
    seed(&root, "ops", "Operations", &[("good", "Good")]).await;
    fs::write(root.join("ops/bad.json"), b"{").unwrap();
    fs::write(root.join("ops/also-bad.json"), b"[]").unwrap();
    fs::create_dir(root.join("nofolder")).unwrap();
    fs::copy(root.join("ops/good.json"), root.join("nofolder/inside.json")).unwrap();
    let faults = open(&root, true).await.check_files().await;
    let lines: Vec<&str> = faults.iter().map(|f| f.0.as_str()).collect();
    let root_text = root.display();
    // The files in the byte order of their paths relative to the root, one line for each error.
    let prefixes = [
        format!("storage.volume: the folder file {root_text}/nofolder/_folder.json is not valid: "),
        format!("storage.volume: the file {root_text}/nofolder/inside.json is not valid: "),
        format!("storage.volume: the file {root_text}/ops/also-bad.json is not valid: "),
        format!("storage.volume: the file {root_text}/ops/bad.json is not valid: "),
    ];
    let mut at = 0;
    for prefix in &prefixes {
        let n = lines[at..].iter().take_while(|l| l.starts_with(prefix.as_str())).count();
        assert!(n >= 1, "{prefix}\n{lines:#?}");
        at += n;
    }
    assert_eq!(at, lines.len(), "{lines:#?}");
    // The start stops at the first fault, with the same text.
    let first = open(&root, true).await.open_checked().await.unwrap_err();
    assert_eq!(first, faults[0]);
    drop(d);
}

#[tokio::test]
async fn check_files_gives_the_empty_store_fault_last_and_writes_nothing() {
    let (d, root) = dir();
    let faults = open(&root, true).await.check_files().await;
    assert_eq!(
        faults,
        [StartIssue("storage.volume is a read-only store and has no dashboard and no alert".to_owned())]
    );
    assert!(fs::read_dir(&root).unwrap().next().is_none(), "the read-only open writes nothing");
    // A writable store can be empty, and a good store has no fault.
    assert!(open(&root, false).await.check_files().await.is_empty());
    let (store, _d2, _r) = one(true).await;
    assert!(store.check_files().await.is_empty());
    // `check_files` keeps nothing: the next load reads the store.
    assert!(store.open_checked().await.is_ok());
    drop(d);
}

#[tokio::test]
async fn the_poll_keeps_the_last_valid_state_of_a_file_that_becomes_not_valid() {
    let (store, _d, root) = one(true).await;
    store.open_checked().await.unwrap();
    let catalog = Catalog::load(&store).await.unwrap();
    let file = root.join("ops/one.json");
    let good = fs::read(&file).unwrap();
    assert!(!store.is_stale(&uid("one")));
    assert_eq!(store.invalid_files(), 0);

    // The file becomes not valid: the dashboard stays valid and shows the warning.
    fs::write(&file, b"{ not json").unwrap();
    let result = catalog.poll(&store).await;
    assert!(result.outcome.is_ok(), "{:?}", result.outcome);
    assert!(matches!(*catalog.get(&uid("one")).unwrap(), CatalogEntry::Valid { .. }));
    assert!(store.is_stale(&uid("one")));
    assert_eq!(store.invalid_files(), 1);
    let events = rejected(&result.events);
    assert_eq!(events.len(), 1, "{:?}", result.events);
    match events[0] {
        StoreEvent::RescanRejected { store, path, reason } => {
            assert_eq!(store, "volume");
            assert_eq!(path, &file.display().to_string());
            assert!(reason.ends_with("the last valid state stays"), "{reason}");
        }
        _ => unreachable!(),
    }
    // The same invalid file does not give a second event.
    let again = catalog.poll(&store).await;
    assert!(rejected(&again.events).is_empty(), "{:?}", again.events);
    assert!(store.is_stale(&uid("one")));

    // The file becomes valid again: the warning goes.
    fs::write(&file, &good).unwrap();
    assert!(catalog.poll(&store).await.outcome.is_ok());
    assert!(!store.is_stale(&uid("one")));
    assert_eq!(store.invalid_files(), 0);

    // A file that is deleted leaves the catalog.
    fs::remove_file(&file).unwrap();
    catalog.poll(&store).await.outcome.unwrap();
    assert!(catalog.get(&uid("one")).is_none());
}

#[tokio::test]
async fn a_new_file_that_is_not_valid_has_no_entry_and_is_counted() {
    let (store, _d, root) = one(true).await;
    store.open_checked().await.unwrap();
    let catalog = Catalog::load(&store).await.unwrap();
    fs::write(root.join("ops/broken.json"), b"nope").unwrap();
    let result = catalog.poll(&store).await;
    assert!(result.outcome.is_ok());
    assert!(catalog.get(&uid("broken")).is_none());
    assert_eq!(store.invalid_files(), 1);
    assert!(!store.is_stale(&uid("broken")));
    let events = rejected(&result.events);
    assert_eq!(events.len(), 1);
    match events[0] {
        StoreEvent::RescanRejected { reason, .. } => {
            assert!(reason.ends_with("storage.volume has no last valid state, so the file is ignored"), "{reason}");
        }
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn an_alert_file_that_becomes_not_valid_keeps_its_last_valid_state() {
    let (d, root) = dir();
    seed(&root, "ops", "Operations", &[("one", "One")]).await;
    fs::write(root.join("ops/an-alert.alert.json"), alert_text("an-alert")).unwrap();
    let store = open(&root, true).await;
    let report = store.open_checked().await.unwrap();
    assert_eq!((report.dashboards, report.alerts), (1, 1));
    let catalog = Catalog::load(&store).await.unwrap();
    let key = DocKey::alert(uid("an-alert"));
    assert!(!store.is_stale(&key));
    assert!(!store.is_stale(&uid("an-alert")), "a Uid names a dashboard: the alert is another name space");

    fs::write(root.join("ops/an-alert.alert.json"), b"{ not json").unwrap();
    let result = catalog.poll(&store).await;
    assert!(result.outcome.is_ok());
    assert!(store.is_stale(&key));
    assert!(!store.is_stale(&uid("one")));
    assert_eq!(store.invalid_files(), 1);
    assert_eq!(rejected(&result.events).len(), 1);

    fs::write(root.join("ops/an-alert.alert.json"), alert_text("an-alert")).unwrap();
    assert!(catalog.poll(&store).await.outcome.is_ok());
    assert!(!store.is_stale(&key));
    assert_eq!(store.invalid_files(), 0);
    drop(d);
}

#[tokio::test]
async fn a_folder_file_that_becomes_not_valid_keeps_its_last_valid_state() {
    let (store, _d, root) = one(true).await;
    store.open_checked().await.unwrap();
    let catalog = Catalog::load(&store).await.unwrap();
    let file = root.join("ops/_folder.json");
    let good = fs::read(&file).unwrap();
    fs::write(&file, b"{ not json").unwrap();
    let result = catalog.poll(&store).await;
    assert!(result.outcome.is_ok());
    assert_eq!(catalog.folders().len(), 1, "the folder keeps its last valid state");
    // The folder and the dashboard in it (the context of the entry is invalid) are both not valid now.
    assert_eq!(store.invalid_files(), 2);
    assert!(store.is_stale(&uid("one")));
    assert_eq!(rejected(&result.events).len(), 2, "one event for the folder file, one for the dashboard in it");
    fs::write(&file, &good).unwrap();
    assert!(catalog.poll(&store).await.outcome.is_ok());
    assert_eq!(store.invalid_files(), 0);
}

#[tokio::test]
async fn the_catalog_sees_an_own_write_at_once_and_the_events_stay_empty() {
    let (store, _d, _root) = one(false).await;
    store.open_checked().await.unwrap();
    let catalog = Catalog::load(&store).await.unwrap();
    store.create(&fid("ops"), &doc("two", "Two"), VersionKind::Create, &meta(5)).await.unwrap();
    assert!(catalog.refresh_uid(&store, &uid("two")).await);
    assert!(catalog.get(&uid("two")).is_some());
    store.create_folder(&fid("more"), &title("More")).await.unwrap();
    assert!(catalog.refresh_folders(&store).await);
    assert_eq!(catalog.folders().len(), 2);
    assert!(rejected(&Source::drain_events(&store)).is_empty());
    assert!(store.drain_events().is_empty(), "the events are taken one time");
}

#[tokio::test]
async fn a_file_that_becomes_not_valid_after_an_own_write_keeps_the_state_of_the_write() {
    let (store, _d, root) = one(false).await;
    store.open_checked().await.unwrap();
    let catalog = Catalog::load(&store).await.unwrap();
    store.create(&fid("ops"), &doc("two", "Two"), VersionKind::Create, &meta(5)).await.unwrap();
    assert!(catalog.refresh_uid(&store, &uid("two")).await);
    let etag = *catalog.get(&uid("two")).unwrap().etag();
    // A writer outside Hune breaks the file of the dashboard that Hune wrote.
    fs::write(root.join("ops/two.json"), b"{ not json").unwrap();
    let result = catalog.poll(&store).await;
    assert!(result.outcome.is_ok());
    let entry = catalog.get(&uid("two")).unwrap();
    assert!(matches!(*entry, CatalogEntry::Valid { .. }));
    assert_eq!(*entry.etag(), etag, "the state is the last valid state");
    assert!(store.is_stale(&uid("two")));
    assert_eq!(store.invalid_files(), 1);
    // A save with the etag of the last valid state gives a conflict: the file on disk differs.
    let r = store.save(&doc("two", "Two b"), &etag, &fid("ops"), VersionKind::Save, &meta(6)).await;
    assert!(matches!(r, Err(StoreError::Conflict(_))), "{r:?}");
}

#[tokio::test]
async fn a_folder_write_keeps_the_known_folders_and_drops_a_deleted_one() {
    let (store, _d, root) = one(false).await;
    store.open_checked().await.unwrap();
    let catalog = Catalog::load(&store).await.unwrap();
    store.create_folder(&fid("more"), &title("More")).await.unwrap();
    assert!(catalog.refresh_folders(&store).await);
    store.delete_folder(&fid("more")).await.unwrap();
    assert!(catalog.refresh_folders(&store).await);
    assert_eq!(catalog.folders().len(), 1);
    // A folder file that an outside writer breaks gives its last valid state at the next poll.
    fs::write(root.join("ops/_folder.json"), b"{").unwrap();
    assert!(catalog.poll(&store).await.outcome.is_ok());
    assert_eq!(catalog.folders().len(), 1);
    assert_eq!(store.invalid_files(), 2, "the folder and its dashboard");
}

#[tokio::test]
async fn the_toggles_of_a_volume_give_nothing_when_the_alert_has_no_version() {
    let (d, root) = dir();
    seed(&root, "ops", "Operations", &[("one", "One")]).await;
    fs::write(root.join("ops/an-alert.alert.json"), alert_text("an-alert")).unwrap();
    let store = open(&root, true).await;
    store.open_checked().await.unwrap();
    let uids = vec!["an-alert".to_owned(), "missing".to_owned(), "Not A Uid".to_owned()];
    let mut status = StatusRows::default();
    store.complete_status_toggles(&mut status, &uids).await.unwrap();
    assert!(status.toggles.is_empty(), "{:?}", status.toggles);
    let mut spans = SpanRows::default();
    store.complete_span_toggles(&mut spans, "an-alert").await.unwrap();
    assert!(spans.toggles.is_empty());
    store.complete_span_toggles(&mut spans, "missing").await.unwrap();
    assert!(spans.toggles.is_empty());
    drop(d);
}

#[tokio::test]
async fn the_poll_interval_and_the_path_are_the_values_of_the_constructor() {
    let (store, _d, root) = one(false).await;
    assert_eq!(store.poll_interval(), Duration::ZERO);
    assert_eq!(store.path(), Some(root.as_path()));
    assert!(format!("{store:?}").contains("volume"));
    let any = volume(&root, true).await;
    let from: OpenStore = any.into();
    assert!(!from.read_only());
    assert!(from.path().is_none());
}

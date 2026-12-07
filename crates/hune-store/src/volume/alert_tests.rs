// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alert write path of the volume (0.10.0): an alert is written, versioned and refused as a dashboard is.
//!
//! The backend-wide cases are in the conformance suite (AL-T07 to AL-T10). These tests cover what only a volume has:
//! the files and the history directory of an alert, the refusals of a read-only volume, the lock of the instance, the
//! alert files off, the events of an outside change, and the start clean-up of `.history-alert`.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::faults::{FaultAction, FaultPoint, Faults};
use super::testing::VolumeHooks;
use super::{OpenErrorKind, VolumeOptions, VolumeStore};
use crate::store::StoreEvent;
use crate::types::{
    CanonicalAlert, CanonicalDocument, CatalogEntry, DocKind, Etag, FolderId, FolderTitle, Message, Outcome, SaveId,
    StoreDocument, StoreError, Subject, Uid, UtcMillis, ValidVersion, VersionKind, WriteMeta,
};

const API_ERRORS: &str = include_str!("../../../../tests/fixtures/alerts/api-errors.alert.json");
const NODES: &str = include_str!("../../../../tests/fixtures/dashboards/nodes.json");

fn uid(s: &str) -> Uid {
    Uid::parse(s).unwrap()
}

fn fid(s: &str) -> FolderId {
    FolderId::parse(s).unwrap()
}

fn alert_text(uid: &str, title: &str, enabled: bool) -> String {
    API_ERRORS
        .replacen("  \"uid\": \"api-errors\",", &format!("  \"uid\": \"{uid}\","), 1)
        .replacen("  \"title\": \"API error rate while the API answers\",", &format!("  \"title\": \"{title}\","), 1)
        .replacen("  \"enabled\": true,", &format!("  \"enabled\": {enabled},"), 1)
}

fn alert(uid: &str, title: &str) -> CanonicalAlert {
    alert_with(uid, title, true)
}

fn alert_with(uid: &str, title: &str, enabled: bool) -> CanonicalAlert {
    CanonicalAlert::read_stored(alert_text(uid, title, enabled).as_bytes(), None).expect("the fixture is valid").0
}

fn dashboard(uid: &str) -> CanonicalDocument {
    let text = NODES.replacen("  \"uid\": \"nodes\",", &format!("  \"uid\": \"{uid}\","), 1);
    hune_core::document::validate(text.as_bytes(), None).expect("the fixture is valid")
}

fn meta(n: u64) -> WriteMeta {
    let mut b = [0u8; 16];
    b[8..].copy_from_slice(&n.to_be_bytes());
    b[6] = 0x40;
    b[8] |= 0x80;
    WriteMeta {
        saved_by: Subject::parse("alice").unwrap(),
        saved_at: UtcMillis::from_millis(1_794_211_200_000 + i64::try_from(n).unwrap() * 1000),
        message: Message::parse(&format!("write {n}")).unwrap(),
        save_id: Some(SaveId::from_bytes(b)),
    }
}

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    faults: Faults,
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        Env { _dir: dir, root, faults: Faults::new() }
    }

    fn opts(&self, read_only: bool, alerts: bool, keep: u32) -> VolumeOptions {
        VolumeOptions {
            root: self.root.clone(),
            read_only,
            rescan_interval: Duration::from_secs(5),
            history_keep: keep,
            alerts,
        }
    }

    async fn writer(&self, keep: u32) -> VolumeStore {
        let s = VolumeStore::open_with_faults(self.opts(false, true, keep), self.faults.clone()).await.unwrap();
        s.create_folder(&fid("f"), &FolderTitle::parse("F").unwrap()).await.unwrap();
        s.create_folder(&fid("g"), &FolderTitle::parse("G").unwrap()).await.unwrap();
        s
    }

    fn hooks(&self) -> VolumeHooks {
        VolumeHooks::new(&self.root, self.faults.clone())
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

/// The relative path and the bytes of each file and directory under `dir`.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let rel = e.path().strip_prefix(base).unwrap().display().to_string();
            if e.file_type().unwrap().is_dir() {
                out.insert(format!("{rel}/"), Vec::new());
                walk(base, &e.path(), out);
            } else {
                out.insert(rel, std::fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[tokio::test]
async fn an_alert_has_its_file_and_its_versions() {
    let env = Env::new();
    let s = env.writer(100).await;
    let (f, g, k) = (fid("f"), fid("g"), uid("a1"));
    let a = alert("a1", "First");
    let w = s.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
    assert_eq!((w.version, w.outcome, w.etag), (1, Outcome::Written, Some(*a.etag())));
    // The file holds the canonical bytes, with the mode of 5.20. The alert is not a dashboard.
    assert_eq!(std::fs::read(env.path("f/a1.alert.json")).unwrap(), a.bytes());
    assert_eq!(std::fs::metadata(env.path("f/a1.alert.json")).unwrap().permissions().mode() & 0o7777, 0o640);
    assert!(!env.path("f/a1.json").exists());
    assert_eq!(files(&env.path(".history-alert/a1")), ["1.alert.json", "1.meta.json"]);
    assert!(!env.path(".history/a1").exists(), "the dashboard history is not touched");
    // Save, then the control kinds.
    let a2 = alert("a1", "Second");
    s.save(&a2, a.etag(), &f, VersionKind::Save, &meta(2)).await.unwrap();
    let off = alert_with("a1", "Second", false);
    s.save(&off, a2.etag(), &f, VersionKind::Disable, &meta(3)).await.unwrap();
    s.save(&a2, off.etag(), &f, VersionKind::Enable, &meta(4)).await.unwrap();
    // Move keeps the bytes and renames the file.
    let m = s.move_to(DocKind::Alert, &k, &g, a2.etag(), &f, &meta(5)).await.unwrap();
    assert_eq!((m.version, m.folder.clone(), m.etag), (5, g.clone(), Some(*a2.etag())));
    assert!(!env.path("f/a1.alert.json").exists() && env.path("g/a1.alert.json").is_file());
    // Delete writes a tombstone and removes the file, and the versions stay.
    let d = s.delete(DocKind::Alert, &k, a2.etag(), &g, &meta(6)).await.unwrap();
    assert_eq!((d.version, d.etag), (6, None));
    assert!(!env.path("g/a1.alert.json").exists());
    assert!(matches!(s.get(DocKind::Alert, &k).await, Err(StoreError::NotFound)));
    let h = s.history(DocKind::Alert, &k, None, 100).await.unwrap();
    let kinds: Vec<VersionKind> = h.iter().rev().map(|v| v.kind).collect();
    assert_eq!(
        kinds,
        [
            VersionKind::Create,
            VersionKind::Save,
            VersionKind::Disable,
            VersionKind::Enable,
            VersionKind::Move,
            VersionKind::Delete
        ]
    );
    assert_eq!(h[0].size, None, "a tombstone has no bytes");
    assert_eq!(h[1].size, Some(a2.bytes().len() as u64));
    // A restore of a deleted alert is a create: it brings the folder of the version back.
    let r = s.restore(DocKind::Alert, &k, 2, None, None, &meta(7)).await.unwrap();
    assert_eq!((r.version, r.folder.clone(), r.etag), (7, f.clone(), Some(*a2.etag())));
    assert_eq!(std::fs::read(env.path("f/a1.alert.json")).unwrap(), a2.bytes());
    // The API path: the caller validates the version, `restore_valid` writes it.
    let v = s.version(DocKind::Alert, &k, 1).await.unwrap();
    let valid = ValidVersion::<CanonicalAlert>::check_as(&k, &v).unwrap();
    let r = s.restore_valid(&valid, Some(a2.etag()), Some(&f), &meta(8)).await.unwrap();
    assert_eq!((r.version, r.etag), (8, Some(*a.etag())));
    assert_eq!(s.restore_checks(), 1, "restore validates one time; restore_valid validates nothing");
    assert_eq!(s.get(DocKind::Alert, &k).await.unwrap().version, 8);
}

#[tokio::test]
async fn the_retention_keeps_the_newest_alert_versions() {
    let env = Env::new();
    let s = env.writer(2).await;
    let f = fid("f");
    let mut cur = alert("a1", "T0");
    s.create(&f, &cur, VersionKind::Create, &meta(1)).await.unwrap();
    for n in 2..=4u64 {
        let next = alert("a1", &format!("T{n}"));
        s.save(&next, cur.etag(), &f, VersionKind::Save, &meta(n)).await.unwrap();
        cur = next;
    }
    assert_eq!(
        files(&env.path(".history-alert/a1")),
        ["3.alert.json", "3.meta.json", "4.alert.json", "4.meta.json"],
        "history_keep = 2"
    );
    let n: Vec<u64> =
        s.history(DocKind::Alert, &uid("a1"), None, 10).await.unwrap().iter().map(|v| v.version).collect();
    assert_eq!(n, [4, 3]);
    assert_eq!(s.version(DocKind::Alert, &uid("a1"), 1).await, Err(StoreError::VersionNotFound));
}

#[tokio::test]
async fn a_dashboard_and_an_alert_can_have_the_same_uid() {
    let env = Env::new();
    let s = env.writer(100).await;
    let f = fid("f");
    let (d, a) = (dashboard("x"), alert("x", "Alert x"));
    s.create(&f, &d, VersionKind::Create, &meta(1)).await.unwrap();
    s.create(&f, &a, VersionKind::Create, &meta(2)).await.unwrap();
    assert!(env.path("f/x.json").is_file() && env.path("f/x.alert.json").is_file());
    assert!(env.path(".history/x").is_dir() && env.path(".history-alert/x").is_dir());
    // The own writes of the two kinds are known apart: a poll after them reports no outside change.
    let snap = s.load().await.unwrap();
    assert_eq!((snap.entries.len(), snap.alerts.len()), (1, 1));
    let a2 = alert("x", "Alert x again");
    s.save(&a2, a.etag(), &f, VersionKind::Save, &meta(3)).await.unwrap();
    let _ = s.drain_events();
    let delta = s.poll(&snap.marks).await.unwrap();
    assert_eq!(delta.alerts.len(), 1, "the poll sees the changed alert");
    assert!(delta.entries.is_empty(), "the dashboard did not change");
    let external: Vec<_> =
        s.drain_events().into_iter().filter(|e| matches!(e, StoreEvent::ExternalChange { .. })).collect();
    assert!(external.is_empty(), "an own write is not an outside change: {external:?}");
}

#[tokio::test]
async fn an_outside_change_of_an_alert_file_gives_an_event_and_no_version() {
    let env = Env::new();
    let s = env.writer(100).await;
    let h = env.hooks();
    let (f, k) = (fid("f"), uid("a1"));
    let a = alert("a1", "First");
    s.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
    let snap = s.load().await.unwrap();
    // A `git pull` replaces the file.
    let b = alert("a1", "Pulled");
    h.write_alert(&f, &k, b.bytes()).unwrap();
    let _ = s.drain_events();
    let delta = s.poll(&snap.marks).await.unwrap();
    assert_eq!(delta.alerts.len(), 1);
    let ev = s.drain_events();
    assert!(
        ev.iter().any(|e| matches!(e, StoreEvent::ExternalChange { kind: DocKind::Alert, etag_after, .. } if *etag_after == Some(*b.etag()))),
        "{ev:?}"
    );
    // The version list holds no `external` version. The current alert shows the head version and the author `external`.
    let cur = s.get(DocKind::Alert, &k).await.unwrap();
    assert_eq!((cur.etag, cur.version, cur.saved_by), (*b.etag(), 1, Subject::external()));
    assert_eq!(files(&env.path(".history-alert/a1")), ["1.alert.json", "1.meta.json"]);
    // The next write compares the etag of the file and takes the number after the head.
    let c = alert("a1", "Mine");
    let stale = s.save(&c, a.etag(), &f, VersionKind::Save, &meta(2)).await;
    assert!(matches!(stale, Err(StoreError::Conflict(ref i)) if i.etag == *b.etag() && i.version == 1), "{stale:?}");
    let w = s.save(&c, b.etag(), &f, VersionKind::Save, &meta(3)).await.unwrap();
    assert_eq!(w.version, 2);
    // The delete of the file by a tool is a change too.
    let snap = s.load().await.unwrap();
    h.remove_alert(&f, &k).unwrap();
    let delta = s.poll(&snap.marks).await.unwrap();
    assert_eq!(delta.removed_alerts.len(), 1);
    assert!(matches!(s.get(DocKind::Alert, &k).await, Err(StoreError::NotFound)));
    // The history stays after the file is gone, so a restore can bring the alert back.
    assert_eq!(s.history(DocKind::Alert, &k, None, 10).await.unwrap().len(), 2);
}

#[tokio::test]
async fn an_alert_file_that_becomes_not_valid_is_an_invalid_entry_and_a_valid_file_replaces_it() {
    // The volume gives the data of 5.44: the invalid entry with the etag of the raw bytes. The last valid state is
    // kept by the store above (`OpenStore`), which is not part of the volume.
    let env = Env::new();
    let s = env.writer(100).await;
    let h = env.hooks();
    let (f, k) = (fid("f"), uid("a1"));
    let a = alert("a1", "First");
    s.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
    let snap = s.load().await.unwrap();
    let bad = alert_text("a1", "First", true).replacen("\"every\": \"1m\"", "\"every\": \"0s\"", 1);
    h.write_alert(&f, &k, bad.as_bytes()).unwrap();
    let delta = s.poll(&snap.marks).await.unwrap();
    assert_eq!(delta.alerts.len(), 1);
    match &*delta.alerts[0] {
        CatalogEntry::Invalid { etag, errors, .. } => {
            assert_eq!(*etag, Etag::of(bad.as_bytes()));
            assert!(!errors.is_empty());
        }
        CatalogEntry::Valid { .. } => panic!("the entry is not valid"),
    }
    assert!(matches!(s.get(DocKind::Alert, &k).await, Err(StoreError::Invalid(_))));
    // A write of the API replaces the file with the etag of the raw bytes.
    let fixed = alert("a1", "Fixed");
    let w = s.save(&fixed, &Etag::of(bad.as_bytes()), &f, VersionKind::Save, &meta(2)).await.unwrap();
    assert_eq!(w.version, 2);
    // A valid file after a file that is not valid is a new valid entry.
    let delta = s.poll(&delta.marks).await.unwrap();
    assert!(matches!(&*delta.alerts[0], CatalogEntry::Valid { .. }));
}

#[tokio::test]
async fn an_alert_file_at_the_root_is_not_written() {
    let env = Env::new();
    let s = env.writer(100).await;
    let h = env.hooks();
    let a = alert("top", "Top");
    // A create or a restore at the root gives `FolderNotFound`, as PostgreSQL does (22.17).
    let r = s.create(&FolderId::root(), &a, VersionKind::Create, &meta(1)).await;
    assert_eq!(r, Err(StoreError::FolderNotFound));
    assert!(!env.path("top.alert.json").exists());
    // A file that a tool put at the root is an invalid entry: a save and a delete refuse it, and a move brings it
    // to a folder.
    h.write_alert(&FolderId::root(), &uid("top"), a.bytes()).unwrap();
    let k = uid("top");
    let r = s.save(&alert("top", "Other"), a.etag(), &FolderId::root(), VersionKind::Save, &meta(2)).await;
    assert!(matches!(r, Err(StoreError::Invalid(_))), "{r:?}");
    let r = s.delete(DocKind::Alert, &k, a.etag(), &FolderId::root(), &meta(3)).await;
    assert!(matches!(r, Err(StoreError::Invalid(_))), "{r:?}");
    let m = s.move_to(DocKind::Alert, &k, &fid("f"), a.etag(), &FolderId::root(), &meta(4)).await.unwrap();
    assert_eq!((m.version, m.folder.clone()), (1, fid("f")));
    assert!(env.path("f/top.alert.json").is_file() && !env.path("top.alert.json").exists());
    assert_eq!(s.get(DocKind::Alert, &k).await.unwrap().version, 1);
}

#[tokio::test]
async fn a_folder_that_holds_an_alert_is_not_empty() {
    let env = Env::new();
    let s = env.writer(100).await;
    let (f, k) = (fid("f"), uid("a1"));
    let a = alert("a1", "First");
    s.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
    assert_eq!(s.delete_folder(&f).await, Err(StoreError::FolderNotEmpty));
    let ev = s.drain_events();
    assert!(
        ev.iter().any(|e| matches!(e, StoreEvent::FolderNotEmpty { entry, .. } if entry == "a1.alert.json")),
        "{ev:?}"
    );
    assert!(env.path("f/a1.alert.json").is_file(), "nothing is removed");
    // A deleted alert leaves a tombstone in the history only: the history does not count (22.16 item 2).
    s.delete(DocKind::Alert, &k, a.etag(), &f, &meta(2)).await.unwrap();
    s.delete_folder(&f).await.unwrap();
    assert!(!env.path("f").exists());
    assert!(env.path(".history-alert/a1/2.meta.json").is_file());
}

#[tokio::test]
async fn a_read_only_volume_refuses_each_write_of_both_kinds() {
    let env = Env::new();
    let (f, g, k) = (fid("f"), fid("g"), uid("a1"));
    let (a, d) = (alert("a1", "First"), dashboard("d1"));
    {
        let w = env.writer(100).await;
        w.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
        w.create(&f, &d, VersionKind::Create, &meta(2)).await.unwrap();
    }
    let s = VolumeStore::open(env.opts(true, true, 100)).await.unwrap();
    let before = tree(&env.root);
    let (a2, d2) = (alert("a1", "Second"), dashboard("d1"));
    let ro =
        |r: Result<crate::types::Saved, StoreError>, what: &str| assert_eq!(r, Err(StoreError::ReadOnly), "{what}");
    ro(s.create(&f, &alert("a2", "Two"), VersionKind::Create, &meta(3)).await, "create alert");
    ro(s.save(&a2, a.etag(), &f, VersionKind::Save, &meta(4)).await, "save alert");
    ro(s.save(&a2, a.etag(), &f, VersionKind::Disable, &meta(5)).await, "disable alert");
    ro(s.move_to(DocKind::Alert, &k, &g, a.etag(), &f, &meta(6)).await, "move alert");
    ro(s.delete(DocKind::Alert, &k, a.etag(), &f, &meta(7)).await, "delete alert");
    ro(s.restore(DocKind::Alert, &k, 1, None, None, &meta(8)).await, "restore alert");
    let valid = ValidVersion::<CanonicalAlert>::check_as(&k, &s.version(DocKind::Alert, &k, 1).await.unwrap()).unwrap();
    ro(s.restore_valid(&valid, None, None, &meta(9)).await, "restore_valid alert");
    ro(s.create(&f, &dashboard("d2"), VersionKind::Create, &meta(10)).await, "create dashboard");
    ro(s.save(&d2, d.etag(), &f, VersionKind::Save, &meta(11)).await, "save dashboard");
    ro(s.delete(DocKind::Dashboard, &uid("d1"), d.etag(), &f, &meta(12)).await, "delete dashboard");
    assert_eq!(s.create_folder(&fid("h"), &FolderTitle::parse("H").unwrap()).await, Err(StoreError::ReadOnly));
    assert_eq!(s.rename_folder(&g, &FolderTitle::parse("Z").unwrap()).await, Err(StoreError::ReadOnly));
    assert_eq!(s.delete_folder(&g).await, Err(StoreError::ReadOnly));
    assert_eq!(tree(&env.root), before, "a read-only volume writes nothing");
    // The reads work.
    assert_eq!(s.get(DocKind::Alert, &k).await.unwrap().etag, *a.etag());
    assert_eq!(s.history(DocKind::Alert, &k, None, 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_read_only_volume_makes_no_file_at_the_start() {
    let env = Env::new();
    let before = tree(&env.root);
    let s = VolumeStore::open(env.opts(true, true, 100)).await.unwrap();
    drop(s);
    assert_eq!(tree(&env.root), before, "no .hune, no .history, no .history-alert");
}

#[tokio::test]
async fn the_lock_of_a_read_only_volume_is_on_the_root_directory() {
    let env = Env::new();
    // `open_exclusive` holds the lock until the store drops. A second reader that asks for the lock is refused.
    let first = VolumeStore::open_exclusive(env.opts(true, true, 100)).await.unwrap();
    let e = VolumeStore::open_exclusive(env.opts(true, true, 100)).await.unwrap_err();
    assert_eq!(e.kind, OpenErrorKind::LockHeld, "{e}");
    assert!(e.message.contains(&env.root.display().to_string()), "the message names the path: {e}");
    // A tool that reads with `open` takes no lock, and a second `lock_root` of the same store does nothing.
    let tool = VolumeStore::open(env.opts(true, true, 100)).await.unwrap();
    assert_eq!(tool.load().await.unwrap().alerts.len(), 0);
    first.lock_root().unwrap();
    drop(tool);
    drop(first);
    assert!(VolumeStore::open_exclusive(env.opts(true, true, 100)).await.is_ok(), "the lock is free after the drop");
    // A writer holds `.hune/lock`: a second writer is refused, and `open_exclusive` of a writer is a plain open.
    let w = VolumeStore::open_exclusive(env.opts(false, true, 100)).await.unwrap();
    let e = VolumeStore::open_exclusive(env.opts(false, true, 100)).await.unwrap_err();
    assert_eq!(e.kind, OpenErrorKind::LockHeld);
    drop(w);
}

#[tokio::test]
async fn a_read_only_volume_beside_a_file_system_without_flock_gives_the_event() {
    let env = Env::new();
    env.faults.inject(FaultPoint::Flock, FaultAction::Errno(37));
    let s = VolumeStore::open_with_faults(env.opts(true, true, 100), env.faults.clone()).await.unwrap();
    s.lock_root().unwrap();
    let ev = s.drain_events();
    let root = env.root.display().to_string();
    assert!(ev.iter().any(|e| matches!(e, StoreEvent::LockUnsupported { errno: 37, path } if *path == root)), "{ev:?}");
}

#[tokio::test]
async fn with_the_alert_files_off_a_write_of_an_alert_is_refused() {
    let env = Env::new();
    let s = VolumeStore::open(env.opts(false, false, 100)).await.unwrap();
    s.create_folder(&fid("f"), &FolderTitle::parse("F").unwrap()).await.unwrap();
    assert!(!env.path(".history-alert").exists(), "the alert files off make no `.history-alert`");
    let a = alert("a1", "First");
    let r = s.create(&fid("f"), &a, VersionKind::Create, &meta(1)).await;
    assert!(matches!(r, Err(StoreError::Unavailable(_))), "{r:?}");
    let r = s.delete(DocKind::Alert, &uid("a1"), a.etag(), &fid("f"), &meta(2)).await;
    assert!(matches!(r, Err(StoreError::Unavailable(_))), "{r:?}");
    assert_eq!(s.history(DocKind::Alert, &uid("a1"), None, 10).await, Err(StoreError::NotFound));
    assert_eq!(s.version(DocKind::Alert, &uid("a1"), 1).await, Err(StoreError::VersionNotFound));
    // A dashboard is written as before.
    s.create(&fid("f"), &dashboard("d1"), VersionKind::Create, &meta(3)).await.unwrap();
    assert!(!env.path("f/a1.alert.json").exists());
}

#[tokio::test]
async fn the_first_alert_write_makes_the_alert_history_directory() {
    let env = Env::new();
    let s = env.writer(100).await;
    // A volume with no alert has the layout of a volume of dashboards.
    assert!(env.path(".history").is_dir() && !env.path(".history-alert").exists());
    s.create(&fid("f"), &alert("a1", "First"), VersionKind::Create, &meta(1)).await.unwrap();
    assert!(env.path(".history-alert/a1").is_dir());
    drop(s);
    // The directory must be a directory when the alert files are on (22.10).
    std::fs::remove_dir_all(env.path(".history-alert")).unwrap();
    std::fs::write(env.path(".history-alert"), b"x").unwrap();
    let e = VolumeStore::open(env.opts(false, true, 100)).await.unwrap_err();
    assert_eq!(e.kind, OpenErrorKind::ReservedNotDirectory, "{e}");
    // With the alert files off, the file is ignored with no error.
    assert!(VolumeStore::open(env.opts(false, false, 100)).await.is_ok());
}

#[tokio::test]
async fn a_write_that_stops_after_its_version_rolls_forward_for_an_alert() {
    let env = Env::new();
    let s = env.writer(100).await;
    let (f, k) = (fid("f"), uid("a1"));
    let a = alert("a1", "First");
    s.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
    let a2 = alert("a1", "Second");
    // The version is durable, the effect is not: the file does not change.
    env.faults.inject(FaultPoint::HistoryWritten, FaultAction::Errno(5));
    let r = s.save(&a2, a.etag(), &f, VersionKind::Save, &meta(2)).await;
    assert!(matches!(r, Err(StoreError::Unavailable(_))), "{r:?}");
    assert_eq!(std::fs::read(env.path("f/a1.alert.json")).unwrap(), a.bytes());
    assert_eq!(files(&env.path(".history-alert/a1")), ["1.alert.json", "1.meta.json", "2.alert.json", "2.meta.json"]);
    // The same request with the same save id rolls the effect forward, once.
    let w = s.save(&a2, a.etag(), &f, VersionKind::Save, &meta(2)).await.unwrap();
    assert_eq!((w.version, w.outcome), (2, Outcome::Written));
    assert_eq!(std::fs::read(env.path("f/a1.alert.json")).unwrap(), a2.bytes());
    let again = s.save(&a2, a.etag(), &f, VersionKind::Save, &meta(2)).await.unwrap();
    assert_eq!((again.version, again.outcome), (2, Outcome::Replayed));
    // A save with the stale etag and a new save id gives a conflict and leaves no version that waits.
    let r = s.save(&alert("a1", "Third"), a.etag(), &f, VersionKind::Save, &meta(3)).await;
    assert!(matches!(r, Err(StoreError::Conflict(_))), "{r:?}");
    assert_eq!(s.get(DocKind::Alert, &k).await.unwrap().version, 2);
}

#[tokio::test]
async fn the_start_cleans_the_alert_history() {
    let env = Env::new();
    let s = env.writer(100).await;
    let f = fid("f");
    let a = alert("a1", "First");
    s.create(&f, &a, VersionKind::Create, &meta(1)).await.unwrap();
    drop(s);
    // A version file with no metadata file, and a temporary file: the leftovers of a write that stopped.
    let dir = env.path(".history-alert/a1");
    std::fs::write(dir.join("2.alert.json"), a.bytes()).unwrap();
    std::fs::write(dir.join(".3.meta.json.tmp-0123456789abcdef"), b"x").unwrap();
    let s = VolumeStore::open(env.opts(false, true, 100)).await.unwrap();
    assert_eq!(files(&dir), ["1.alert.json", "1.meta.json"]);
    // With the alert files off, the start leaves `.history-alert` as it is.
    drop(s);
    std::fs::write(dir.join("2.alert.json"), a.bytes()).unwrap();
    let _s = VolumeStore::open(env.opts(false, false, 100)).await.unwrap();
    assert!(dir.join("2.alert.json").exists());
}

#[tokio::test]
async fn an_alert_needs_a_valid_folder() {
    let env = Env::new();
    let s = env.writer(100).await;
    let a = alert("a1", "First");
    assert_eq!(s.create(&fid("nope"), &a, VersionKind::Create, &meta(1)).await, Err(StoreError::FolderNotFound));
    // A folder without a folder file is not valid: the write is refused and nothing is made.
    std::fs::create_dir(env.path("broken")).unwrap();
    assert_eq!(s.create(&fid("broken"), &a, VersionKind::Create, &meta(2)).await, Err(StoreError::FolderNotFound));
    assert!(!env.path("broken/a1.alert.json").exists() && !env.path(".history-alert/a1").exists());
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The common tests that need two backends: SC-44 and SC-47 (5.34), and the tools with alerts (AL-T16, AL-T17). Each
//! function takes two factories and a scratch directory. The tests call it in both directions, for example
//! volume to PostgreSQL and PostgreSQL to volume.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::alerts::{akey, alert, alert_with};
use super::{Backend, Fixture, Hooks, doc, fid, meta, uid};
use crate::copy::{TransferError, copy_store, export_to_dir, import_from_dir};
use crate::store::Store;
use crate::types::{Etag, FolderId, FolderTitle, StoreError, Subject, VersionKind};

/// Fills an empty store with the cases that 5.34 names for SC-44. The store gets three folders
/// (one is empty), saves, a move, a delete (a tombstone) and a restore of a deleted dashboard.
/// It also gets a restore of a version and an outside change. Two dashboards have no folder: one has two
/// versions, and one has a tombstone. At last, an invalid outside file
/// is replaced by a save: this gives an `external` version without bytes.
pub async fn populate(fx: &Fixture) {
    let s = &fx.store;
    for (id, title) in [("f", "Folder f"), ("g", "Folder g"), ("h", "Folder h")] {
        s.create_folder(&fid(id), &FolderTitle::parse(title).expect("title")).await.expect("create folder");
    }
    let f = fid("f");
    // d1: three versions.
    let d1 = doc("d1", "First");
    s.create(&f, &d1, VersionKind::Create, &meta(1)).await.expect("create d1");
    let d1b = doc("d1", "Second");
    s.save(&d1b, d1.etag(), &f, VersionKind::Save, &meta(2)).await.expect("save d1");
    let d1c = doc("d1", "Third");
    s.save(&d1c, d1b.etag(), &f, VersionKind::Save, &meta(3)).await.expect("save d1");
    // d2: a move.
    let d2 = doc("d2", "Moved");
    s.create(&f, &d2, VersionKind::Create, &meta(4)).await.expect("create d2");
    s.move_to(&uid("d2"), &fid("g"), d2.etag(), &f, &meta(5)).await.expect("move d2");
    // d3: a tombstone.
    let d3 = doc("d3", "Deleted");
    s.create(&f, &d3, VersionKind::Create, &meta(6)).await.expect("create d3");
    s.delete(&uid("d3"), d3.etag(), &f, &meta(7)).await.expect("delete d3");
    // d4: an outside change.
    let d4 = doc("d4", "Before");
    s.create(&f, &d4, VersionKind::Create, &meta(8)).await.expect("create d4");
    let outside = doc("d4", "Outside");
    fx.hooks.outside_write(&f, &uid("d4"), outside.bytes()).await;
    // d5: an invalid outside file, then a save.
    let d5 = doc("d5", "Fifth");
    s.create(&f, &d5, VersionKind::Create, &meta(9)).await.expect("create d5");
    let garbage = b"{ this is not a dashboard";
    fx.hooks.outside_write(&f, &uid("d5"), garbage).await;
    let d5b = doc("d5", "Fifth again");
    s.save(&d5b, &Etag::of(garbage), &f, VersionKind::Save, &meta(10)).await.expect("save d5");
    // d6: a restore of a deleted dashboard.
    let d6 = doc("d6", "Sixth");
    s.create(&f, &d6, VersionKind::Create, &meta(20)).await.expect("create d6");
    s.delete(&uid("d6"), d6.etag(), &f, &meta(21)).await.expect("delete d6");
    s.restore(&uid("d6"), 1, None, None, &meta(22)).await.expect("restore d6");
    // d7: a restore of a version of a dashboard that exists.
    let d7 = doc("d7", "Seventh");
    s.create(&f, &d7, VersionKind::Create, &meta(30)).await.expect("create d7");
    let d7b = doc("d7", "Seventh again");
    s.save(&d7b, d7.etag(), &f, VersionKind::Save, &meta(31)).await.expect("save d7");
    s.restore(&uid("d7"), 1, Some(d7b.etag()), Some(&f), &meta(32)).await.expect("restore d7");
    // d8: a dashboard without a folder, with two versions. d9: one without a folder, and deleted.
    let root = FolderId::root();
    let d8 = doc("d8", "Rooted");
    s.create(&root, &d8, VersionKind::Create, &meta(40)).await.expect("create d8");
    let d8b = doc("d8", "Rooted again");
    s.save(&d8b, d8.etag(), &root, VersionKind::Save, &meta(41)).await.expect("save d8");
    let d9 = doc("d9", "Rooted and deleted");
    s.create(&root, &d9, VersionKind::Create, &meta(42)).await.expect("create d9");
    s.delete(&uid("d9"), d9.etag(), &root, &meta(43)).await.expect("delete d9");
}

/// The files of a directory tree: the relative path of each file and its bytes, and each directory.
fn tree(root: &Path) -> (BTreeMap<PathBuf, Vec<u8>>, Vec<PathBuf>) {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>, dirs: &mut Vec<PathBuf>) {
        let mut names: Vec<_> = std::fs::read_dir(dir).expect("read dir").map(|e| e.expect("entry").path()).collect();
        names.sort();
        for p in names {
            let rel = p.strip_prefix(root).expect("prefix").to_owned();
            if p.is_dir() {
                dirs.push(rel);
                walk(root, &p, files, dirs);
            } else {
                files.insert(rel, std::fs::read(&p).expect("read file"));
            }
        }
    }
    let (mut files, mut dirs) = (BTreeMap::new(), Vec::new());
    walk(root, root, &mut files, &mut dirs);
    (files, dirs)
}

/// Asserts that two directories hold the same directories and the same files with the same bytes.
pub fn assert_dirs_equal(a: &Path, b: &Path, id: &str) {
    let ((fa, da), (fb, db)) = (tree(a), tree(b));
    assert_eq!(da, db, "{id}: the directories differ");
    assert_eq!(fa.keys().collect::<Vec<_>>(), fb.keys().collect::<Vec<_>>(), "{id}: the files differ");
    for (p, bytes) in &fa {
        assert!(bytes == &fb[p], "{id}: the bytes of {} differ", p.display());
    }
    assert!(!fa.is_empty(), "{id}: the export is empty");
}

/// SC-44: export of a store of backend `a`, import into an empty store of backend `b`, export again.
/// The two directories are byte-equal.
pub async fn sc_44(a: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = a.new_store(100).await;
    populate(&src).await;
    let one = scratch.join("one");
    export_to_dir(&src.store, &one).await.expect("SC-44 first export");
    let dst = b.new_store(100).await;
    import_from_dir(&one, &dst.store).await.expect("SC-44 import");
    let two = scratch.join("two");
    export_to_dir(&dst.store, &two).await.expect("SC-44 second export");
    assert_dirs_equal(&one, &two, "SC-44");
}

/// SC-47: `copy_store` from backend `a` to backend `b` and back into a new store of backend `a`.
/// The files are byte-equal, and `copy_store` itself compares the folders, the versions and the
/// current documents.
pub async fn sc_47(a: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = a.new_store(100).await;
    populate(&src).await;
    let mid = b.new_store(100).await;
    let r1 = copy_store(&src.store, &mid.store).await.expect("SC-47 copy there");
    let back = a.new_store(100).await;
    let r2 = copy_store(&mid.store, &back.store).await.expect("SC-47 copy back");
    assert_eq!(r1, r2, "SC-47: the counts differ");
    let (one, two) = (scratch.join("src"), scratch.join("back"));
    export_to_dir(&src.store, &one).await.expect("SC-47 export of the source");
    export_to_dir(&back.store, &two).await.expect("SC-47 export of the copy");
    assert_dirs_equal(&one, &two, "SC-47");
    // The etags of each current document agree on the three stores.
    for u in ["d1", "d2", "d4", "d5", "d6", "d7", "d8"] {
        let (x, y, z) = (
            src.store.get(&uid(u)).await.expect("get"),
            mid.store.get(&uid(u)).await.expect("get"),
            back.store.get(&uid(u)).await.expect("get"),
        );
        assert_eq!((x.etag, x.folder.clone()), (y.etag, y.folder.clone()), "SC-47 {u}");
        assert_eq!((y.etag, y.folder), (z.etag, z.folder), "SC-47 {u}");
    }
}

/// Fills an empty store that writes alerts with the alerts of AL-T16 and AL-T17, beside the dashboards of
/// [`populate`]: an alert with saves, a disable and an enable; an alert that moves; a deleted alert; a deleted and
/// restored alert; and an alert and a dashboard with one uid (22.9).
pub async fn populate_alerts(fx: &Fixture) {
    populate(fx).await;
    let s = &fx.store;
    let (f, g) = (fid("f"), fid("g"));
    // a1: create, save, disable, enable.
    let a1 = alert("a1", "First alert");
    s.create(&f, &a1, VersionKind::Create, &meta(100)).await.expect("create a1");
    let a1b = alert("a1", "First alert again");
    s.save(&a1b, a1.etag(), &f, VersionKind::Save, &meta(101)).await.expect("save a1");
    let off = alert_with("a1", "First alert again", false);
    s.save(&off, a1b.etag(), &f, VersionKind::Disable, &meta(102)).await.expect("disable a1");
    s.save(&a1b, off.etag(), &f, VersionKind::Enable, &meta(103)).await.expect("enable a1");
    // a2: a move.
    let a2 = alert("a2", "Moved alert");
    s.create(&f, &a2, VersionKind::Create, &meta(104)).await.expect("create a2");
    s.move_to(&akey("a2"), &g, a2.etag(), &f, &meta(105)).await.expect("move a2");
    // a3: a tombstone.
    let a3 = alert("a3", "Deleted alert");
    s.create(&f, &a3, VersionKind::Create, &meta(106)).await.expect("create a3");
    s.delete(&akey("a3"), a3.etag(), &f, &meta(107)).await.expect("delete a3");
    // a4: a restore of a deleted alert.
    let a4 = alert("a4", "Restored alert");
    s.create(&g, &a4, VersionKind::Create, &meta(108)).await.expect("create a4");
    s.delete(&akey("a4"), a4.etag(), &g, &meta(109)).await.expect("delete a4");
    s.restore(&akey("a4"), 1, None, None, &meta(110)).await.expect("restore a4");
    // d1 is also an alert uid: the two name spaces (22.9).
    let d1 = alert("d1", "An alert with the uid of a dashboard");
    s.create(&g, &d1, VersionKind::Create, &meta(111)).await.expect("create the alert d1");
}

/// AL-T16 and AL-T17: `hune export` of a store with alerts writes `<folder>/<uid>.alert.json` and `.history-alert/`
/// (22.20 item 1). `hune import` into an empty store of backend `b` and a second export give byte-equal directories.
/// The counts include the alerts and their versions, and the import carries no state (22.20 item 11).
pub async fn al_t16_export_and_import(a: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = a.new_store(100).await;
    populate_alerts(&src).await;
    let one = scratch.join("one");
    let r1 = export_to_dir(&src.store, &one).await.expect("AL-T16 export");
    assert_eq!((r1.alerts, r1.alert_versions), (5, 12), "AL-T16 export counts");
    for file in [
        "f/a1.alert.json",
        "g/a2.alert.json",
        "g/a4.alert.json",
        "g/d1.alert.json",
        ".history-alert/a1/4.alert.json",
        ".history-alert/a1/4.meta.json",
        ".history-alert/a3/2.meta.json",
        ".history-alert/a3/1.alert.json",
    ] {
        assert!(one.join(file).is_file(), "AL-T16: the export writes {file}");
    }
    assert!(!one.join(".history-alert/a3/2.alert.json").exists(), "AL-T16: a delete version has no bytes");
    assert!(!one.join("f/a3.alert.json").exists(), "AL-T16: a deleted alert has no current file");
    let meta = std::fs::read_to_string(one.join(".history-alert/a1/3.meta.json")).expect("meta");
    assert!(meta.contains("\"kind\": \"disable\"") && meta.contains("\"folder\": \"f\""), "AL-T16: {meta}");
    let dst = b.new_store(100).await;
    let r2 = import_from_dir(&one, &dst.store).await.expect("AL-T16 import");
    assert_eq!(r1, r2, "AL-T16: the import counts equal the export counts");
    let two = scratch.join("two");
    export_to_dir(&dst.store, &two).await.expect("AL-T16 second export");
    assert_dirs_equal(&one, &two, "AL-T17");
    if let Hooks::Postgres(h) = &dst.hooks {
        let cur = dst.store.get(&akey("a1")).await.expect("get");
        assert_eq!((cur.version, cur.saved_by.as_str()), (4, "alice"), "AL-T16: the head version");
        assert_no_state(h).await;
    }
}

/// AL-T17: after an import, the state tables are empty (22.20 item 11).
async fn assert_no_state(h: &super::pg::PgHooks) {
    let admin = h.admin().await;
    for t in [
        "hune_alert_runs",
        "hune_alert_run_log",
        "hune_alert_series",
        "hune_alert_values",
        "hune_alert_incidents",
        "hune_alert_members",
        "hune_alert_incident_channels",
        "hune_alert_outbox",
        "hune_alert_transitions",
        "hune_alert_silences",
        "hune_alert_channel_targets",
    ] {
        let n: i64 =
            admin.client.query_one(&format!("SELECT count(*) FROM public.{t}"), &[]).await.expect("count").get(0);
        assert_eq!(n, 0, "AL-T17: {t} is empty after the import");
    }
}

/// AL-T16: `copy_store` from backend `a` to backend `b` and back carries the alerts and their versions. The exports
/// of the source and of the copy back are byte-equal.
pub async fn al_t16_copy_store(a: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = a.new_store(100).await;
    populate_alerts(&src).await;
    let mid = b.new_store(100).await;
    let r1 = copy_store(&src.store, &mid.store).await.expect("AL-T16 copy there");
    assert_eq!((r1.alerts, r1.alert_versions), (5, 12), "AL-T16 copy counts");
    let back = a.new_store(100).await;
    let r2 = copy_store(&mid.store, &back.store).await.expect("AL-T16 copy back");
    assert_eq!(r1, r2, "AL-T16: the counts differ");
    let (one, two) = (scratch.join("src"), scratch.join("back"));
    export_to_dir(&src.store, &one).await.expect("export of the source");
    export_to_dir(&back.store, &two).await.expect("export of the copy");
    assert_dirs_equal(&one, &two, "AL-T16 copy-store");
    for u in ["a1", "a2", "a4", "d1"] {
        let (x, y) = (src.store.get(&akey(u)).await.expect("get"), mid.store.get(&akey(u)).await.expect("get"));
        assert_eq!((x.etag, x.folder), (y.etag, y.folder), "AL-T16 {u}");
    }
}

/// AL-T16 and 22.20 item 6: an alert of a volume with no version comes into the target as version 1 of the kind
/// `create`, with `saved_by` equal to `-` and the message `import`. The verification of the copy accepts it.
pub async fn al_t16_a_volume_alert_with_no_version(vol: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = vol.new_store(100).await;
    let Hooks::Volume(h) = &src.hooks else { panic!("AL-T16 needs a volume source") };
    src.store.create_folder(&fid("f"), &FolderTitle::parse("Folder f").expect("title")).await.expect("folder");
    let a = alert("bare", "A file from git");
    h.write_alert(&fid("f"), &uid("bare"), a.bytes()).expect("write the alert file");
    let dir = scratch.join("bare");
    export_to_dir(&src.store, &dir).await.expect("export of the volume");
    assert!(!dir.join(".history-alert").exists(), "AL-T16: a volume alert has no version");
    let dst = b.new_store(100).await;
    let r = import_from_dir(&dir, &dst.store).await.expect("AL-T16 import of a volume alert");
    assert_eq!((r.alerts, r.alert_versions), (1, 1), "AL-T16 counts");
    let h = dst.store.history(&akey("bare"), None, 10).await.expect("history");
    assert_eq!(h.len(), 1, "AL-T16 history");
    let v = &h[0];
    assert_eq!((v.version, v.kind, v.saved_by.as_str()), (1, VersionKind::Create, Subject::ANONYMOUS), "22.20 item 6");
    assert_eq!((v.message.as_str(), v.etag, v.folder.clone()), ("import", Some(*a.etag()), fid("f")), "22.20 item 6");
    let cur = dst.store.get(&akey("bare")).await.expect("get");
    assert_eq!((cur.version, cur.bytes.as_slice(), cur.saved_by.as_str()), (1, a.bytes(), "-"), "22.20 item 6");
}

/// AL-T16 and 22.20 item 4: the import refuses a target with a row in a state table, and writes nothing.
pub async fn al_t16_import_refuses_state_rows(a: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = a.new_store(100).await;
    populate_alerts(&src).await;
    let dir = scratch.join("state");
    export_to_dir(&src.store, &dir).await.expect("export");
    let dst = b.new_store(100).await;
    let Hooks::Postgres(h) = &dst.hooks else { panic!("AL-T16 needs a PostgreSQL target") };
    h.admin()
        .await
        .client
        .batch_execute(
            "INSERT INTO public.hune_alert_silences (id, uid, starts_at, ends_at, note, created_by, created_at) \
             VALUES ('00000000-0000-7000-8000-000000000001', 'a1', now(), now() + interval '1 hour', 'n', 'alice', now())",
        )
        .await
        .expect("a state row");
    let e = import_from_dir(&dir, &dst.store).await.expect_err("AL-T16: a target with state is not empty");
    assert!(matches!(e, TransferError::Store(StoreError::NotEmpty)), "AL-T16: {e}");
    assert!(dst.store.load().await.expect("load").folders.is_empty(), "AL-T16: nothing written");
}

/// AL-T16 and 22.20 item 3: the import runs the class S checks on each alert version. A version that fails them stops
/// the import before any write.
pub async fn al_t16_import_checks_each_alert_version(a: &impl Backend, b: &impl Backend, scratch: &Path) {
    let src = a.new_store(100).await;
    populate_alerts(&src).await;
    let dir = scratch.join("badversion");
    export_to_dir(&src.store, &dir).await.expect("export");
    // Version 2 of a1 gets bytes that fail a class S check, with a metadata file that matches them.
    let bad = super::alerts::alert_text("a1", "Bad", true).replacen("\"every\": \"1m\"", "\"every\": \"0s\"", 1);
    let m = crate::types::VersionMeta {
        uid: uid("a1"),
        version: 2,
        kind: VersionKind::Save,
        folder: fid("f"),
        etag: Some(Etag::of(bad.as_bytes())),
        saved_at: meta(101).saved_at,
        saved_by: Subject::parse("alice").expect("subject"),
        message: crate::types::Message::default(),
        save_id: None,
        size: None,
    };
    let layout = crate::volume::testing::VolumeHooks::new(&dir, crate::volume::Faults::new());
    layout.inject_alert_version(&m, Some(bad.as_bytes())).expect("write the bad version");
    let dst = b.new_store(100).await;
    let e = import_from_dir(&dir, &dst.store).await.expect_err("AL-T16: an invalid alert version");
    assert!(
        matches!(&e, TransferError::InvalidSource(p) if p.iter().any(|p| p.place.contains("a1/2.meta.json"))),
        "{e}"
    );
    assert!(dst.store.load().await.expect("load").folders.is_empty(), "AL-T16: nothing written");
}

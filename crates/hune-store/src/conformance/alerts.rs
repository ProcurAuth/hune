// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tests of the alert kind of the store (22.14, 32.8). The common tests of 5.34 for an alert (AL-T07, AL-T08,
//! AL-T10) run on both backends, PostgreSQL and the volume with the alert files on (0.10.0). The tests of AL-T09 are
//! for the volume. Each function is one test and gets a new empty store from the backend. A failed check panics
//! with the id of the case.

use std::sync::Arc;

use super::{Backend, Fixture, Hooks, fid, meta, meta_no_sid, uid};
use crate::catalog::Catalog;
use crate::store::{AnyStore, Store, StoreEvent};
use crate::types::{
    CanonicalAlert, CatalogEntry, DocKey, DocKind, Etag, FolderId, FolderTitle, MAX_ALERTS, Outcome, Saved,
    StoreDocument, StoreError, Subject, VersionKind, VersionMeta,
};

/// The fixture of 22.23: the alert `api-errors`.
pub const API_ERRORS_JSON: &str = include_str!("../../../../tests/fixtures/alerts/api-errors.alert.json");

/// The text of the fixture alert with another uid, another title and the member `enabled`.
pub fn alert_text(uid: &str, title: &str, enabled: bool) -> String {
    let t = API_ERRORS_JSON
        .replacen("  \"uid\": \"api-errors\",", &format!("  \"uid\": \"{uid}\","), 1)
        .replacen("  \"title\": \"API error rate while the API answers\",", &format!("  \"title\": \"{title}\","), 1)
        .replacen("  \"enabled\": true,", &format!("  \"enabled\": {enabled},"), 1);
    assert!(t.contains(&format!("\"uid\": \"{uid}\"")), "the fixture has no uid line");
    t
}

/// A valid alert built from the fixture: the class S checks of 22.5 make it.
pub fn alert(uid: &str, title: &str) -> CanonicalAlert {
    alert_with(uid, title, true)
}

/// A valid alert with the member `enabled`.
pub fn alert_with(uid: &str, title: &str, enabled: bool) -> CanonicalAlert {
    let (a, format) = CanonicalAlert::read_stored(alert_text(uid, title, enabled).as_bytes(), None)
        .unwrap_or_else(|e| panic!("the fixture alert is valid: {e:?}"));
    assert_eq!(format, 1);
    a
}

/// The key of an alert.
pub fn akey(s: &str) -> DocKey {
    DocKey::alert(uid(s))
}

fn title(s: &str) -> FolderTitle {
    FolderTitle::parse(s).expect("test title")
}

async fn mkfolder(s: &AnyStore, id: &str) {
    s.create_folder(&fid(id), &title(&format!("Folder {id}"))).await.expect("create folder");
}

async fn put(s: &AnyStore, folder: &str, a: &CanonicalAlert, n: u64) -> Saved {
    s.create(&fid(folder), a, VersionKind::Create, &meta(n)).await.expect("create the alert")
}

async fn versions(s: &AnyStore, u: &str) -> Vec<VersionMeta> {
    s.history(&akey(u), None, 100).await.expect("history")
}

async fn kinds(s: &AnyStore, u: &str) -> Vec<VersionKind> {
    versions(s, u).await.iter().rev().map(|v| v.kind).collect()
}

/// A store with the folder `f` and the alert `a1` created at version 1.
async fn one_alert(b: &impl Backend, keep: u32) -> (Fixture, CanonicalAlert) {
    let fx = b.new_store(keep).await;
    mkfolder(&fx.store, "f").await;
    let a = alert("a1", "First");
    put(&fx.store, "f", &a, 1).await;
    (fx, a)
}

/// AL-T07, the worked example of 22.23 item 3: the store keeps the bytes of the fixture, and the etag is their SHA-256.
pub async fn al_t07_the_worked_example(b: &impl Backend) {
    let fx = b.new_store(100).await;
    mkfolder(&fx.store, "api").await;
    let (a, _) = CanonicalAlert::read_stored(API_ERRORS_JSON.as_bytes(), None).expect("the fixture is valid");
    assert_eq!(a.bytes(), API_ERRORS_JSON.as_bytes(), "AL-T07: the fixture is canonical");
    let s = fx.store.create(&fid("api"), &a, VersionKind::Create, &meta(1)).await.expect("AL-T07 create");
    assert_eq!((s.version, s.outcome, s.etag), (1, Outcome::Written, Some(Etag::of(API_ERRORS_JSON.as_bytes()))));
    let cur = fx.store.get(&akey("api-errors")).await.expect("AL-T07 get");
    assert_eq!(cur.bytes.as_slice(), API_ERRORS_JSON.as_bytes(), "AL-T07: get gives the same bytes");
    assert_eq!(cur.etag, Etag::of(API_ERRORS_JSON.as_bytes()), "AL-T07: the same etag");
    assert_eq!((cur.format, cur.folder.clone()), (1, fid("api")), "AL-T07");
    // A dashboard of the same uid is another document: the alert is not a dashboard (22.9).
    assert_eq!(fx.store.get(&uid("api-errors")).await, Err(StoreError::NotFound), "AL-T07: two name spaces");
}

/// AL-T07: create, save with the etag, the version kinds `enable` and `disable`, a conflict and an unchanged save.
pub async fn al_t07_create_and_save(b: &impl Backend) {
    let (fx, a) = one_alert(b, 100).await;
    let s = &fx.store;
    let cur = s.get(&akey("a1")).await.expect("get");
    assert_eq!((cur.version, cur.bytes.as_slice(), cur.etag), (1, a.bytes(), *a.etag()), "AL-T07 create");
    let a2 = alert("a1", "Second");
    let saved = s.save(&a2, a.etag(), &fid("f"), VersionKind::Save, &meta(2)).await.expect("save");
    assert_eq!((saved.version, saved.outcome, saved.etag), (2, Outcome::Written, Some(*a2.etag())), "AL-T07 save");
    // The control route saves with the kinds `disable` and `enable` (22.18).
    let off = alert_with("a1", "Second", false);
    assert_eq!(off.bytes().len(), a2.bytes().len() + 1, "22.23: a change of `enabled` to false adds one byte");
    let d = s.save(&off, a2.etag(), &fid("f"), VersionKind::Disable, &meta(3)).await.expect("disable");
    assert_eq!(d.version, 3, "AL-T07 disable");
    let on = s.save(&a2, off.etag(), &fid("f"), VersionKind::Enable, &meta(4)).await.expect("enable");
    assert_eq!(on.version, 4, "AL-T07 enable");
    // A control that sets the value that the alert has changes no byte (22.18 item 5).
    let same = s.save(&a2, a2.etag(), &fid("f"), VersionKind::Enable, &meta(5)).await.expect("unchanged");
    assert_eq!((same.outcome, same.version), (Outcome::Unchanged, 4), "AL-T07 unchanged");
    // An old etag gives Conflict with the current etag, and the alert does not change.
    match s.save(&alert("a1", "Third"), a.etag(), &fid("f"), VersionKind::Save, &meta(6)).await {
        Err(StoreError::Conflict(c)) => assert_eq!((c.etag, c.version), (*a2.etag(), 4), "AL-T07 conflict"),
        other => panic!("AL-T07: expected Conflict, found {other:?}"),
    }
    assert_eq!(
        kinds(s, "a1").await,
        vec![VersionKind::Create, VersionKind::Save, VersionKind::Disable, VersionKind::Enable],
        "AL-T07 kinds"
    );
    let h = versions(s, "a1").await;
    assert_eq!((h[0].saved_by.as_str(), h[0].message.as_str()), ("alice", "write 4"), "AL-T07 metadata");
    // A save of an alert that the store does not hold.
    let e = s.save(&alert("nope", "X"), a.etag(), &fid("f"), VersionKind::Save, &meta(7)).await;
    assert_eq!(e, Err(StoreError::NotFound), "AL-T07 save of an absent alert");
}

/// AL-T07: a create of a uid that exists, in a folder that does not exist, and at the root (22.17).
pub async fn al_t07_create_refusals(b: &impl Backend) {
    let (fx, a) = one_alert(b, 100).await;
    let s = &fx.store;
    mkfolder(s, "g").await;
    for f in ["f", "g"] {
        let e = s.create(&fid(f), &a, VersionKind::Create, &meta(2)).await.unwrap_err();
        assert_eq!(e, StoreError::Exists { folder: Some(fid("f")) }, "AL-T07 exists in {f}");
    }
    let b2 = alert("a2", "Two");
    assert_eq!(s.create(&fid("nope"), &b2, VersionKind::Create, &meta(3)).await, Err(StoreError::FolderNotFound));
    assert_eq!(
        s.create(&FolderId::root(), &b2, VersionKind::Create, &meta(4)).await,
        Err(StoreError::FolderNotFound),
        "AL-T07: an alert needs a folder (22.17)"
    );
    assert_eq!(s.history(&akey("a2"), None, 10).await, Err(StoreError::NotFound), "AL-T07: nothing written");
    // A deleted uid is not free: only a restore brings it back (22.9 item 4).
    s.delete(&akey("a1"), a.etag(), &fid("f"), &meta(5)).await.expect("delete");
    let e = s.create(&fid("f"), &a, VersionKind::Create, &meta(6)).await.unwrap_err();
    assert!(matches!(e, StoreError::Exists { .. }), "AL-T07: a deleted uid: {e:?}");
}

/// AL-T07: move, delete and restore, with the seven version kinds of 22.15.
pub async fn al_t07_move_delete_restore(b: &impl Backend) {
    let (fx, a) = one_alert(b, 100).await;
    let s = &fx.store;
    mkfolder(s, "g").await;
    let k = akey("a1");
    // Move: the same etag, a version `move` with the target folder.
    let m = s.move_to(&k, &fid("g"), a.etag(), &fid("f"), &meta(2)).await.expect("move");
    assert_eq!((m.version, m.etag, m.folder.clone()), (2, Some(*a.etag()), fid("g")), "AL-T07 move");
    assert_eq!(s.get(&k).await.unwrap().folder, fid("g"), "AL-T07 move");
    let same = s.move_to(&k, &fid("g"), a.etag(), &fid("g"), &meta(3)).await.expect("same folder");
    assert_eq!(same.outcome, Outcome::Unchanged, "AL-T07 move to the same folder");
    assert_eq!(s.move_to(&k, &fid("nope"), a.etag(), &fid("g"), &meta(4)).await, Err(StoreError::FolderNotFound));
    assert_eq!(
        s.move_to(&k, &FolderId::root(), a.etag(), &fid("g"), &meta(5)).await,
        Err(StoreError::FolderNotFound),
        "AL-T07: an alert cannot move to the root (22.17)"
    );
    // A move with the current etag and another expected folder.
    assert!(matches!(s.move_to(&k, &fid("f"), a.etag(), &fid("f"), &meta(6)).await, Err(StoreError::Conflict(_))));
    // Save, then restore version 1 of the alert that exists.
    let a2 = alert("a1", "Second");
    s.save(&a2, a.etag(), &fid("g"), VersionKind::Save, &meta(7)).await.expect("save");
    let r = s.restore(&k, 1, Some(a2.etag()), Some(&fid("g")), &meta(8)).await.expect("restore");
    assert_eq!((r.version, r.etag), (4, Some(*a.etag())), "AL-T07 restore of an alert that exists");
    // Delete: a tombstone without bytes and etag.
    let d = s.delete(&k, a.etag(), &fid("g"), &meta(9)).await.expect("delete");
    assert_eq!((d.version, d.etag), (5, None), "AL-T07 delete");
    assert_eq!(s.get(&k).await, Err(StoreError::NotFound), "AL-T07 delete");
    let tomb = s.version(&k, 5).await.expect("the tombstone");
    assert_eq!((tomb.meta.kind, tomb.meta.etag, tomb.bytes), (VersionKind::Delete, None, None), "AL-T07 tombstone");
    assert_eq!(tomb.meta.folder, fid("g"), "22.13 item 3: a delete version keeps the last folder");
    assert_eq!(s.restore(&k, 5, None, None, &meta(10)).await, Err(StoreError::NotRestorable), "AL-T07");
    // Restore of the deleted alert: back in the folder of the version, as head plus 1.
    let back = s.restore(&k, 2, None, None, &meta(11)).await.expect("restore of a deleted alert");
    assert_eq!((back.version, back.folder.clone(), back.etag), (6, fid("g"), Some(*a.etag())), "AL-T07");
    let enable = alert_with("a1", "First", false);
    s.save(&enable, a.etag(), &fid("g"), VersionKind::Disable, &meta(12)).await.expect("disable");
    s.save(&a, enable.etag(), &fid("g"), VersionKind::Enable, &meta(13)).await.expect("enable");
    let mut seen: Vec<&str> = kinds(s, "a1").await.iter().map(VersionKind::as_str).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, ["create", "delete", "disable", "enable", "move", "restore", "save"], "AL-T07: seven kinds");
}

/// AL-T07: the save ids of 5.5 rules 3 and 4 for an alert.
pub async fn al_t07_save_ids(b: &impl Backend) {
    let (fx, a) = one_alert(b, 100).await;
    let s = &fx.store;
    let second = put(s, "f", &a, 1).await;
    assert_eq!(second.outcome, Outcome::Replayed, "AL-T07: a create sent again");
    let a2 = alert("a1", "Second");
    let w = s.save(&a2, a.etag(), &fid("f"), VersionKind::Save, &meta(2)).await.expect("save");
    let r = s.save(&a2, a.etag(), &fid("f"), VersionKind::Save, &meta(2)).await.expect("replay");
    assert_eq!((w.outcome, r.outcome, r.version), (Outcome::Written, Outcome::Replayed, 2), "AL-T07 replay");
    let other = s.save(&alert("a1", "Other"), a2.etag(), &fid("f"), VersionKind::Save, &meta(2)).await;
    assert_eq!(other, Err(StoreError::SaveIdReused), "AL-T07: the save id of another request");
    // The same bytes with the kind `disable` are another request (5.5 rule 4).
    let kind = s.save(&a2, a.etag(), &fid("f"), VersionKind::Disable, &meta(2)).await;
    assert_eq!(kind, Err(StoreError::SaveIdReused), "AL-T07: another kind");
    assert_eq!(versions(s, "a1").await.len(), 2, "AL-T07: nothing written");
}

/// AL-T07: 16 saves of one alert at the same time with one `if_match` give one version (5.5 rule 6).
pub async fn al_t07_concurrent_saves(b: &impl Backend) {
    let (fx, a) = one_alert(b, 100).await;
    let store = Arc::new(fx.store.clone());
    let mut tasks = Vec::new();
    for i in 0..16u64 {
        let (store, etag) = (store.clone(), *a.etag());
        tasks.push(tokio::spawn(async move {
            let next = alert("a1", &format!("Content {i}"));
            store.save(&next, &etag, &fid("f"), VersionKind::Save, &meta_no_sid(100 + i)).await
        }));
    }
    let (mut written, mut conflicts) = (0, 0);
    for t in tasks {
        match t.await.expect("task") {
            Ok(s) if s.outcome == Outcome::Written => written += 1,
            Err(StoreError::Conflict(_)) => conflicts += 1,
            other => panic!("AL-T07: {other:?}"),
        }
    }
    assert_eq!((written, conflicts), (1, 15), "AL-T07 concurrent saves");
}

/// AL-T07: a create above `MAX_ALERTS` gives `Full` (22.22). The dashboards do not count.
pub async fn al_t07_max_alerts(b: &impl Backend) {
    let fx = b.new_store(100).await;
    mkfolder(&fx.store, "f").await;
    let docs = (0..MAX_ALERTS).map(|i| {
        let u = format!("fill-{i}");
        (uid(&u), alert(&u, "Fill").bytes().to_vec())
    });
    fx.hooks.fill_alerts(&fid("f"), docs).await;
    let last = alert("one-more", "One more");
    assert_eq!(fx.store.create(&fid("f"), &last, VersionKind::Create, &meta(1)).await, Err(StoreError::Full));
    // A dashboard still has room: the count of P13 is for one kind.
    let d = super::doc("d1", "Dashboard");
    fx.store.create(&fid("f"), &d, VersionKind::Create, &meta(2)).await.expect("AL-T07: a dashboard has room");
}

/// AL-T07 and 5.30: a second store sees a create, a save, a move and a delete of an alert after one poll, and the
/// catalog holds the alerts apart from the dashboards.
pub async fn al_t07_poll_and_catalog(b: &impl Backend) {
    let fx = b.new_store(100).await;
    let s = &fx.store;
    mkfolder(s, "f").await;
    mkfolder(s, "g").await;
    let other = fx.hooks.second_store().await;
    let catalog = Catalog::load(&other).await.expect("load");
    assert!(catalog.alerts().is_empty());
    let a = alert("x", "Alert x");
    put(s, "f", &a, 1).await;
    let d = super::doc("x", "Dashboard x");
    s.create(&fid("f"), &d, VersionKind::Create, &meta(2)).await.expect("a dashboard with the same uid");
    let a2 = alert("x", "Alert x again");
    s.save(&a2, a.etag(), &fid("f"), VersionKind::Save, &meta(3)).await.expect("save");
    s.move_to(&akey("x"), &fid("g"), a2.etag(), &fid("f"), &meta(4)).await.expect("move");
    let r = catalog.poll(&other).await;
    assert!(r.outcome.is_ok(), "{r:?}");
    let entry = catalog.alert(&uid("x")).expect("AL-T07: the poll sees the alert");
    assert_eq!((entry.etag(), entry.folder()), (a2.etag(), &fid("g")), "AL-T07 poll");
    assert!(matches!(&*entry, CatalogEntry::Valid { doc, .. } if doc.title() == "Alert x again"));
    assert_eq!(catalog.get(&uid("x")).expect("the dashboard").etag(), d.etag(), "two name spaces");
    let st = catalog.stats();
    assert_eq!((st.dashboards, st.alerts), (1, 1), "AL-T07 stats");
    s.delete(&akey("x"), a2.etag(), &fid("g"), &meta(5)).await.expect("delete");
    catalog.poll(&other).await.outcome.expect("poll");
    assert!(catalog.alert(&uid("x")).is_none(), "AL-T07: the poll removes the deleted alert");
    assert!(catalog.get(&uid("x")).is_some(), "AL-T07: the dashboard stays");
    // An own write is visible at once (5.8 item 3).
    let a3 = alert("y", "Alert y");
    put(s, "f", &a3, 6).await;
    let own = Catalog::load(s).await.expect("load");
    let a4 = alert("y", "Alert y again");
    s.save(&a4, a3.etag(), &fid("f"), VersionKind::Save, &meta(7)).await.expect("save");
    assert!(own.refresh_alert(s, &uid("y")).await);
    assert_eq!(own.alert(&uid("y")).unwrap().etag(), a4.etag(), "AL-T07 refresh");
}

/// AL-T07 and SC-40: a stored alert that fails the class S checks is an invalid entry, and `get` gives `Invalid`
/// (22.5 item 6).
pub async fn al_t07_invalid_stored_alert(b: &impl Backend) {
    let (fx, a) = one_alert(b, 100).await;
    let bad = alert_text("a1", "First", true).replacen("\"every\": \"1m\"", "\"every\": \"0s\"", 1);
    fx.hooks.outside_write_alert(&fid("f"), &uid("a1"), bad.as_bytes()).await;
    let snap = fx.store.load().await.expect("load");
    assert_eq!(snap.alerts.len(), 1);
    assert!(matches!(&*snap.alerts[0], CatalogEntry::Invalid { errors, .. } if !errors.is_empty()), "AL-T07");
    assert!(matches!(fx.store.get(&akey("a1")).await, Err(StoreError::Invalid(_))), "AL-T07 get");
    // The move of an invalid alert gives Invalid (5.4 item 7).
    fx.store.create_folder(&fid("g"), &title("G")).await.expect("folder");
    let etag = Etag::of(bad.as_bytes());
    let e = fx.store.move_to(&akey("a1"), &fid("g"), &etag, &fid("f"), &meta(2)).await;
    assert!(matches!(e, Err(StoreError::Invalid(_))), "AL-T07 move: {e:?}");
    // A save with the etag of the raw bytes replaces it. An alert gets no version `external` (22.15 item 3).
    let fixed = alert("a1", "Fixed");
    let s = fx.store.save(&fixed, &etag, &fid("f"), VersionKind::Save, &meta(3)).await.expect("save");
    assert_eq!(s.version, 2, "AL-T07: no version external");
    assert_eq!(kinds(&fx.store, "a1").await, vec![VersionKind::Create, VersionKind::Save]);
    let _ = a;
}

/// AL-T08 and 22.16: a folder that holds an alert is not empty, and a folder delete and an alert create at the same
/// time never leave an alert without its folder (26.6).
pub async fn al_t08_the_folder_rule(b: &impl Backend, rounds: usize) {
    let (fx, a) = one_alert(b, 100).await;
    let s = &fx.store;
    assert_eq!(s.delete_folder(&fid("f")).await, Err(StoreError::FolderNotEmpty), "AL-T08");
    s.delete(&akey("a1"), a.etag(), &fid("f"), &meta(2)).await.expect("delete");
    s.delete_folder(&fid("f")).await.expect("AL-T08: the history does not count");
    let store = Arc::new(s.clone());
    for i in 0..rounds {
        let f = format!("r{i}");
        mkfolder(s, &f).await;
        let (s1, s2, f1, f2) = (store.clone(), store.clone(), f.clone(), f.clone());
        let create = tokio::spawn(async move {
            let a = alert(&format!("ra{i}"), "Race");
            s1.create(&fid(&f1), &a, VersionKind::Create, &meta_no_sid(i as u64)).await
        });
        let delete = tokio::spawn(async move { s2.delete_folder(&fid(&f2)).await });
        let (c, d) = (create.await.expect("task"), delete.await.expect("task"));
        match (&c, &d) {
            (Ok(_), Err(StoreError::FolderNotEmpty)) | (Err(StoreError::FolderNotFound), Ok(())) => {}
            other => panic!("AL-T08 round {i}: {other:?}"),
        }
    }
    let snap = s.load().await.expect("load");
    let folders: Vec<&FolderId> = snap.folders.iter().map(|f| f.id()).collect();
    for e in &snap.alerts {
        assert!(folders.contains(&e.folder()), "AL-T08: the alert {} has no folder {}", e.uid(), e.folder());
    }
}

/// AL-T10 and 22.19: the retention keeps the newest `history_keep` versions of an alert, and a version `enable` or
/// `disable` counts as a version.
pub async fn al_t10_history(b: &impl Backend) {
    let (fx, a) = one_alert(b, 3).await;
    let s = &fx.store;
    let off = alert_with("a1", "First", false);
    s.save(&off, a.etag(), &fid("f"), VersionKind::Disable, &meta(2)).await.expect("disable");
    s.save(&a, off.etag(), &fid("f"), VersionKind::Enable, &meta(3)).await.expect("enable");
    s.save(&off, a.etag(), &fid("f"), VersionKind::Disable, &meta(4)).await.expect("disable");
    let n: Vec<u64> = versions(s, "a1").await.iter().map(|v| v.version).collect();
    assert_eq!(n, vec![4, 3, 2], "AL-T10: history_keep = 3");
    assert_eq!(s.version(&akey("a1"), 1).await, Err(StoreError::VersionNotFound), "AL-T10");
    // With `server.history = false` the store keeps the newest version only (22.19 item 3).
    let (one, a) = one_alert(b, 1).await;
    let a2 = alert("a1", "Second");
    one.store.save(&a2, a.etag(), &fid("f"), VersionKind::Save, &meta(2)).await.expect("save");
    let n: Vec<u64> = versions(&one.store, "a1").await.iter().map(|v| v.version).collect();
    assert_eq!(n, vec![2], "AL-T10: history_keep = 1");
}

/// AL-T09: the volume reads `<folder>/<uid>.alert.json` with the alert files on. A file that a tool wrote has no
/// version. A write of the trait gives it a version, and a change outside Hune gives no `external` version (22.10,
/// 22.15). The store needs the volume hooks and the option `alerts`.
pub async fn al_t09_the_volume_reads_alert_files(b: &impl Backend) {
    let fx = b.new_store(100).await;
    let Hooks::Volume(h) = &fx.hooks else { panic!("AL-T09 needs the volume hooks") };
    let s = &fx.store;
    mkfolder(s, "f").await;
    let a = alert("a1", "First");
    h.write_alert(&fid("f"), &uid("a1"), a.bytes()).expect("write the alert file");
    let snap = s.load().await.expect("load");
    assert_eq!(snap.alerts.len(), 1, "AL-T09");
    assert!(snap.entries.is_empty(), "AL-T09: an alert file is not a dashboard");
    let cur = s.get(&akey("a1")).await.expect("AL-T09 get");
    assert_eq!((cur.bytes.as_slice(), cur.etag, cur.version), (a.bytes(), *a.etag(), 0), "AL-T09");
    assert_eq!(cur.saved_by, Subject::external(), "AL-T09: a file with no version");
    // A file that a tool wrote has no version: the history is empty. An alert that is absent is not found.
    assert_eq!(s.history(&akey("a1"), None, 10).await, Ok(Vec::new()), "AL-T09 history");
    assert_eq!(s.history(&akey("a2"), None, 10).await, Err(StoreError::NotFound), "AL-T09 history");
    assert_eq!(s.version(&akey("a1"), 1).await, Err(StoreError::VersionNotFound), "AL-T09 version");
    // A save with the etag of the file writes version 1, with the author of the call (22.15).
    let a2 = alert("a1", "Second");
    let w = s.save(&a2, a.etag(), &fid("f"), VersionKind::Save, &meta(2)).await.expect("AL-T09 save");
    assert_eq!((w.version, w.outcome), (1, Outcome::Written), "AL-T09: the first version");
    assert_eq!(kinds(s, "a1").await, vec![VersionKind::Save], "AL-T09: no version external for an alert");
    assert_eq!(std::fs::read(h.root().join("f/a1.alert.json")).expect("the file"), a2.bytes(), "AL-T09");
    // A change outside Hune gives no version. The current alert shows the head version and the author `external`.
    let a3 = alert("a1", "Third");
    h.write_alert(&fid("f"), &uid("a1"), a3.bytes()).expect("write");
    let cur = s.get(&akey("a1")).await.expect("AL-T09 get");
    assert_eq!((cur.etag, cur.version, cur.saved_by), (*a3.etag(), 1, Subject::external()), "AL-T09 outside");
    assert_eq!(kinds(s, "a1").await, vec![VersionKind::Save], "AL-T09: the outside change has no version");
    // The next save has the number after the head, and it compares the etag of the current file.
    let stale = s.save(&alert("a1", "Fourth"), a2.etag(), &fid("f"), VersionKind::Save, &meta(3)).await;
    assert!(matches!(stale, Err(StoreError::Conflict(_))), "AL-T09: the etag of the old file: {stale:?}");
    let a4 = alert("a1", "Fourth");
    let w = s.save(&a4, a3.etag(), &fid("f"), VersionKind::Save, &meta(4)).await.expect("AL-T09 save");
    assert_eq!(w.version, 2, "AL-T09: the head plus 1");
    // A folder that holds an alert file is not empty (22.16 item 4).
    assert_eq!(s.delete_folder(&fid("f")).await, Err(StoreError::FolderNotEmpty), "AL-T09");
    // The version files of an alert are in `.history-alert`, and the dashboard history is not touched.
    assert!(h.root().join(".history-alert/a1/2.alert.json").is_file(), "AL-T09 version file");
    assert!(h.root().join(".history-alert/a1/2.meta.json").is_file(), "AL-T09 meta file");
    assert!(!h.root().join(".history/a1").exists(), "AL-T09: two history directories");
}

/// AL-T09: an alert file at the root, an alert uid in two folders, and a file of more than `MAX_ALERT_BYTES` are
/// invalid entries (22.10 items 3 to 5). A changed alert file gives the event `alert.changed` (22.10 item 8).
pub async fn al_t09_the_scan_rules_of_alert_files(b: &impl Backend) {
    let fx = b.new_store(100).await;
    let Hooks::Volume(h) = &fx.hooks else { panic!("AL-T09 needs the volume hooks") };
    let s = &fx.store;
    mkfolder(s, "f").await;
    mkfolder(s, "g").await;
    let code = |e: &CatalogEntry<CanonicalAlert>| match e {
        CatalogEntry::Invalid { errors, .. } => errors[0].code.as_str().to_owned(),
        CatalogEntry::Valid { .. } => "valid".to_owned(),
    };
    h.write_alert(&FolderId::root(), &uid("top"), alert("top", "Top").bytes()).expect("write");
    h.write_alert(&fid("f"), &uid("two"), alert("two", "Two").bytes()).expect("write");
    h.write_alert(&fid("g"), &uid("two"), alert("two", "Two").bytes()).expect("write");
    let big = format!("{}{}", " ".repeat(hune_core::limits::MAX_ALERT_BYTES), alert_text("big", "Big", true));
    h.write_alert(&fid("f"), &uid("big"), big.as_bytes()).expect("write");
    let snap = s.load().await.expect("load");
    let got: Vec<(String, String, String)> =
        snap.alerts.iter().map(|e| (e.uid().to_string(), e.folder().to_string(), code(e))).collect();
    assert_eq!(
        got,
        vec![
            ("big".to_owned(), "f".to_owned(), "too_large".to_owned()),
            ("top".to_owned(), "_root".to_owned(), "not_permitted".to_owned()),
            ("two".to_owned(), "f".to_owned(), "not_unique".to_owned()),
            ("two".to_owned(), "g".to_owned(), "not_unique".to_owned()),
        ],
        "AL-T09 scan rules"
    );
    // A change of an alert file is an outside change: the poll writes `alert.changed`.
    h.remove_alert(&fid("f"), &uid("big")).expect("remove");
    h.remove_alert(&fid("g"), &uid("two")).expect("remove");
    let one = alert("one", "One");
    h.write_alert(&fid("f"), &uid("one"), one.bytes()).expect("write");
    let AnyStore::Volume(v) = s else { panic!("a volume") };
    let _ = v.drain_events();
    let d = s.poll(&snap.marks).await.expect("poll");
    assert!(d.alerts.iter().any(|e| e.uid().as_str() == "one"), "AL-T09: the poll sees the new alert");
    assert!(d.removed_alerts.iter().any(|k| k.0.as_str() == "big"), "AL-T09: the poll sees the removed file");
    let changed: Vec<_> = v
        .drain_events()
        .into_iter()
        .filter(|e| matches!(e, StoreEvent::ExternalChange { kind: DocKind::Alert, .. }))
        .collect();
    assert!(!changed.is_empty(), "AL-T09: alert.changed for the new file");
}

/// 22.10 item 3: with the alert files off, the scan ignores an alert file with `store.entry_ignored`, and the volume
/// holds no alert.
pub async fn al_t09_the_alert_files_are_off(s: &AnyStore, h: &crate::volume::testing::VolumeHooks) {
    s.create_folder(&fid("f"), &title("F")).await.expect("folder");
    let a = alert("a1", "First");
    h.write_alert(&fid("f"), &uid("a1"), a.bytes()).expect("write");
    let snap = s.load().await.expect("load");
    assert!(snap.alerts.is_empty() && snap.entries.is_empty(), "22.10 item 3");
    assert_eq!(s.get(&akey("a1")).await, Err(StoreError::NotFound), "22.10 item 3");
    let AnyStore::Volume(v) = s else { panic!("a volume") };
    let ignored = v
        .drain_events()
        .into_iter()
        .any(|e| matches!(e, StoreEvent::EntryIgnored { path, .. } if path == "f/a1.alert.json"));
    assert!(ignored, "22.10 item 3: store.entry_ignored");
}

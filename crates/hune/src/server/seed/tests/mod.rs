// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tests of the seed (5.45) with a writable volume as the target. The functions of the seed use only the trait
//! `Store`, so the volume stands for the PostgreSQL store. The tests with the real PostgreSQL store are in
//! `tests/pg_serve.rs`.

use super::*;
use crate::server::tests::alert_api::alert_text;
use hune_core::document::folder_file_bytes;
use std::time::Duration;

const NODES: &str = include_str!("../../../../../../tests/fixtures/dashboards/nodes.json");
const INTERVAL: Duration = Duration::from_secs(60);

/// The fixture dashboard with another uid and title.
fn doc_text(uid: &str, title: &str) -> String {
    NODES
        .replace("\"uid\": \"nodes\"", &format!("\"uid\": \"{uid}\""))
        .replace("\"title\": \"Nodes\"", &format!("\"title\": \"{title}\""))
}

/// A seed directory with the folders `ops` and `empty`, the dashboards `d-one` (in `ops`) and `d-root` (at the root),
/// and the alert `a-one` (in `ops`).
fn seed_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("ops")).unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::write(root.join("ops/_folder.json"), folder_file_bytes("Ops")).unwrap();
    std::fs::write(root.join("empty/_folder.json"), folder_file_bytes("Empty")).unwrap();
    std::fs::write(root.join("ops/d-one.json"), doc_text("d-one", "One")).unwrap();
    std::fs::write(root.join("d-root.json"), doc_text("d-root", "Root")).unwrap();
    std::fs::write(root.join("ops/a-one.alert.json"), alert_text("a-one", "Alert one", true)).unwrap();
    dir
}

/// A writable volume as the target of the seed.
async fn target() -> (tempfile::TempDir, OpenStore) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let volume = VolumeStore::open(VolumeOptions {
        root: root.clone(),
        read_only: false,
        rescan_interval: INTERVAL,
        history_keep: 20,
        alerts: true,
    })
    .await
    .unwrap();
    let store = OpenStore::new(AnyStore::Volume(volume), Some(root), INTERVAL, false);
    (dir, store)
}

async fn read_seed(path: &Path) -> SeedFiles {
    let path = std::fs::canonicalize(path).unwrap();
    super::read(&path, true, INTERVAL).await.unwrap()
}

fn person() -> WriteMeta {
    WriteMeta {
        saved_by: Subject::parse("alice").unwrap(),
        saved_at: crate::server::handlers::support::now(),
        message: Message::parse("edit").unwrap(),
        save_id: None,
    }
}

#[tokio::test]
async fn the_seed_makes_the_folders_the_dashboards_and_the_alerts_in_an_empty_store() {
    let src = seed_dir();
    let files = read_seed(src.path()).await;
    assert_eq!((files.folders.len(), files.dashboards.len(), files.alerts.len(), files.files()), (2, 2, 1, 5));
    let (_dir, store) = target().await;
    let report = apply(&store, &files).await.unwrap();
    // The folder `empty` has no document: the seed does not make it.
    assert_eq!(
        report,
        SeedReport { folders_created: 1, created: 3, unchanged: 0, kept: 0, deleted: 0, kept_ids: vec![] }
    );
    let snapshot = store.load().await.unwrap();
    assert_eq!((snapshot.entries.len(), snapshot.alerts.len()), (2, 1));
    // The author is `seed`, the message names the file and the `save_id` is the deterministic one.
    let d = &files.dashboards[0];
    let history = store.history(&d.doc.key(), None, 10).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].saved_by.as_str(), "seed");
    assert_eq!(history[0].message.as_str(), format!("seed {}", d.file));
    assert_eq!(history[0].save_id, Some(create_save_id(DocKind::Dashboard, d.doc.uid().as_str(), d.doc.etag())));
}

#[tokio::test]
async fn a_second_run_changes_nothing_and_counts_the_documents_as_unchanged() {
    let src = seed_dir();
    let files = read_seed(src.path()).await;
    let (_dir, store) = target().await;
    apply(&store, &files).await.unwrap();
    let report = apply(&store, &files).await.unwrap();
    assert_eq!(
        report,
        SeedReport { folders_created: 0, created: 0, unchanged: 3, kept: 0, deleted: 0, kept_ids: vec![] }
    );
    for d in &files.dashboards {
        assert_eq!(store.history(&d.doc.key(), None, 10).await.unwrap().len(), 1, "no new version");
    }
}

#[tokio::test]
async fn a_document_that_a_person_changed_or_deleted_is_never_touched() {
    let src = seed_dir();
    let files = read_seed(src.path()).await;
    let (_dir, store) = target().await;
    apply(&store, &files).await.unwrap();
    // A person saves another content of `d-one`, and deletes `d-root` and the alert.
    let one = &files.dashboards[0];
    assert_eq!(one.doc.uid().as_str(), "d-one");
    let other = hune_core::document::validate(doc_text("d-one", "One, changed").as_bytes(), None).unwrap();
    store.save(&other, one.doc.etag(), &one.folder, VersionKind::Save, &person()).await.unwrap();
    let root_doc = &files.dashboards[1];
    store.delete(&root_doc.doc.key(), root_doc.doc.etag(), &root_doc.folder, &person()).await.unwrap();
    let a = &files.alerts[0];
    store.delete(&a.doc.key(), a.doc.etag(), &a.folder, &person()).await.unwrap();
    let report = apply(&store, &files).await.unwrap();
    assert_eq!(
        report,
        SeedReport {
            folders_created: 0,
            created: 0,
            unchanged: 0,
            kept: 1,
            deleted: 2,
            kept_ids: vec!["dashboard:d-one".to_owned()]
        }
    );
    let snapshot = store.load().await.unwrap();
    assert_eq!((snapshot.entries.len(), snapshot.alerts.len()), (1, 0));
}

#[tokio::test]
async fn a_folder_with_another_title_is_kept_and_the_documents_still_come() {
    let src = seed_dir();
    let files = read_seed(src.path()).await;
    let (_dir, store) = target().await;
    let ops = files.folders.iter().find(|f| f.id.as_str() == "ops").unwrap();
    store.create_folder(&ops.id, &hune_store::FolderTitle::parse("Other title").unwrap()).await.unwrap();
    let report = apply(&store, &files).await.unwrap();
    assert_eq!(report.folders_created, 0);
    assert_eq!((report.created, report.kept), (3, 1));
    assert_eq!(report.kept_ids, vec!["folder:ops".to_owned()]);
}

#[tokio::test]
async fn the_read_stops_for_a_file_that_is_not_valid_and_names_the_key_and_the_file() {
    let src = seed_dir();
    std::fs::write(src.path().join("ops/broken.json"), b"{ not json").unwrap();
    let path = std::fs::canonicalize(src.path()).unwrap();
    let e = super::read(&path, true, INTERVAL).await.err().unwrap();
    assert!(e.starts_with("storage.postgres.seed_path: "), "{e}");
    assert!(e.contains("broken.json"), "{e}");
}

#[tokio::test]
async fn the_read_stops_for_an_export_a_store_a_missing_directory_and_an_empty_directory() {
    for name in [".history", ".history-alert", ".hune"] {
        let src = seed_dir();
        std::fs::create_dir(src.path().join(name)).unwrap();
        let path = std::fs::canonicalize(src.path()).unwrap();
        let e = super::read(&path, true, INTERVAL).await.err().unwrap();
        assert!(e.starts_with("storage.postgres.seed_path: ") && e.contains(name) && e.contains("hune import"), "{e}");
    }
    let missing = std::path::PathBuf::from("/nonexistent-hune-seed-directory");
    let e = super::read(&missing, true, INTERVAL).await.err().unwrap();
    assert!(e.starts_with("storage.postgres.seed_path: ") && e.contains("/nonexistent-hune-seed-directory"), "{e}");
    let empty = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(empty.path()).unwrap();
    let e = super::read(&path, true, INTERVAL).await.err().unwrap();
    assert_eq!(
        e,
        format!("storage.postgres.seed_path: the directory {} has no dashboard and no alert", path.display())
    );
}

#[tokio::test]
async fn with_the_alerting_module_off_the_scan_ignores_the_alert_files() {
    let src = seed_dir();
    let path = std::fs::canonicalize(src.path()).unwrap();
    let files = super::read(&path, false, INTERVAL).await.unwrap();
    assert_eq!((files.dashboards.len(), files.alerts.len()), (2, 0));
    assert!(!files.events.is_empty(), "the scan reports the ignored alert file");
}

#[test]
fn the_save_id_of_a_create_is_deterministic_and_depends_on_the_kind_the_uid_and_the_content() {
    let a = hune_core::document::validate(doc_text("x", "X").as_bytes(), None).unwrap();
    let b = hune_core::document::validate(doc_text("x", "Y").as_bytes(), None).unwrap();
    let one = create_save_id(DocKind::Dashboard, "x", a.etag());
    assert_eq!(one, create_save_id(DocKind::Dashboard, "x", a.etag()));
    assert_ne!(one, create_save_id(DocKind::Alert, "x", a.etag()));
    assert_ne!(one, create_save_id(DocKind::Dashboard, "y", a.etag()));
    assert_ne!(one, create_save_id(DocKind::Dashboard, "x", b.etag()));
}

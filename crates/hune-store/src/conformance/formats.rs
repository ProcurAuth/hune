// SPDX-License-Identifier: MIT OR Apache-2.0
//! The tests of the stored formats (4.42, 5.34): a store that holds a document of format 1 or 2 serves it in memory
//! and changes no stored byte until a save. Each function is one test and gets a new empty store from the backend.
//!
//! The stored document is `nodes` in the folder `f`. The fixtures of format 1 and 2 are the files of
//! `tests/fixtures/dashboards/format1/` and `format2/`. The upgraded document is the fixture of format 3
//! (`NODES_JSON`).

use hune_core::document::{FORMAT_VERSION, stored_format};

use super::{Backend, Fixture, Hooks, NODES_JSON, doc, fid, meta, uid};
use crate::copy::{copy_store, export_to_dir, import_from_dir};
use crate::store::{AnyStore, Store};
use crate::types::{CatalogEntry, Etag, FolderTitle, Outcome, StoreError, ValidVersion, VersionKind};

/// The fixture `nodes` in format 1.
pub const NODES_FORMAT_1: &str = include_str!("../../../../tests/fixtures/dashboards/format1/nodes.json");
/// The fixture `nodes` in format 2.
pub const NODES_FORMAT_2: &str = include_str!("../../../../tests/fixtures/dashboards/format2/nodes.json");

/// The older formats of the tests with their fixtures.
const OLD: [(u32, &str); 2] = [(1, NODES_FORMAT_1), (2, NODES_FORMAT_2)];

/// A store with the folder `f` and the dashboard `nodes` as an older release stored it. Gives the store and the
/// stored etag (the SHA-256 of the stored bytes).
async fn with_old(b: &impl Backend, old: &str) -> (Fixture, Etag) {
    let fx = b.new_store(100).await;
    fx.store.create_folder(&fid("f"), &FolderTitle::parse("Folder f").expect("title")).await.expect("folder");
    fx.hooks.outside_write(&fid("f"), &uid("nodes"), old.as_bytes()).await;
    (fx, Etag::of(old.as_bytes()))
}

/// Asserts that the stored bytes and their etag did not change.
async fn assert_stored(s: &AnyStore, old: &str, id: &str) {
    let (bytes, etag) = s.raw_current(&uid("nodes"), &fid("f")).await.unwrap_or_else(|e| panic!("{id}: raw {e}"));
    assert!(bytes == old.as_bytes(), "{id}: the stored bytes changed");
    assert_eq!(etag, Etag::of(old.as_bytes()), "{id}: the stored etag changed");
}

/// SF-01: a document of format 1 or 2 is a valid entry. The catalog, `get` and the poll show the upgraded
/// document with the etag of the stored bytes. A read changes no stored byte.
pub async fn sf_01(b: &impl Backend) {
    for (format, old) in OLD {
        let id = format!("SF-01 format {format}");
        let (fx, stored_etag) = with_old(b, old).await;
        let s = &fx.store;
        let snap = s.load().await.unwrap_or_else(|e| panic!("{id}: load {e}"));
        let [entry] = snap.entries.as_slice() else { panic!("{id}: {} entries", snap.entries.len()) };
        let CatalogEntry::Valid { current, doc } = &**entry else { panic!("{id}: the entry is not valid: {entry:?}") };
        assert_eq!(current.etag, stored_etag, "{id}: the etag of the entry is the stored etag");
        assert_eq!(current.format, format, "{id}");
        assert!(current.bytes.as_slice() == NODES_JSON.as_bytes(), "{id}: the entry shows the upgraded bytes");
        assert!(doc.bytes() == NODES_JSON.as_bytes(), "{id}");
        assert_ne!(*doc.etag(), stored_etag, "{id}: the document etag is the etag of the upgraded bytes");
        let got = s.get(&uid("nodes")).await.unwrap_or_else(|e| panic!("{id}: get {e}"));
        assert_eq!((got.etag, got.format), (stored_etag, format), "{id}");
        assert!(got.bytes.as_slice() == NODES_JSON.as_bytes(), "{id}: get shows the upgraded bytes");
        // A poll finds no change: the mark holds the stored etag.
        let delta = s.poll(&snap.marks).await.unwrap_or_else(|e| panic!("{id}: poll {e}"));
        assert!(delta.entries.is_empty() && delta.removed_entries.is_empty(), "{id}: the poll finds a change");
        let probe = s
            .entry_probe::<crate::types::CanonicalDocument>(&uid("nodes"))
            .await
            .unwrap_or_else(|e| panic!("{id}: probe {e}"));
        assert_eq!(probe.entries.len(), 1, "{id}");
        assert_eq!(*probe.entries[0].0.etag(), stored_etag, "{id}: the probe gives the stored etag");
        assert_stored(s, old, &id).await;
        // The history is empty: a read writes no version.
        assert!(s.history(&uid("nodes"), None, 100).await.expect("history").is_empty(), "{id}: a read wrote a version");
    }
}

/// SF-02: a save with `If-Match` equal to the stored etag writes the current format and a new version. The etag of
/// the upgraded document is not the current etag, so `If-Match` with it gives a conflict.
pub async fn sf_02(b: &impl Backend) {
    for (format, old) in OLD {
        let id = format!("SF-02 format {format}");
        let (fx, stored_etag) = with_old(b, old).await;
        let s = &fx.store;
        let edited = doc("nodes", "Nodes edited");
        let upgraded = doc("nodes", "Nodes");
        let wrong = s.save(&edited, upgraded.etag(), &fid("f"), VersionKind::Save, &meta(1)).await;
        let Err(StoreError::Conflict(c)) = wrong else { panic!("{id}: the etag of the upgraded bytes is accepted") };
        assert_eq!(c.etag, stored_etag, "{id}: the conflict names the stored etag");
        assert_stored(s, old, &id).await;
        let saved = s.save(&edited, &stored_etag, &fid("f"), VersionKind::Save, &meta(2)).await.expect("save");
        assert_eq!((saved.outcome, saved.etag), (Outcome::Written, Some(*edited.etag())), "{id}");
        // The outside change is the version 1, and the save is the version 2.
        let history = s.history(&uid("nodes"), None, 100).await.expect("history");
        assert_eq!(
            history.iter().map(|v| (v.version, v.kind)).collect::<Vec<_>>(),
            [(2, VersionKind::Save), (1, VersionKind::External)]
        );
        // The history keeps the stored bytes and their etag.
        let first = s.version(&uid("nodes"), 1).await.unwrap_or_else(|e| panic!("{id}: version 1 {e}"));
        assert_eq!(first.meta.etag, Some(stored_etag), "{id}");
        assert!(first.bytes.as_deref() == Some(old.as_bytes()), "{id}: the history keeps the stored bytes");
        assert_eq!(stored_format(first.bytes.as_deref().unwrap()), Some(format), "{id}");
        let got = s.get(&uid("nodes")).await.expect("get");
        assert_eq!((got.etag, got.format), (*edited.etag(), FORMAT_VERSION), "{id}: the save wrote the current format");
        let (raw, raw_etag) = s.raw_current(&uid("nodes"), &fid("f")).await.expect("raw");
        assert!(raw == edited.bytes() && raw_etag == *edited.etag(), "{id}");
        // A save of the same content as the upgraded document also writes the current format.
        let (fx, stored_etag) = with_old(b, old).await;
        let same = fx.store.save(&upgraded, &stored_etag, &fid("f"), VersionKind::Save, &meta(3)).await.expect("save");
        assert_eq!((same.outcome, same.etag), (Outcome::Written, Some(*upgraded.etag())), "{id}: not unchanged");
        let (raw, _) = fx.store.raw_current(&uid("nodes"), &fid("f")).await.expect("raw");
        assert!(raw == NODES_JSON.as_bytes(), "{id}: the file holds the current format");
    }
}

/// SF-03: a version of format 1 or 2 in the history is readable and restorable. A restore writes the current format.
pub async fn sf_03(b: &impl Backend) {
    for (format, old) in OLD {
        let id = format!("SF-03 format {format}");
        let (fx, stored_etag) = with_old(b, old).await;
        let s = &fx.store;
        let edited = doc("nodes", "Nodes edited");
        s.save(&edited, &stored_etag, &fid("f"), VersionKind::Save, &meta(1)).await.expect("save");
        let version = s.version(&uid("nodes"), 1).await.expect("version 1");
        let valid = ValidVersion::check(&uid("nodes"), &version).unwrap_or_else(|e| panic!("{id}: check {e}"));
        assert_eq!((valid.format(), *valid.stored_etag()), (format, stored_etag), "{id}");
        assert!(valid.document().bytes() == NODES_JSON.as_bytes(), "{id}: the check upgrades the version");
        let restored = s
            .restore(&uid("nodes"), 1, Some(edited.etag()), Some(&fid("f")), &meta(2))
            .await
            .unwrap_or_else(|e| panic!("{id}: restore {e}"));
        let upgraded = doc("nodes", "Nodes");
        assert_eq!((restored.outcome, restored.etag), (Outcome::Written, Some(*upgraded.etag())), "{id}");
        let got = s.get(&uid("nodes")).await.expect("get");
        assert_eq!((got.etag, got.format), (*upgraded.etag(), FORMAT_VERSION), "{id}");
        let head = s.history(&uid("nodes"), Some(4), 1).await.expect("history");
        assert_eq!((head[0].version, head[0].kind), (3, VersionKind::Restore), "{id}");
        let stored = s.version(&uid("nodes"), 3).await.expect("version 3");
        assert!(stored.bytes.as_deref() == Some(NODES_JSON.as_bytes()), "{id}: a restore writes the current format");
        // `restore_valid` with the checked version does the same on a deleted dashboard (the create path).
        s.delete(&uid("nodes"), upgraded.etag(), &fid("f"), &meta(4)).await.expect("delete");
        let again = s.restore_valid(&valid, None, None, &meta(5)).await.unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!((again.outcome, again.etag), (Outcome::Written, Some(*upgraded.etag())), "{id}");
        assert_eq!(s.get(&uid("nodes")).await.expect("get").format, FORMAT_VERSION, "{id}");
    }
}

/// SF-04: a move of a document of an older format changes the folder and no byte. The etag stays the stored
/// etag. The move version holds the stored bytes with their etag.
pub async fn sf_04(b: &impl Backend) {
    for (format, old) in OLD {
        let id = format!("SF-04 format {format}");
        let (fx, stored_etag) = with_old(b, old).await;
        let s = &fx.store;
        s.create_folder(&fid("g"), &FolderTitle::parse("Folder g").expect("title")).await.expect("folder g");
        let moved = s
            .move_to(&uid("nodes"), &fid("g"), &stored_etag, &fid("f"), &meta(1))
            .await
            .unwrap_or_else(|e| panic!("{id}: move {e}"));
        assert_eq!((moved.outcome, moved.etag), (Outcome::Written, Some(stored_etag)), "{id}");
        let got = s.get(&uid("nodes")).await.expect("get");
        assert_eq!((got.etag, got.format, got.folder.as_str()), (stored_etag, format, "g"), "{id}");
        let (raw, etag) = s.raw_current(&uid("nodes"), &fid("g")).await.expect("raw");
        assert!(raw == old.as_bytes() && etag == stored_etag, "{id}: a move changed the bytes");
        let history = s.history(&uid("nodes"), None, 100).await.expect("history");
        assert_eq!(history[0].kind, VersionKind::Move, "{id}");
        let version = s.version(&uid("nodes"), history[0].version).await.unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(version.meta.etag, Some(stored_etag), "{id}");
        assert!(version.bytes.as_deref() == Some(old.as_bytes()), "{id}: the move version keeps the stored bytes");
        // The catalog entry after the move has the stored etag too.
        let probe = s.entry_probe::<crate::types::CanonicalDocument>(&uid("nodes")).await.expect("probe");
        assert_eq!(*probe.entries[0].0.etag(), stored_etag, "{id}");
    }
}

/// SF-05: a delete of a document of an older format keeps its stored bytes in the history, and the version is
/// restorable.
pub async fn sf_05(b: &impl Backend) {
    for (format, old) in OLD {
        let id = format!("SF-05 format {format}");
        let (fx, stored_etag) = with_old(b, old).await;
        let s = &fx.store;
        let deleted = s.delete(&uid("nodes"), &stored_etag, &fid("f"), &meta(1)).await.expect("delete");
        assert_eq!(deleted.outcome, Outcome::Written, "{id}");
        let external = s.version(&uid("nodes"), 1).await.unwrap_or_else(|e| panic!("{id}: version 1 {e}"));
        assert_eq!((external.meta.kind, external.meta.etag), (VersionKind::External, Some(stored_etag)), "{id}");
        assert!(external.bytes.as_deref() == Some(old.as_bytes()), "{id}");
        let restored = s.restore(&uid("nodes"), 1, None, None, &meta(2)).await.unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(restored.outcome, Outcome::Written, "{id}");
        let got = s.get(&uid("nodes")).await.expect("get");
        assert_eq!((got.etag, got.format), (*doc("nodes", "Nodes").etag(), FORMAT_VERSION), "{id}");
    }
}

/// SF-06: an export shows the upgraded form, and the stored bytes stay. The etag of each version of the export is
/// the etag of its bytes, so `import` of the export passes its checks and gives the current format. The head
/// version matches the current document, and `copy_store` verifies the copy.
pub async fn sf_06(a: &impl Backend, b: &impl Backend, scratch: &std::path::Path) {
    for (format, old) in OLD {
        let id = format!("SF-06 format {format}");
        let (src, stored_etag) = with_old(a, old).await;
        // History with a version of the older format: an outside change and a save.
        let edited = doc("nodes", "Nodes edited");
        src.store.save(&edited, &stored_etag, &fid("f"), VersionKind::Save, &meta(1)).await.expect("save");
        // A second dashboard of the older format without history.
        src.hooks.outside_write(&fid("f"), &uid("other"), other_text(old).as_bytes()).await;
        let dir = scratch.join(format!("export-{format}"));
        export_to_dir(&src.store, &dir).await.unwrap_or_else(|e| panic!("{id}: export {e}"));
        assert_stored_dir(&dir, &id);
        let dst = b.new_store(100).await;
        import_from_dir(&dir, &dst.store).await.unwrap_or_else(|e| panic!("{id}: import {e}"));
        for store in [&src.store, &dst.store] {
            let history = store.history(&uid("nodes"), None, 100).await.expect("history");
            assert_eq!(history.len(), 2, "{id}");
            for v in &history {
                let full = store.version(&uid("nodes"), v.version).await.expect("version");
                let bytes = full.bytes.as_deref().expect("bytes");
                if std::ptr::eq(store, &dst.store) {
                    assert_eq!(stored_format(bytes), Some(FORMAT_VERSION), "{id}: an imported version is not current");
                    assert_eq!(full.meta.etag, Some(Etag::of(bytes)), "{id}");
                }
            }
        }
        let got = dst.store.get(&uid("nodes")).await.expect("get");
        assert_eq!((got.etag, got.format, got.version), (*edited.etag(), FORMAT_VERSION, 2), "{id}");
        assert_eq!(got.saved_by.as_str(), "alice", "{id}: the head version matches the current document");
        // The document of the older format has no head version: the import writes it as the upgraded document.
        let other = dst.store.get(&uid("other")).await.expect("get other");
        assert_eq!(other.format, FORMAT_VERSION, "{id}");
        assert_eq!(other.etag, Etag::of(&other.bytes), "{id}: the etag is the etag of the bytes");
        // The stored bytes of the source did not change.
        let (raw, etag) = src.store.raw_current(&uid("other"), &fid("f")).await.expect("raw");
        assert!(raw == other_text(old).as_bytes() && etag == Etag::of(other_text(old).as_bytes()), "{id}");
        // `copy_store` of the same source verifies the copy.
        let copy = b.new_store(100).await;
        copy_store(&src.store, &copy.store).await.unwrap_or_else(|e| panic!("{id}: copy {e}"));
        assert_eq!(copy.store.get(&uid("other")).await.expect("get").format, FORMAT_VERSION, "{id}");
    }
}

/// The text of the second dashboard `other`: the fixture with another uid.
fn other_text(old: &str) -> String {
    old.replacen("  \"uid\": \"nodes\",", "  \"uid\": \"other\",", 1)
}

/// Asserts that the files of an export hold documents of the current format only.
fn assert_stored_dir(dir: &std::path::Path, id: &str) {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("read dir") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    let mut documents = 0;
    for p in files {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        if name == "_folder.json" || name.ends_with(".meta.json") || !name.ends_with(".json") {
            continue;
        }
        let bytes = std::fs::read(&p).expect("read");
        assert_eq!(stored_format(&bytes), Some(FORMAT_VERSION), "{id}: {} is not of the current format", p.display());
        documents += 1;
    }
    assert!(documents >= 4, "{id}: the export holds {documents} documents");
}

/// SF-07: a document of a format that no release wrote stays not valid, with the message of 4.42.
pub async fn sf_07(b: &impl Backend) {
    let future = NODES_JSON.replacen("\"format_version\": 3", "\"format_version\": 4", 1);
    let (fx, stored_etag) = with_old(b, &future).await;
    let s = &fx.store;
    let Err(StoreError::Invalid(errors)) = s.get(&uid("nodes")).await else { panic!("SF-07: a format 4 is served") };
    assert_eq!(errors[0].message, "not loadable: format 4", "SF-07");
    let snap = s.load().await.expect("load");
    let [entry] = snap.entries.as_slice() else { panic!("SF-07: {} entries", snap.entries.len()) };
    assert!(matches!(&**entry, CatalogEntry::Invalid { .. }), "SF-07: the entry is valid");
    assert_eq!(*entry.etag(), stored_etag, "SF-07: the etag of an invalid entry is the SHA-256 of the bytes");
}

/// The fixture `all-types` of format 2, in a compact layout that is not the canonical form of format 2.
pub const ALL_TYPES_FORMAT_2_COMPACT: &str =
    include_str!("../../../../tests/fixtures/dashboards/format2/all_types.compact.json");

/// SF-08 (volume): a hand-edited file of an older format is valid when the reader chain reads it, also when it is
/// not canonical. The etag is the SHA-256 of the file bytes, and the file does not change.
pub async fn sf_08_volume(b: &impl Backend) {
    let fx = b.new_store(100).await;
    fx.store.create_folder(&fid("f"), &FolderTitle::parse("Folder f").expect("title")).await.expect("folder");
    fx.hooks.outside_write(&fid("f"), &uid("all-types"), ALL_TYPES_FORMAT_2_COMPACT.as_bytes()).await;
    let got = fx.store.get(&uid("all-types")).await.unwrap_or_else(|e| panic!("SF-08: {e}"));
    assert_eq!((got.etag, got.format), (Etag::of(ALL_TYPES_FORMAT_2_COMPACT.as_bytes()), 2), "SF-08");
    let (raw, _) = fx.store.raw_current(&uid("all-types"), &fid("f")).await.expect("raw");
    assert!(raw == ALL_TYPES_FORMAT_2_COMPACT.as_bytes(), "SF-08: the file changed");
}

/// SF-09 (PostgreSQL, 5.24, item 8): the column document must be in canonical form in its own format, and the column
/// etag must be the SHA-256 of the column document. A row of an older format that breaks one rule is not valid.
pub async fn sf_09_postgres(b: &impl Backend) {
    let fx = b.new_store(100).await;
    let Hooks::Postgres(hooks) = &fx.hooks else { panic!("SF-09 needs the PostgreSQL backend") };
    fx.store.create_folder(&fid("f"), &FolderTitle::parse("Folder f").expect("title")).await.expect("folder");
    // A compact layout of format 2: valid for the reader chain, but not canonical in format 2.
    hooks.outside_write(&fid("f"), &uid("all-types"), ALL_TYPES_FORMAT_2_COMPACT.as_bytes()).await;
    let Err(StoreError::Invalid(errors)) = fx.store.get(&uid("all-types")).await else {
        panic!("SF-09: a row that is not canonical in format 2 is served")
    };
    assert_eq!(errors[0].message, "the column document is not in canonical form", "SF-09");
    // A canonical row of format 2 with a column etag that is not the SHA-256 of the document.
    hooks.outside_write(&fid("f"), &uid("nodes"), NODES_FORMAT_2.as_bytes()).await;
    assert!(fx.store.get(&uid("nodes")).await.is_ok(), "SF-09: the canonical row of format 2 is not served");
    hooks.corrupt_etag(&uid("nodes"), &"ab".repeat(32)).await;
    let Err(StoreError::Invalid(errors)) = fx.store.get(&uid("nodes")).await else {
        panic!("SF-09: a row with a wrong etag is served")
    };
    assert_eq!(errors[0].message, "the column etag differs from the SHA-256 of the column document", "SF-09");
    // The row of format 1 is canonical in format 1 only: the canonical form of format 3 labelled 1 is not valid.
    let wrong = NODES_JSON.replacen("\"format_version\": 3", "\"format_version\": 1", 1);
    hooks.outside_write(&fid("f"), &uid("nodes"), wrong.as_bytes()).await;
    let Err(StoreError::Invalid(errors)) = fx.store.get(&uid("nodes")).await else {
        panic!("SF-09: a document of format 3 labelled format 1 is served")
    };
    assert!(errors.iter().any(|e| e.pointer == "/links"), "SF-09: {errors:?}");
}

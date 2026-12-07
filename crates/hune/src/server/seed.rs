// SPDX-License-Identifier: MIT OR Apache-2.0
//! The seed of a PostgreSQL store (5.45, release 0.10.0): the start of `serve` makes in the store each folder,
//! dashboard and alert of the directory `storage.postgres.seed_path` that the store never held.
//!
//! The seed is create-only. It never changes, moves or deletes a document. A document that the store holds already
//! (a row, a version, or a deleted tombstone) is left as it is. Two steps:
//!
//! 1. [`read`] opens the directory as a read-only volume and runs the checks of class S of the volume scan. A fault
//!    stops the start, and it comes before any connection to the database.
//! 2. [`apply`] plans from the content of the store, then creates what does not exist: the folders that a new document
//!    needs, then the dashboards, then the alerts. The author is the subject `seed`. The `save_id` of a create is
//!    deterministic, so two replicas that race give one version 1 and the second gets `Replayed`.
//!
//! The functions use only the trait `Store`, so a test can use a volume as the target.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hune_store::{
    AnyStore, CanonicalAlert, CanonicalDocument, CatalogEntry, DocKind, Etag, FolderId, FolderRecord, FolderState,
    MAX_ALERTS, MAX_DASHBOARDS, MAX_FOLDERS, Message, OpenStore, Outcome, SaveId, Store, StoreDocument, StoreError,
    StoreEvent, Subject, VersionKind, VolumeOptions, VolumeStore, WriteMeta, document_file,
};

/// The key of the seed in the messages.
pub(crate) const KEY: &str = "storage.postgres.seed_path";

/// The names that make a directory an export or a store, not a seed: `hune import` is for them.
const STORE_DIRS: [&str; 3] = [".history", ".history-alert", ".hune"];

/// The most ids that the line of the result lists in `kept_ids`.
pub(crate) const MAX_KEPT_IDS: usize = 20;

/// A valid document of the seed directory.
pub(crate) struct SeedDoc<D> {
    /// The folder of the file. The root for a dashboard at the top.
    pub folder: FolderId,
    /// The document as the volume reader gave it, with its canonical bytes.
    pub doc: Arc<D>,
    /// The path of the file relative to the directory, for the history message.
    pub file: String,
}

/// The content of the seed directory after the checks of class S.
pub(crate) struct SeedFiles {
    /// The directory.
    pub path: PathBuf,
    /// The valid folders.
    pub folders: Vec<FolderRecord>,
    /// The valid dashboards, in the byte order of the uid.
    pub dashboards: Vec<SeedDoc<CanonicalDocument>>,
    /// The valid alerts, in the byte order of the uid.
    pub alerts: Vec<SeedDoc<CanonicalAlert>>,
    /// The events of the scan (`store.entry_ignored`): the log writes them.
    pub events: Vec<StoreEvent>,
}

impl SeedFiles {
    /// The number of files that the seed reads: the folder files and the documents.
    pub fn files(&self) -> usize {
        self.folders.len() + self.dashboards.len() + self.alerts.len()
    }
}

/// The result of the seed: the counts of the line `store.seed.done`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct SeedReport {
    /// The folders that the seed made.
    pub folders_created: u64,
    /// The documents that the seed made.
    pub created: u64,
    /// The documents that the store held with the same content and the same folder.
    pub unchanged: u64,
    /// The documents and folders that the store held with another content, another folder or another title.
    pub kept: u64,
    /// The documents that a person deleted: the store holds versions and no row.
    pub deleted: u64,
    /// The `<kind>:<uid>` of the kept entries, in byte order.
    pub kept_ids: Vec<String>,
}

/// Why the seed did not end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SeedError {
    /// The store does not answer, or a lost answer: the start waits and plans again.
    Unavailable(String),
    /// A fault that no retry repairs: the start stops with this text.
    Refused(String),
}

/// The text of a fault of the seed: the key, then the reason.
fn refused(reason: impl std::fmt::Display) -> SeedError {
    SeedError::Refused(format!("{KEY}: {reason}"))
}

/// Opens the seed directory as a read-only volume and runs the checks of class S (5.43 items 2 and 3, 13.19a). It takes
/// no lock and writes nothing. The module of the alerts decides if the scan reads the alert files (`alerts`): with the
/// module off, the scan ignores them with `store.entry_ignored`.
///
/// # Errors
///
/// The text names the key, the directory or the file, and the reason: a directory that cannot be read, a name of an
/// export or of a store (`.history`, `.history-alert`, `.hune`), a file that is not valid, or a directory with no
/// dashboard and no alert.
pub(crate) async fn read(path: &Path, alerts: bool, interval: Duration) -> Result<SeedFiles, String> {
    for name in STORE_DIRS {
        if std::fs::symlink_metadata(path.join(name)).is_ok() {
            return Err(format!(
                "{KEY}: the directory {} holds {name}: it is an export or a store; use hune import into an empty store",
                path.display()
            ));
        }
    }
    let options = VolumeOptions {
        root: path.to_owned(),
        read_only: true,
        rescan_interval: interval,
        history_keep: super::startup::NO_HISTORY_KEEP,
        alerts,
    };
    let volume = VolumeStore::open(options)
        .await
        .map_err(|e| format!("{KEY}: the directory {} does not exist or cannot be read: {e}", path.display()))?;
    let reader = OpenStore::new(AnyStore::Volume(volume.clone()), Some(path.to_owned()), interval, true);
    // The texts of the store name the block `storage.volume`: the seed shows its own key.
    let faults: Vec<String> = reader
        .check_files()
        .await
        .into_iter()
        .map(|f| match f.0.strip_prefix("storage.volume") {
            Some(rest) if rest.starts_with(" is a read-only store and has no") => {
                format!("{KEY}: the directory {} has no dashboard and no alert", path.display())
            }
            Some(rest) => format!("{KEY}{rest}"),
            None => f.0,
        })
        .collect();
    if !faults.is_empty() {
        return Err(faults.join("; "));
    }
    let snapshot = reader.load().await.map_err(|e| format!("{KEY}: the read of {} failed: {e}", path.display()))?;
    let mut files = SeedFiles {
        path: path.to_owned(),
        folders: snapshot
            .folders
            .iter()
            .filter_map(|f| match f {
                FolderState::Valid(r) => Some(r.clone()),
                FolderState::Invalid { .. } => None,
            })
            .collect(),
        dashboards: docs(&snapshot.entries),
        alerts: docs(&snapshot.alerts),
        events: volume.drain_events(),
    };
    files.folders.sort_by(|a, b| a.id.as_str().as_bytes().cmp(b.id.as_str().as_bytes()));
    Ok(files)
}

/// The valid entries of one kind as seed documents, in the byte order of the uid.
fn docs<D: StoreDocument>(entries: &[Arc<CatalogEntry<D>>]) -> Vec<SeedDoc<D>> {
    let mut out: Vec<SeedDoc<D>> = entries
        .iter()
        .filter_map(|e| match &**e {
            CatalogEntry::Valid { current, doc } => Some(SeedDoc {
                folder: current.folder.clone(),
                doc: doc.clone(),
                file: document_file(D::KIND, &current.folder, &current.uid),
            }),
            CatalogEntry::Invalid { .. } => None,
        })
        .collect();
    out.sort_by(|a, b| a.doc.uid().as_str().as_bytes().cmp(b.doc.uid().as_str().as_bytes()));
    out
}

/// The deterministic `save_id` of the create of one document: a UUID version 8 from `seed:<kind>:<uid>:none:<etag>`.
/// A replica that makes the same create gets `Replayed`, also at the limit of the store, where `Full` comes before
/// `Exists`.
pub(crate) fn create_save_id(kind: DocKind, uid: &str, etag: &Etag) -> SaveId {
    SaveId::of_transition(&format!("seed:{}:{uid}:none:{}", kind_text(kind), etag.to_hex()))
}

/// The word of a kind in the ids of the seed: `dashboard` or `alert`.
fn kind_text(kind: DocKind) -> &'static str {
    match kind {
        DocKind::Dashboard => "dashboard",
        DocKind::Alert => "alert",
    }
}

/// The metadata of the create of a document: the subject `seed`, the message `seed <relative path>`, the `save_id`.
fn write_meta(kind: DocKind, uid: &str, etag: &Etag, file: &str) -> WriteMeta {
    let message = Message::parse(&format!("seed {file}")).unwrap_or_default();
    WriteMeta {
        saved_by: Subject::seed(),
        saved_at: super::handlers::support::now(),
        message,
        save_id: Some(create_save_id(kind, uid, etag)),
    }
}

/// What the store holds for one uid of one kind.
struct Held {
    etag: Etag,
    folder: FolderId,
}

/// The documents of the seed that the store never held, and the counts of the others.
struct Plan<'a> {
    dashboards: Vec<&'a SeedDoc<CanonicalDocument>>,
    alerts: Vec<&'a SeedDoc<CanonicalAlert>>,
}

/// Compares one kind of document with the store (the rows of 5.45). It puts in `to_create` each document with no row
/// and no version, and counts the others.
async fn classify<'a, T: Store, D: StoreDocument>(
    target: &T,
    docs: &'a [SeedDoc<D>],
    held: &BTreeMap<String, Held>,
    already: &BTreeSet<String>,
    report: &mut SeedReport,
) -> Result<Vec<&'a SeedDoc<D>>, SeedError> {
    let mut to_create = Vec::new();
    for d in docs {
        let uid = d.doc.uid();
        let id = format!("{}:{uid}", kind_text(D::KIND));
        // A document that this run made in an earlier pass is not counted again.
        if already.contains(&id) {
            continue;
        }
        if let Some(h) = held.get(uid.as_str()) {
            if h.etag == *d.doc.etag() && h.folder == d.folder {
                report.unchanged += 1;
            } else {
                report.kept += 1;
                report.kept_ids.push(id);
            }
            continue;
        }
        // A uid with no row but with versions is a document that a person deleted. `create` checks the folder and the
        // limit before it checks the uid, so the seed must know it before it makes the folder.
        match target.history(&d.doc.key(), None, 1).await {
            Ok(list) if !list.is_empty() => report.deleted += 1,
            Ok(_) | Err(StoreError::NotFound) => to_create.push(d),
            Err(e) => return Err(from_store(&e, &id)),
        }
    }
    Ok(to_create)
}

/// The error of the seed for an error of the store while it reads.
fn from_store(e: &StoreError, what: &str) -> SeedError {
    match e {
        StoreError::Unavailable(m) => SeedError::Unavailable(m.clone()),
        other => refused(format!("the store refused {what}: {other}")),
    }
}

/// The error of the seed for a create of the document `what` of the kind `kind`.
fn from_create(e: &StoreError, kind: DocKind, what: &str) -> SeedError {
    match e {
        StoreError::Unavailable(m) => SeedError::Unavailable(m.clone()),
        StoreError::Full => {
            let limit = match kind {
                DocKind::Dashboard => format!("MAX_DASHBOARDS ({MAX_DASHBOARDS})"),
                DocKind::Alert => format!("MAX_ALERTS ({MAX_ALERTS})"),
            };
            refused(format!("the store is full: {limit}; the seed cannot create {what}"))
        }
        other => refused(format!("the store refused {what}: {other}")),
    }
}

/// What a create gives to the report.
enum Created {
    /// A new version 1.
    Written,
    /// The same document exists with the same `save_id`, or with the same content.
    Same,
    /// A person made the uid since the plan.
    Kept,
    /// The folder is gone since the plan: plan again.
    FolderGone,
}

/// Makes one document. `Exists` and `Replayed` are not errors.
async fn create_one<T: Store, D: StoreDocument>(target: &T, d: &SeedDoc<D>) -> Result<Created, SeedError> {
    let uid = d.doc.uid().as_str();
    let what = format!("{} {uid}", kind_text(D::KIND));
    let meta = write_meta(D::KIND, uid, d.doc.etag(), &d.file);
    match target.create(&d.folder, &*d.doc, VersionKind::Create, &meta).await {
        Ok(saved) => Ok(if saved.outcome == Outcome::Written { Created::Written } else { Created::Same }),
        Err(StoreError::Exists { .. }) => Ok(Created::Kept),
        Err(StoreError::FolderNotFound) => Ok(Created::FolderGone),
        Err(e) => Err(from_create(&e, D::KIND, &what)),
    }
}

/// Makes each missing document of a list. `created` keeps the ids that this run made.
async fn create_all<T: Store, D: StoreDocument>(
    target: &T,
    list: &[&SeedDoc<D>],
    report: &mut SeedReport,
    created: &mut BTreeSet<String>,
) -> Result<bool, SeedError> {
    let mut folder_gone = false;
    for d in list {
        let id = format!("{}:{}", kind_text(D::KIND), d.doc.uid());
        match create_one(target, d).await? {
            Created::Written => {
                report.created += 1;
                created.insert(id);
            }
            Created::Same => {
                report.unchanged += 1;
                created.insert(id);
            }
            Created::Kept => {
                report.kept += 1;
                report.kept_ids.push(id);
            }
            Created::FolderGone => folder_gone = true,
        }
    }
    Ok(folder_gone)
}

/// One pass of the seed: read the store, plan, then make the folders and the documents. It gives `true` when a
/// folder was gone at a create, so the caller plans again.
async fn pass<T: Store>(
    target: &T,
    files: &SeedFiles,
    report: &mut SeedReport,
    created: &mut BTreeSet<String>,
) -> Result<bool, SeedError> {
    let snapshot = target.load().await.map_err(|e| from_store(&e, "the read of the store"))?;
    let held = |entries: Vec<(&hune_store::Uid, &Etag, &FolderId)>| -> BTreeMap<String, Held> {
        entries
            .into_iter()
            .map(|(uid, etag, folder)| (uid.as_str().to_owned(), Held { etag: *etag, folder: folder.clone() }))
            .collect()
    };
    let held_dashboards = held(snapshot.entries.iter().map(|e| (e.uid(), e.etag(), e.folder())).collect());
    let held_alerts = held(snapshot.alerts.iter().map(|e| (e.uid(), e.etag(), e.folder())).collect());
    let titles: BTreeMap<&FolderId, Option<&str>> = snapshot
        .folders
        .iter()
        .map(|f| match f {
            FolderState::Valid(r) => (&r.id, Some(r.title.as_str())),
            FolderState::Invalid { id, .. } => (id, None),
        })
        .collect();
    let plan = Plan {
        dashboards: classify(target, &files.dashboards, &held_dashboards, created, report).await?,
        alerts: classify(target, &files.alerts, &held_alerts, created, report).await?,
    };
    // A folder that exists with another title is kept. A folder is made only for a document that the seed makes, so a
    // folder that a person emptied and deleted does not come back empty.
    let mut needed: BTreeSet<&FolderId> = BTreeSet::new();
    needed.extend(plan.dashboards.iter().map(|d| &d.folder));
    needed.extend(plan.alerts.iter().map(|d| &d.folder));
    for f in &files.folders {
        if let Some(Some(title)) = titles.get(&f.id)
            && *title != f.title.as_str()
        {
            report.kept += 1;
            report.kept_ids.push(format!("folder:{}", f.id));
        }
    }
    for f in &files.folders {
        if f.id.is_root() || titles.contains_key(&f.id) || !needed.contains(&f.id) {
            continue;
        }
        match target.create_folder(&f.id, &f.title).await {
            Ok(()) => report.folders_created += 1,
            // A replica made it first.
            Err(StoreError::Exists { .. }) => {}
            Err(StoreError::Full) => {
                return Err(refused(format!(
                    "the store is full: MAX_FOLDERS ({MAX_FOLDERS}); the seed cannot create folder {}",
                    f.id
                )));
            }
            Err(e) => return Err(from_create(&e, DocKind::Dashboard, &format!("folder {}", f.id))),
        }
    }
    let gone_d = create_all(target, &plan.dashboards, report, created).await?;
    let gone_a = create_all(target, &plan.alerts, report, created).await?;
    Ok(gone_d || gone_a)
}

/// Makes in the store the folders, dashboards and alerts of the seed that the store never held. A folder that a
/// person deleted during the seed gives one new plan. A second one stops the start.
///
/// # Errors
///
/// [`SeedError::Unavailable`] for a store that does not answer: the caller waits and calls again. The files are not
/// read again. [`SeedError::Refused`] for the other faults.
pub(crate) async fn apply<T: Store>(target: &T, files: &SeedFiles) -> Result<SeedReport, SeedError> {
    let mut created = BTreeSet::new();
    let mut carried = SeedReport::default();
    for round in 0..2 {
        let mut report = SeedReport::default();
        let again = pass(target, files, &mut report, &mut created).await?;
        // The counts of what this run made stay when a pass plans again.
        report.created += carried.created;
        report.folders_created += carried.folders_created;
        if !again {
            report.kept_ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            report.kept_ids.dedup();
            return Ok(report);
        }
        if round == 1 {
            break;
        }
        carried = SeedReport { created: report.created, folders_created: report.folders_created, ..carried };
    }
    Err(refused("a folder was deleted two times during the seed; start again"))
}

#[cfg(test)]
mod tests;

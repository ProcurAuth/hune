// SPDX-License-Identifier: MIT OR Apache-2.0
//! The stores of the process (5.42): the primary store and the read-only stores behind one `Store`.
//!
//! One member of [`Stores`] is a volume or the PostgreSQL store. The primary member is the only one that accepts
//! writes: a write that targets another member gives `StoreError::ReadOnly`. The first load checks the start rules of
//! 5.43. After the start, the poll of a volume keeps the last valid state of a file that becomes invalid (5.44).
//!
//! The rules hold for both kinds of document (22.12). A uid is unique across the stores in the name space of its kind
//! (22.9): the owner of a uid is kept for each kind.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::store::{
    AnyStore, Delta, EntryKey, EntryMark, EntryProbe, Exporter, FolderMark, FolderState, Importer, Marks, Problem,
    Snapshot, Store, StoreEvent,
};
use crate::types::{
    AlertEntry, AnyEntry, CatalogEntry, Current, DocKey, DocKind, DocName, Etag, FolderId, FolderTitle, Saved,
    StoreDocument, StoreError, Uid, ValidVersion, Version, VersionKind, VersionMeta, WriteMeta,
};

/// The key of a file of a volume of one kind: the kind, the uid and the place.
type KindKey = (DocKind, EntryKey);

/// The kind of a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKind {
    /// A volume store (5.9).
    Volume,
    /// The PostgreSQL store (5.23).
    Postgres,
}

impl StoreKind {
    /// The name for the log: `volume` or `postgres`.
    pub fn name(self) -> &'static str {
        match self {
            StoreKind::Volume => "volume",
            StoreKind::Postgres => "postgres",
        }
    }
}

/// What the process knows about one store, besides the store itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreInfo {
    /// The id of the store: the label of the volume, or `postgres`.
    pub id: String,
    /// The kind.
    pub kind: StoreKind,
    /// The name of the root folder in the page. `None` for the primary store.
    pub title: Option<String>,
    /// True for the primary store.
    pub primary: bool,
}

impl StoreInfo {
    /// The name of the store in a message: the block of the configuration.
    pub fn shown(&self) -> String {
        match self.kind {
            StoreKind::Volume => format!("storage.volume \"{}\"", self.id),
            StoreKind::Postgres => "storage.postgres".to_owned(),
        }
    }
}

/// One store to put in [`Stores`].
#[derive(Debug, Clone)]
pub struct StoreSpec {
    /// The description.
    pub info: StoreInfo,
    /// The directory of a volume, for the messages.
    pub path: Option<PathBuf>,
    /// The period of the poll of this store.
    pub interval: Duration,
    /// The store. A store that is not the primary MUST be opened read-only when it is a volume.
    pub store: AnyStore,
}

/// The counts of one store after the first load, for the log line `store.loaded`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberReport {
    /// The description of the store.
    pub info: StoreInfo,
    /// Valid folders.
    pub folders: usize,
    /// Valid dashboards.
    pub dashboards: usize,
    /// Valid alerts.
    pub alerts: usize,
    /// Invalid entries of both kinds and invalid folders.
    pub invalid: usize,
}

/// A start rule that the first load found broken (5.43). The text names the store, the file and the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartIssue(pub String);

impl std::fmt::Display for StartIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

struct Member {
    info: StoreInfo,
    path: Option<PathBuf>,
    interval: Duration,
    store: AnyStore,
}

#[derive(Default)]
struct State {
    folder_owner: BTreeMap<FolderId, usize>,
    /// The store of each uid of each kind (22.9, 22.12).
    uid_owner: BTreeMap<DocKey, usize>,
    /// The snapshot of the checked first load. `Store::load` takes it one time.
    first: Option<Snapshot>,
    /// The next poll of each member.
    due: Vec<Option<Instant>>,
    /// The last valid entry of each dashboard file of a volume.
    known_entries: BTreeMap<EntryKey, Arc<CatalogEntry>>,
    /// The last valid entry of each alert file of a volume.
    known_alerts: BTreeMap<EntryKey, Arc<AlertEntry>>,
    /// The last valid state of each folder of a volume.
    known_folders: BTreeMap<FolderId, FolderState>,
    /// The entries of a volume that show their last valid state because the file is not valid now (5.44). The value is
    /// the etag of the invalid file that the log already reported.
    stale: BTreeMap<KindKey, Etag>,
    /// The files of a volume that are not valid and have no last valid state: the catalog has no entry for them.
    rejected: BTreeMap<KindKey, Etag>,
    /// The folders of a volume that show their last valid state, or that the catalog does not have.
    bad_folders: BTreeSet<FolderId>,
    events: Vec<StoreEvent>,
}

struct Inner {
    members: Vec<Member>,
    primary: Option<usize>,
    state: Mutex<State>,
}

/// The stores of the process. A clone shares the state.
#[derive(Clone)]
pub struct Stores {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Stores {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ids: Vec<&str> = self.inner.members.iter().map(|m| m.info.id.as_str()).collect();
        f.debug_struct("Stores").field("stores", &ids).field("primary", &self.primary_id()).finish()
    }
}

fn reasons(errors: &[crate::types::ValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

// The texts of the start rules of 5.43. `open_checked` (the start) and `check_files` (13.19a) use the same texts.

/// 5.43 item 2: a folder file of a volume that is not valid.
fn folder_file_fault(shown: &str, root: &str, id: &FolderId, reason: &str) -> StartIssue {
    StartIssue(format!("{shown}: the folder file {root}/{id}/_folder.json is not valid: {reason}"))
}

/// 5.43 item 2: a dashboard file or an alert file of a volume that is not valid. `file` is the path relative to the
/// root.
fn file_fault(shown: &str, root: &str, file: &str, reason: &str) -> StartIssue {
    StartIssue(format!("{shown}: the file {root}/{file} is not valid: {reason}"))
}

/// 5.43 item 3: a read-only store with no dashboard and no alert.
fn empty_store_fault(shown: &str) -> StartIssue {
    StartIssue(format!("{shown} is a read-only store and has no dashboard and no alert"))
}

/// 5.43 item 4: a folder id in two stores.
fn folder_twice_fault(id: &FolderId, first: &str, second: &str) -> StartIssue {
    StartIssue(format!("the folder id \"{id}\" is in the store \"{first}\" and in the store \"{second}\""))
}

/// 5.43 item 5: a uid of one kind in two stores, with the folder of each place.
fn uid_twice_fault(key: &DocKey, first: (&str, &FolderId), second: (&str, &FolderId)) -> StartIssue {
    StartIssue(format!(
        "the {} uid \"{}\" is in the store \"{}\" (folder \"{}\") and in the store \"{}\" (folder \"{}\")",
        key.kind, key.uid, first.0, first.1, second.0, second.1
    ))
}

/// 5.43 item 6: a folder of the primary store with the title of a read-only store.
fn title_fault(title: &str, store: &StoreInfo) -> StartIssue {
    StartIssue(format!(
        "the folder \"{title}\" of the primary store has the title of the read-only store \"{}\" ({}.title); give another name",
        store.id,
        store.shown()
    ))
}

/// The faults that `check-files` finds in the stores (13.19a). Each text is the text of the start for the same fault
/// (5.43). A file with several errors gives one fault for each error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFaults {
    /// The faults of each store, in the order of the stores: a store that cannot be read, or the faults of its files
    /// in the byte order of their paths relative to the root, then item 3 of 5.43.
    pub stores: Vec<Vec<StartIssue>>,
    /// The faults across the stores: the items 4, 5 and 6 of 5.43, in this order.
    pub across: Vec<StartIssue>,
}

/// The last valid entries of the volume files of the kind `D` in the state.
trait KnownOf: StoreDocument {
    fn known(st: &mut State) -> &mut BTreeMap<EntryKey, Arc<CatalogEntry<Self>>>;
}

impl KnownOf for crate::types::CanonicalDocument {
    fn known(st: &mut State) -> &mut BTreeMap<EntryKey, Arc<CatalogEntry<Self>>> {
        &mut st.known_entries
    }
}

impl KnownOf for crate::types::CanonicalAlert {
    fn known(st: &mut State) -> &mut BTreeMap<EntryKey, Arc<CatalogEntry<Self>>> {
        &mut st.known_alerts
    }
}

/// The counts of one store at the first load, and the first start rule that the entries of one kind break.
#[derive(Default)]
struct Counted {
    valid: usize,
    invalid: usize,
}

/// The owner of a uid of each kind across the stores at the first load: the store and the place.
type FirstOwners = BTreeMap<DocKey, (usize, FolderId)>;

impl Stores {
    /// Makes the stores. It reads nothing. At most one spec is the primary.
    pub fn new(specs: Vec<StoreSpec>) -> Stores {
        let primary = specs.iter().position(|s| s.info.primary);
        let members: Vec<Member> = specs
            .into_iter()
            .map(|s| Member { info: s.info, path: s.path, interval: s.interval, store: s.store })
            .collect();
        let state = State { due: vec![None; members.len()], ..State::default() };
        Stores { inner: Arc::new(Inner { members, primary, state: Mutex::new(state) }) }
    }

    /// Makes the stores of one primary store: the process of a command line that works on one store.
    pub fn single(store: AnyStore, id: &str, kind: StoreKind) -> Stores {
        let interval = store.poll_interval();
        Stores::new(vec![StoreSpec {
            info: StoreInfo { id: id.to_owned(), kind, title: None, primary: true },
            path: None,
            interval,
            store,
        }])
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn member(&self, i: usize) -> &Member {
        &self.inner.members[i]
    }

    /// The description of each store, in the order of the configuration.
    pub fn infos(&self) -> Vec<&StoreInfo> {
        self.inner.members.iter().map(|m| &m.info).collect()
    }

    /// The id of the primary store, or `None` when no store accepts writes.
    pub fn primary_id(&self) -> Option<&str> {
        self.inner.primary.map(|i| self.inner.members[i].info.id.as_str())
    }

    /// The primary store, or `None`.
    pub fn primary(&self) -> Option<&AnyStore> {
        self.inner.primary.map(|i| &self.inner.members[i].store)
    }

    /// The titles of the read-only stores: the names of their root folders.
    pub fn read_only_titles(&self) -> Vec<&str> {
        self.inner.members.iter().filter(|m| !m.info.primary).filter_map(|m| m.info.title.as_deref()).collect()
    }

    /// The store that holds a folder, or `None` when the folder is not in the catalog.
    pub fn store_of_folder(&self, folder: &FolderId) -> Option<&StoreInfo> {
        let i = *self.state().folder_owner.get(folder)?;
        Some(&self.member(i).info)
    }

    /// The store that holds a document, or `None` when the uid is not in the catalog. A `Uid` names a dashboard.
    pub fn store_of_uid<K: DocName>(&self, uid: &K) -> Option<&StoreInfo> {
        let i = *self.state().uid_owner.get(&uid.key())?;
        Some(&self.member(i).info)
    }

    /// True when a write to this folder is refused because its store is read-only. A folder that is not in the
    /// catalog, and the root, belong to no store. With a primary store they are not refused here: the write finds
    /// that the folder does not exist, or goes to the primary store. With no primary store, nothing accepts a write.
    pub fn folder_is_read_only(&self, folder: &FolderId) -> bool {
        match self.store_of_folder(folder) {
            Some(s) => !s.primary,
            None => self.inner.primary.is_none(),
        }
    }

    /// The same as [`Stores::folder_is_read_only`] for the text of the API: the id of a folder, or `_root` for the
    /// dashboards with no folder. A text that is not a folder id is not refused here.
    pub fn folder_text_is_read_only(&self, text: &str) -> bool {
        let folder =
            if text == hune_core::ids::ROOT_FOLDER_TEXT { Ok(FolderId::root()) } else { FolderId::parse(text) };
        folder.is_ok_and(|f| self.folder_is_read_only(&f))
    }

    /// True when a write to this document is refused because its store is read-only. A document that is not in
    /// the catalog is refused only when no store is the primary store. A `Uid` names a dashboard.
    pub fn uid_is_read_only<K: DocName>(&self, uid: &K) -> bool {
        match self.store_of_uid(uid) {
            Some(s) => !s.primary,
            None => self.inner.primary.is_none(),
        }
    }

    /// True when the document shows its last valid state because its file is not valid now (5.44). A `Uid` names a
    /// dashboard.
    pub fn is_stale<K: DocName>(&self, uid: &K) -> bool {
        let st = self.state();
        if !st.uid_owner.contains_key(&uid.key()) {
            return false;
        }
        st.stale.keys().any(|(kind, (u, _))| *kind == uid.kind() && u == uid.uid())
    }

    /// For each volume, the number of files that are not valid now: the stale entries, the files with no last valid
    /// state and the folders. The ids come in the order of the configuration.
    pub fn invalid_files(&self) -> Vec<(String, usize)> {
        let st = self.state();
        let mut counts = vec![0usize; self.inner.members.len()];
        let owner_of = |folder: &FolderId| st.folder_owner.get(folder).copied();
        // A file at the root of a volume has no folder: its store is the owner of its uid.
        for (kind, (uid, folder)) in st.stale.keys().chain(st.rejected.keys()) {
            let owner = if folder.is_root() {
                st.uid_owner.get(&DocKey { kind: *kind, uid: uid.clone() }).copied()
            } else {
                owner_of(folder)
            };
            if let Some(i) = owner {
                counts[i] += 1;
            }
        }
        for folder in &st.bad_folders {
            if let Some(i) = owner_of(folder) {
                counts[i] += 1;
            }
        }
        self.inner
            .members
            .iter()
            .enumerate()
            .filter(|(_, m)| m.info.kind == StoreKind::Volume)
            .map(|(i, m)| (m.info.id.clone(), counts[i]))
            .collect()
    }

    /// Takes the events that the stores hold for the log.
    pub fn drain_events(&self) -> Vec<StoreEvent> {
        let mut out: Vec<StoreEvent> = Vec::new();
        for m in &self.inner.members {
            out.extend(m.store.drain_events());
        }
        out.extend(std::mem::take(&mut self.state().events));
        out
    }

    /// The name of the backend for the log: the name of the primary store, or `volume` and `postgres` joined when
    /// there is no primary store.
    pub fn backend_name(&self) -> &'static str {
        match self.inner.primary {
            Some(i) => self.inner.members[i].store.backend_name(),
            None => "none",
        }
    }

    /// The period of the poller: the shortest period of the stores.
    pub fn poll_interval(&self) -> Duration {
        self.inner.members.iter().map(|m| m.interval).min().unwrap_or(Duration::from_secs(5))
    }

    /// The number of versions that the primary store validated for a restore (tests only).
    #[doc(hidden)]
    pub fn restore_checks(&self) -> u64 {
        self.primary().map_or(0, AnyStore::restore_checks)
    }

    /// Reads each store one time and checks the start rules of 5.43. The result gives the counts of each store for
    /// the log. The next call of `Store::load` gives the same state without a second read.
    pub async fn open_checked(&self) -> Result<Vec<MemberReport>, StartIssue> {
        let mut snapshots = Vec::with_capacity(self.inner.members.len());
        for m in &self.inner.members {
            let snap = m.store.load().await.map_err(|e| StartIssue(format!("{}: {e}", m.info.shown())))?;
            snapshots.push(snap);
        }
        let mut reports = Vec::new();
        let mut st = self.state();
        let mut folder_owner: BTreeMap<FolderId, usize> = BTreeMap::new();
        let mut uid_owner: FirstOwners = BTreeMap::new();
        for (i, (m, snap)) in self.inner.members.iter().zip(&snapshots).enumerate() {
            let shown = m.info.shown();
            let root = m.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
            let mut folders = 0;
            let mut invalid = 0;
            for f in &snap.folders {
                match f {
                    FolderState::Valid(_) => folders += 1,
                    FolderState::Invalid { id, errors } => {
                        invalid += 1;
                        if m.info.kind == StoreKind::Volume {
                            return Err(folder_file_fault(&shown, &root, id, &reasons(errors)));
                        }
                    }
                }
                if let Some(&other) = folder_owner.get(f.id()) {
                    return Err(folder_twice_fault(f.id(), &self.member(other).info.id, &m.info.id));
                }
                folder_owner.insert(f.id().clone(), i);
            }
            let dashboards = self.count_first(i, &snap.entries, &mut uid_owner)?;
            let alerts = self.count_first(i, &snap.alerts, &mut uid_owner)?;
            invalid += dashboards.invalid + alerts.invalid;
            if !m.info.primary && dashboards.valid + alerts.valid + invalid == 0 {
                return Err(empty_store_fault(&shown));
            }
            reports.push(MemberReport {
                info: m.info.clone(),
                folders,
                dashboards: dashboards.valid,
                alerts: alerts.valid,
                invalid,
            });
        }
        // The title of a read-only store is the name of a root folder: no folder of the primary store has it.
        if let Some(p) = self.inner.primary {
            for f in &snapshots[p].folders {
                let FolderState::Valid(r) = f else { continue };
                for m in self.inner.members.iter().filter(|m| !m.info.primary) {
                    if m.info.title.as_deref() == Some(r.title.as_str()) {
                        return Err(title_fault(r.title.as_str(), &m.info));
                    }
                }
            }
        }
        let merged = merge(snapshots);
        for (k, v) in &folder_owner {
            st.folder_owner.insert(k.clone(), *v);
        }
        for (k, (v, _)) in &uid_owner {
            st.uid_owner.insert(k.clone(), *v);
        }
        self.note_known(&mut st, &merged.entries);
        self.note_known(&mut st, &merged.alerts);
        for f in &merged.folders {
            let owner = st.folder_owner.get(f.id()).copied();
            if owner.is_some_and(|o| self.member(o).info.kind == StoreKind::Volume) {
                st.known_folders.insert(f.id().clone(), f.clone());
            }
        }
        let now = Instant::now();
        for (i, m) in self.inner.members.iter().enumerate() {
            st.due[i] = Some(now + m.interval);
        }
        st.first = Some(merged);
        Ok(reports)
    }

    /// Counts the entries of one kind of the store `i` at the first load, and checks two start rules of 5.43: a file of
    /// a volume that is not valid (item 2, 22.12 item 2), and a uid of the kind in two stores (item 5).
    fn count_first<D: StoreDocument>(
        &self,
        i: usize,
        entries: &[Arc<CatalogEntry<D>>],
        uid_owner: &mut FirstOwners,
    ) -> Result<Counted, StartIssue> {
        let m = self.member(i);
        let root = m.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let mut out = Counted::default();
        for e in entries {
            match &**e {
                CatalogEntry::Valid { .. } => out.valid += 1,
                CatalogEntry::Invalid { uid, folder, errors, .. } => {
                    out.invalid += 1;
                    if m.info.kind == StoreKind::Volume {
                        let file = crate::types::document_file(D::KIND, folder, uid);
                        return Err(file_fault(&m.info.shown(), &root, &file, &reasons(errors)));
                    }
                }
            }
            let key = DocKey { kind: D::KIND, uid: e.uid().clone() };
            if let Some((other, other_folder)) = uid_owner.get(&key) {
                // The same uid in two folders of one store is an error of the data of that store (5.10).
                if *other != i {
                    return Err(uid_twice_fault(
                        &key,
                        (&self.member(*other).info.id, other_folder),
                        (&m.info.id, e.folder()),
                    ));
                }
            } else {
                uid_owner.insert(key, (i, e.folder().clone()));
            }
        }
        Ok(out)
    }

    /// Reads each store one time and lists each fault of the start rules 2 to 6 of 5.43, for `check-files` (13.19a).
    /// The start stops at the first fault; this function goes on and lists all of them. It keeps nothing: the stores
    /// stay as before the call, and a later `open_checked` reads them again.
    ///
    /// A store that cannot be read gives one fault, and the checks across the stores skip it. Item 2 gives one fault for
    /// each error of a file, and the files of a store come in the byte order of their paths relative to the root.
    pub async fn check_files(&self) -> FileFaults {
        let mut out = FileFaults::default();
        let mut snapshots: Vec<Option<Snapshot>> = Vec::with_capacity(self.inner.members.len());
        for m in &self.inner.members {
            match m.store.load().await {
                Ok(snap) => {
                    out.stores.push(file_faults_of(m, &snap));
                    snapshots.push(Some(snap));
                }
                Err(e) => {
                    out.stores.push(vec![StartIssue(format!("{}: {e}", m.info.shown()))]);
                    snapshots.push(None);
                }
            }
        }
        let loaded: Vec<(usize, &Snapshot)> =
            snapshots.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s))).collect();
        // Item 4: a folder id in two stores.
        let mut folder_owner: BTreeMap<&FolderId, usize> = BTreeMap::new();
        for (i, snap) in &loaded {
            for f in &snap.folders {
                match folder_owner.get(f.id()) {
                    Some(&first) => {
                        out.across.push(folder_twice_fault(
                            f.id(),
                            &self.member(first).info.id,
                            &self.member(*i).info.id,
                        ));
                    }
                    None => {
                        folder_owner.insert(f.id(), *i);
                    }
                }
            }
        }
        // Item 5: a uid of one kind in two stores. A uid twice in one store is a fault of item 2 (5.10).
        let mut uid_owner: FirstOwners = BTreeMap::new();
        for (i, snap) in &loaded {
            out.across.extend(self.uids_twice(*i, &snap.entries, &mut uid_owner));
            out.across.extend(self.uids_twice(*i, &snap.alerts, &mut uid_owner));
        }
        // Item 6: a folder of the primary store with the title of a read-only store.
        if let Some(p) = self.inner.primary
            && let Some(snap) = &snapshots[p]
        {
            for f in &snap.folders {
                let FolderState::Valid(r) = f else { continue };
                for m in self.inner.members.iter().filter(|m| !m.info.primary) {
                    if m.info.title.as_deref() == Some(r.title.as_str()) {
                        out.across.push(title_fault(r.title.as_str(), &m.info));
                    }
                }
            }
        }
        out
    }

    /// The faults of item 5 of 5.43 for the entries of one kind of the store `i`, as `count_first` finds them.
    fn uids_twice<D: StoreDocument>(
        &self,
        i: usize,
        entries: &[Arc<CatalogEntry<D>>],
        uid_owner: &mut FirstOwners,
    ) -> Vec<StartIssue> {
        let mut out = Vec::new();
        for e in entries {
            let key = DocKey { kind: D::KIND, uid: e.uid().clone() };
            match uid_owner.get(&key) {
                Some((other, other_folder)) if *other != i => out.push(uid_twice_fault(
                    &key,
                    (&self.member(*other).info.id, other_folder),
                    (&self.member(i).info.id, e.folder()),
                )),
                Some(_) => {}
                None => {
                    uid_owner.insert(key, (i, e.folder().clone()));
                }
            }
        }
        out
    }

    /// Keeps the valid entries of the volumes as their last valid state (5.44).
    fn note_known<D: KnownOf>(&self, st: &mut State, entries: &[Arc<CatalogEntry<D>>]) {
        for e in entries {
            let owner = st.uid_owner.get(&DocKey { kind: D::KIND, uid: e.uid().clone() }).copied();
            if owner.is_some_and(|o| self.member(o).info.kind == StoreKind::Volume) {
                D::known(st).insert((e.uid().clone(), e.folder().clone()), e.clone());
            }
        }
    }

    /// The marks of the items of one store.
    fn marks_of(&self, st: &State, marks: &Marks, i: usize) -> Marks {
        let mut sub = Marks::empty();
        for (id, mark) in &marks.folders {
            if st.folder_owner.get(id) == Some(&i) {
                sub.folders.insert(id.clone(), mark.clone());
            }
        }
        for kind in [DocKind::Dashboard, DocKind::Alert] {
            for (key, mark) in marks.of_kind(kind) {
                // A dashboard without a folder belongs to the store that holds its uid. So does an alert file at the
                // root of a volume, which is not valid (22.10).
                let owner = if key.1.is_root() {
                    st.uid_owner.get(&DocKey { kind, uid: key.0.clone() })
                } else {
                    st.folder_owner.get(&key.1)
                };
                if owner == Some(&i) {
                    sub.of_kind_mut(kind).insert(key.clone(), mark.clone());
                }
            }
        }
        sub
    }

    /// The store of a uid for a read: the owner, or the primary store when the uid is not in the catalog (a deleted
    /// document has history in the primary store).
    fn route_uid<K: DocName>(&self, uid: &K) -> Option<usize> {
        let owner = self.state().uid_owner.get(&uid.key()).copied();
        owner.or(self.inner.primary)
    }

    /// The store of a uid for a write. `ReadOnly` when the store is not the primary store.
    fn write_uid<K: DocName>(&self, uid: &K) -> Result<&AnyStore, StoreError> {
        let Some(p) = self.inner.primary else { return Err(StoreError::ReadOnly) };
        match self.state().uid_owner.get(&uid.key()) {
            Some(&o) if o != p => Err(StoreError::ReadOnly),
            _ => Ok(&self.member(p).store),
        }
    }

    /// The store of a folder for a write. `ReadOnly` when the store is not the primary store.
    fn write_folder(&self, folder: &FolderId) -> Result<&AnyStore, StoreError> {
        let Some(p) = self.inner.primary else { return Err(StoreError::ReadOnly) };
        match self.state().folder_owner.get(folder) {
            Some(&o) if o != p => Err(StoreError::ReadOnly),
            _ => Ok(&self.member(p).store),
        }
    }

    fn note_uid<K: DocName>(&self, uid: &K) {
        if let Some(p) = self.inner.primary {
            self.state().uid_owner.entry(uid.key()).or_insert(p);
        }
    }

    fn note_folder(&self, folder: &FolderId) {
        // The root is not a folder: no store owns it.
        if folder.is_root() {
            return;
        }
        if let Some(p) = self.inner.primary {
            self.state().folder_owner.entry(folder.clone()).or_insert(p);
        }
    }

    /// Refuses a title that a read-only store uses as the name of its root folder.
    fn check_title(&self, title: &FolderTitle) -> Result<(), StoreError> {
        if self.read_only_titles().iter().any(|t| *t == title.as_str()) {
            return Err(StoreError::Exists { folder: None });
        }
        Ok(())
    }

    /// Keeps the last valid state of the files of a volume that are not valid now (5.44).
    fn filter_volume_delta(&self, st: &mut State, i: usize, d: &mut Delta) {
        let m = self.member(i);
        let root = m.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        d.entries = self.keep_last_valid(st, i, &root, std::mem::take(&mut d.entries), &d.removed_entries);
        d.alerts = self.keep_last_valid(st, i, &root, std::mem::take(&mut d.alerts), &d.removed_alerts);
        let mut folders = Vec::with_capacity(d.folders.len());
        for f in std::mem::take(&mut d.folders) {
            match &f {
                FolderState::Valid(_) => {
                    st.bad_folders.remove(f.id());
                    st.known_folders.insert(f.id().clone(), f.clone());
                    folders.push(f);
                }
                FolderState::Invalid { id, errors } => {
                    let first = st.bad_folders.insert(id.clone());
                    if first {
                        st.events.push(StoreEvent::RescanRejected {
                            store: m.info.id.clone(),
                            path: format!("{root}/{id}/_folder.json"),
                            reason: reasons(errors),
                        });
                    }
                    if let Some(good) = st.known_folders.get(id).cloned() {
                        folders.push(good);
                    }
                }
            }
        }
        d.folders = folders;
        for id in &d.removed_folders {
            st.bad_folders.remove(id);
            st.known_folders.remove(id);
        }
    }

    /// The entries of one kind of a poll of a volume, with the last valid state of each file that is not valid now
    /// (5.44, 22.12 item 5). A file with no last valid state gives no entry.
    fn keep_last_valid<D: KnownOf>(
        &self,
        st: &mut State,
        i: usize,
        root: &str,
        changed: Vec<Arc<CatalogEntry<D>>>,
        removed: &[EntryKey],
    ) -> Vec<Arc<CatalogEntry<D>>> {
        let m = self.member(i);
        let shown = m.info.shown();
        let mut entries = Vec::with_capacity(changed.len());
        for e in changed {
            let key = (e.uid().clone(), e.folder().clone());
            let kkey = (D::KIND, key.clone());
            match &*e {
                CatalogEntry::Valid { .. } => {
                    st.stale.remove(&kkey);
                    st.rejected.remove(&kkey);
                    D::known(st).insert(key, e.clone());
                    entries.push(e);
                }
                CatalogEntry::Invalid { uid, folder, etag, errors } => {
                    let path = format!("{root}/{}", crate::types::document_file(D::KIND, folder, uid));
                    let reason = reasons(errors);
                    if let Some(good) = D::known(st).get(&key).cloned() {
                        if st.stale.get(&kkey) != Some(etag) {
                            st.stale.insert(kkey, *etag);
                            st.events.push(StoreEvent::RescanRejected {
                                store: m.info.id.clone(),
                                path,
                                reason: format!("{reason}; the last valid state stays"),
                            });
                        }
                        entries.push(good);
                    } else if st.rejected.get(&kkey) != Some(etag) {
                        st.rejected.insert(kkey, *etag);
                        st.events.push(StoreEvent::RescanRejected {
                            store: m.info.id.clone(),
                            path,
                            reason: format!("{reason}; {shown} has no last valid state, so the file is ignored"),
                        });
                    }
                }
            }
        }
        for key in removed {
            let kkey = (D::KIND, key.clone());
            st.stale.remove(&kkey);
            st.rejected.remove(&kkey);
            D::known(st).remove(key);
        }
        entries
    }

    /// Drops what a store adds after the start and another store already holds: a folder id or a uid that exists in
    /// two stores (5.43).
    fn reject_clashes(&self, st: &mut State, i: usize, d: &mut Delta) {
        let m = self.member(i);
        let mut dropped_folders: BTreeSet<FolderId> = BTreeSet::new();
        d.folders.retain(|f| match st.folder_owner.get(f.id()) {
            Some(&o) if o != i => {
                dropped_folders.insert(f.id().clone());
                st.events.push(StoreEvent::RescanRejected {
                    store: m.info.id.clone(),
                    path: f.id().to_string(),
                    reason: format!("the folder id is in the store \"{}\"", self.member(o).info.id),
                });
                false
            }
            _ => true,
        });
        self.drop_clashing_entries(st, i, &dropped_folders, &mut d.entries);
        self.drop_clashing_entries(st, i, &dropped_folders, &mut d.alerts);
        d.marks.folders.retain(|id, _| !dropped_folders.contains(id));
        for kind in [DocKind::Dashboard, DocKind::Alert] {
            d.marks.of_kind_mut(kind).retain(|key, _| {
                !dropped_folders.contains(&key.1)
                    && st.uid_owner.get(&DocKey { kind, uid: key.0.clone() }).is_none_or(|o| *o == i)
            });
        }
    }

    /// Drops the entries of one kind in a dropped folder, and the entries of a uid that another store holds.
    fn drop_clashing_entries<D: StoreDocument>(
        &self,
        st: &mut State,
        i: usize,
        dropped_folders: &BTreeSet<FolderId>,
        entries: &mut Vec<Arc<CatalogEntry<D>>>,
    ) {
        let m = self.member(i);
        entries.retain(|e| {
            if dropped_folders.contains(e.folder()) {
                return false;
            }
            match st.uid_owner.get(&DocKey { kind: D::KIND, uid: e.uid().clone() }) {
                Some(&o) if o != i => {
                    st.events.push(StoreEvent::RescanRejected {
                        store: m.info.id.clone(),
                        path: crate::types::document_file(D::KIND, e.folder(), e.uid()),
                        reason: format!("the uid is in the store \"{}\"", self.member(o).info.id),
                    });
                    false
                }
                _ => true,
            }
        });
    }
}

/// Merges the snapshots of the members into one, sorted.
/// The faults of one store for `check_files`: item 2 of 5.43 for each folder file and each file of a volume that is not
/// valid, one fault for each error, in the byte order of the paths relative to the root; then item 3 of 5.43.
fn file_faults_of(m: &Member, snap: &Snapshot) -> Vec<StartIssue> {
    let shown = m.info.shown();
    let root = m.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let mut files: Vec<(String, StartIssue)> = Vec::new();
    let mut each = |file: String, errors: &[crate::types::ValidationError], fault: &dyn Fn(&str) -> StartIssue| {
        if errors.is_empty() {
            files.push((file.clone(), fault("")));
        }
        for e in errors {
            files.push((file.clone(), fault(&e.to_string())));
        }
    };
    let volume = m.info.kind == StoreKind::Volume;
    let mut invalid = 0;
    for f in &snap.folders {
        if let FolderState::Invalid { id, errors } = f {
            invalid += 1;
            if volume {
                each(format!("{id}/_folder.json"), errors, &|reason| folder_file_fault(&shown, &root, id, reason));
            }
        }
    }
    let mut valid = 0;
    for e in &snap.entries {
        match &**e {
            CatalogEntry::Valid { .. } => valid += 1,
            CatalogEntry::Invalid { uid, folder, errors, .. } => {
                invalid += 1;
                if volume {
                    let file = crate::types::document_file(DocKind::Dashboard, folder, uid);
                    each(file.clone(), errors, &|reason| file_fault(&shown, &root, &file, reason));
                }
            }
        }
    }
    for e in &snap.alerts {
        match &**e {
            CatalogEntry::Valid { .. } => valid += 1,
            CatalogEntry::Invalid { uid, folder, errors, .. } => {
                invalid += 1;
                if volume {
                    let file = crate::types::document_file(DocKind::Alert, folder, uid);
                    each(file.clone(), errors, &|reason| file_fault(&shown, &root, &file, reason));
                }
            }
        }
    }
    // A stable sort: the errors of one file keep the order of their list.
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut out: Vec<StartIssue> = files.into_iter().map(|(_, fault)| fault).collect();
    if !m.info.primary && valid + invalid == 0 {
        out.push(empty_store_fault(&shown));
    }
    out
}

fn merge(snapshots: Vec<Snapshot>) -> Snapshot {
    let mut merged = Snapshot { folders: Vec::new(), entries: Vec::new(), alerts: Vec::new(), marks: Marks::empty() };
    for snap in snapshots {
        merged.folders.extend(snap.folders);
        merged.entries.extend(snap.entries);
        merged.alerts.extend(snap.alerts);
        merged.marks.folders.extend(snap.marks.folders);
        merged.marks.entries.extend(snap.marks.entries);
        merged.marks.alerts.extend(snap.marks.alerts);
    }
    merged.folders.sort_by(|a, b| a.id().cmp(b.id()));
    merged.entries.sort_by(|a, b| (a.uid(), a.folder()).cmp(&(b.uid(), b.folder())));
    merged.alerts.sort_by(|a, b| (a.uid(), a.folder()).cmp(&(b.uid(), b.folder())));
    merged
}

/// True when the folder is held by a store other than `primary`: its last valid state is not the business of a probe of
/// the primary store.
fn st_owner_is_other(owners: &BTreeMap<FolderId, usize>, id: &FolderId, primary: usize) -> bool {
    owners.get(id).is_some_and(|o| *o != primary)
}

impl Store for Stores {
    async fn load(&self) -> Result<Snapshot, StoreError> {
        let first = self.state().first.take();
        if let Some(snap) = first {
            return Ok(snap);
        }
        // No checked first load: read and merge, with no start rule.
        let mut owners: Vec<(usize, Snapshot)> = Vec::new();
        for (i, m) in self.inner.members.iter().enumerate() {
            owners.push((i, m.store.load().await?));
        }
        {
            let mut st = self.state();
            for (i, snap) in &owners {
                for f in &snap.folders {
                    st.folder_owner.insert(f.id().clone(), *i);
                }
                for e in &snap.entries {
                    st.uid_owner.insert(DocKey::dashboard(e.uid().clone()), *i);
                }
                for e in &snap.alerts {
                    st.uid_owner.insert(DocKey::alert(e.uid().clone()), *i);
                }
            }
        }
        Ok(merge(owners.into_iter().map(|(_, s)| s).collect()))
    }

    async fn poll(&self, marks: &Marks) -> Result<Delta, StoreError> {
        let now = Instant::now();
        let work: Vec<(usize, Marks)> = {
            let st = self.state();
            (0..self.inner.members.len())
                .filter(|i| st.due[*i].is_none_or(|t| now >= t))
                .map(|i| (i, self.marks_of(&st, marks, i)))
                .collect()
        };
        let mut results = Vec::with_capacity(work.len());
        for (i, sub) in &work {
            let d = self.member(*i).store.poll(sub).await?;
            results.push((*i, d));
        }
        let mut st = self.state();
        let mut out_marks = marks.clone();
        let mut out = Delta::unchanged(Marks::empty());
        for ((i, mut d), (_, old_sub)) in results.into_iter().zip(&work) {
            if self.member(i).info.kind == StoreKind::Volume {
                self.filter_volume_delta(&mut st, i, &mut d);
            }
            self.reject_clashes(&mut st, i, &mut d);
            for id in old_sub.folders.keys() {
                out_marks.folders.remove(id);
            }
            for kind in [DocKind::Dashboard, DocKind::Alert] {
                for key in old_sub.of_kind(kind).keys() {
                    out_marks.of_kind_mut(kind).remove(key);
                }
            }
            for id in &d.removed_folders {
                st.folder_owner.remove(id);
            }
            for f in &d.folders {
                st.folder_owner.insert(f.id().clone(), i);
            }
            for key in &d.removed_entries {
                st.uid_owner.remove(&DocKey::dashboard(key.0.clone()));
            }
            for key in &d.removed_alerts {
                st.uid_owner.remove(&DocKey::alert(key.0.clone()));
            }
            for e in &d.entries {
                st.uid_owner.insert(DocKey::dashboard(e.uid().clone()), i);
            }
            for e in &d.alerts {
                st.uid_owner.insert(DocKey::alert(e.uid().clone()), i);
            }
            out_marks.folders.extend(d.marks.folders);
            out_marks.entries.extend(d.marks.entries);
            out_marks.alerts.extend(d.marks.alerts);
            out.folders.extend(d.folders);
            out.removed_folders.extend(d.removed_folders);
            out.entries.extend(d.entries);
            out.removed_entries.extend(d.removed_entries);
            out.alerts.extend(d.alerts);
            out.removed_alerts.extend(d.removed_alerts);
            st.due[i] = Some(now + self.member(i).interval);
        }
        out.marks = out_marks;
        Ok(out)
    }

    async fn get<K: DocName>(&self, uid: &K) -> Result<Current, StoreError> {
        match self.route_uid(uid) {
            Some(i) => self.member(i).store.get(uid).await,
            None => Err(StoreError::NotFound),
        }
    }

    async fn raw_current<K: DocName>(&self, uid: &K, folder: &FolderId) -> Result<(Vec<u8>, Etag), StoreError> {
        let owner = self.state().folder_owner.get(folder).copied();
        match owner.or_else(|| self.route_uid(uid)) {
            Some(i) => self.member(i).store.raw_current(uid, folder).await,
            None => Err(StoreError::NotFound),
        }
    }

    async fn create<D: StoreDocument>(
        &self,
        folder: &FolderId,
        doc: &D,
        kind: VersionKind,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        let store = self.write_folder(folder)?;
        // A uid of another store is not free: the uid is unique across the stores in its name space (5.43, 22.12).
        let key = doc.key();
        if self.state().uid_owner.get(&key).is_some_and(|o| Some(*o) != self.inner.primary) {
            return Err(StoreError::Exists { folder: None });
        }
        let saved = store.create(folder, doc, kind, meta).await?;
        self.note_uid(&key);
        Ok(saved)
    }

    async fn save<D: StoreDocument>(
        &self,
        doc: &D,
        if_match: &Etag,
        expected_folder: &FolderId,
        kind: VersionKind,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.write_uid(&doc.key())?.save(doc, if_match, expected_folder, kind, meta).await
    }

    async fn move_to<K: DocName>(
        &self,
        uid: &K,
        folder: &FolderId,
        if_match: &Etag,
        expected_folder: &FolderId,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        let store = self.write_uid(uid)?;
        self.write_folder(folder)?;
        store.move_to(uid, folder, if_match, expected_folder, meta).await
    }

    async fn delete<K: DocName>(
        &self,
        uid: &K,
        if_match: &Etag,
        expected_folder: &FolderId,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.write_uid(uid)?.delete(uid, if_match, expected_folder, meta).await
    }

    async fn restore<K: DocName>(
        &self,
        uid: &K,
        version: u64,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        let saved = self.write_uid(uid)?.restore(uid, version, if_match, expected_folder, meta).await?;
        self.note_uid(uid);
        Ok(saved)
    }

    async fn history<K: DocName>(
        &self,
        uid: &K,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<VersionMeta>, StoreError> {
        // Only the primary store has history (5.42).
        let Some(p) = self.inner.primary else { return Ok(Vec::new()) };
        if self.uid_is_read_only(uid) {
            return Ok(Vec::new());
        }
        self.member(p).store.history(uid, before, limit).await
    }

    async fn version<K: DocName>(&self, uid: &K, version: u64) -> Result<Version, StoreError> {
        let Some(p) = self.inner.primary else { return Err(StoreError::VersionNotFound) };
        if self.uid_is_read_only(uid) {
            return Err(StoreError::VersionNotFound);
        }
        self.member(p).store.version(uid, version).await
    }

    async fn create_folder(&self, id: &FolderId, title: &FolderTitle) -> Result<(), StoreError> {
        let Some(p) = self.inner.primary else { return Err(StoreError::ReadOnly) };
        // The folder id is unique across the stores (5.43).
        if self.state().folder_owner.get(id).is_some_and(|o| *o != p) {
            return Err(StoreError::Exists { folder: None });
        }
        self.check_title(title)?;
        self.member(p).store.create_folder(id, title).await?;
        self.note_folder(id);
        Ok(())
    }

    async fn rename_folder(&self, id: &FolderId, title: &FolderTitle) -> Result<(), StoreError> {
        let store = self.write_folder(id)?;
        self.check_title(title)?;
        store.rename_folder(id, title).await
    }

    async fn delete_folder(&self, id: &FolderId) -> Result<(), StoreError> {
        self.write_folder(id)?.delete_folder(id).await
    }

    async fn export_begin(&self) -> Result<Exporter, StoreError> {
        match self.primary() {
            Some(s) => s.export_begin().await,
            None => Err(StoreError::ReadOnly),
        }
    }

    async fn import_begin(&self) -> Result<Importer, StoreError> {
        match self.primary() {
            Some(s) => s.import_begin().await,
            None => Err(StoreError::ReadOnly),
        }
    }

    async fn restore_valid<D: StoreDocument>(
        &self,
        version: &ValidVersion<D>,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        let key = version.document().key();
        let saved = self.write_uid(&key)?.restore_valid(version, if_match, expected_folder, meta).await?;
        self.note_uid(&key);
        Ok(saved)
    }

    async fn entry_probe<D: StoreDocument>(&self, uid: &Uid) -> Result<EntryProbe<D>, StoreError> {
        let key = DocKey { kind: D::KIND, uid: uid.clone() };
        let Some(i) = self.route_uid(&key) else { return Ok(EntryProbe { entries: Vec::new() }) };
        let probe = self.member(i).store.entry_probe::<D>(uid).await?;
        // An own write changes the last valid state of a volume: the next poll compares a file that is not valid with it.
        if self.member(i).info.kind == StoreKind::Volume {
            let entries: Vec<(Arc<CatalogEntry<D>>, EntryMark)> = probe.entries.clone();
            let mut st = self.state();
            forget_known(&mut st, D::KIND, uid);
            for (entry, _) in &entries {
                if matches!(**entry, CatalogEntry::Valid { .. }) {
                    remember_known(&mut st, entry);
                }
            }
        }
        Ok(probe)
    }

    async fn folder_probe(&self) -> Result<Vec<(FolderState, FolderMark)>, StoreError> {
        // Only the primary store changes with an own write.
        let Some(p) = self.inner.primary else { return Ok(Vec::new()) };
        let mut probe = self.member(p).store.folder_probe().await?;
        if self.member(p).info.kind == StoreKind::Volume {
            let mut st = self.state();
            let owners = st.folder_owner.clone();
            st.known_folders.retain(|id, _| st_owner_is_other(&owners, id, p));
            for (state, _) in &probe {
                if matches!(state, FolderState::Valid(_)) {
                    st.known_folders.insert(state.id().clone(), state.clone());
                    st.bad_folders.remove(state.id());
                }
            }
        }
        // The catalog replaces all its folders with the probe (`Catalog::refresh_folders`). So the probe also holds the
        // folders that each other store owns, with their marks: else they leave the catalog, with their documents, until
        // the next poll of their store. A folder file that is not valid now gives its last valid state, as a poll does.
        for i in (0..self.inner.members.len()).filter(|i| *i != p) {
            let Ok(other) = self.member(i).store.folder_probe().await else { continue };
            let st = self.state();
            for (state, mark) in other {
                if st.folder_owner.get(state.id()) != Some(&i) {
                    continue;
                }
                match state {
                    FolderState::Valid(_) => probe.push((state, mark)),
                    FolderState::Invalid { id, .. } => {
                        if let Some(good) = st.known_folders.get(&id) {
                            probe.push((good.clone(), mark));
                        }
                    }
                }
            }
        }
        Ok(probe)
    }

    async fn check_consistency(&self) -> Result<Vec<Problem>, StoreError> {
        match self.primary() {
            Some(s) => s.check_consistency().await,
            None => Ok(Vec::new()),
        }
    }
}

/// Forgets the last valid state of the files of one uid of one kind.
fn forget_known(st: &mut State, kind: DocKind, uid: &Uid) {
    match kind {
        DocKind::Dashboard => st.known_entries.retain(|k, _| k.0 != *uid),
        DocKind::Alert => st.known_alerts.retain(|k, _| k.0 != *uid),
    }
    st.stale.retain(|(k, (u, _)), _| *k != kind || u != uid);
    st.rejected.retain(|(k, (u, _)), _| *k != kind || u != uid);
}

/// Keeps a valid entry as the last valid state of its file. The kind of the entry gives the map.
fn remember_known<D: StoreDocument>(st: &mut State, entry: &Arc<CatalogEntry<D>>) {
    let key = (entry.uid().clone(), entry.folder().clone());
    match D::any_entry(entry.clone()) {
        AnyEntry::Dashboard(e) => st.known_entries.insert(key, e).map(|_| ()),
        AnyEntry::Alert(e) => st.known_alerts.insert(key, e).map(|_| ()),
    };
}

impl From<AnyStore> for Stores {
    fn from(store: AnyStore) -> Self {
        let kind = match store {
            AnyStore::Volume(_) => StoreKind::Volume,
            AnyStore::Postgres(_) => StoreKind::Postgres,
        };
        Stores::single(store, kind.name(), kind)
    }
}

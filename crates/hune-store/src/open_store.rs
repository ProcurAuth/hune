// SPDX-License-Identifier: MIT OR Apache-2.0
//! The store of the process (5.42, release 0.10.0): one store behind one `Store`.
//!
//! One instance has one store: a volume or the PostgreSQL store (`storage.volume` or `storage.postgres`). There is no
//! primary store, no store id and no store title. The wrapper adds to the one [`AnyStore`] what the process needs:
//!
//! - the flag `read_only` (`storage.read_only`): each write of the trait gives `StoreError::ReadOnly`, for both kinds
//!   of document, dashboard and alert;
//! - the last valid state of a file of a volume that is not valid now (5.44) and the count of such files;
//! - the checked first load (5.43) and `check-files` (13.19a).
//!
//! It replaces the multiplexer of the releases before 0.10.0. The owner maps, the clash rejection and `primary` are
//! gone.
//!
//! The methods `complete_status_toggles` and `complete_span_toggles` fill the toggles of an alert on a volume from the
//! history of the store (`state::toggles`). A PostgreSQL store does nothing: `AlertApi` already read them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::postgres::PgStore;
use crate::state::toggles::{span_toggles, status_toggles};
use crate::state::types::{SpanRows, StatusRows};
use crate::store::{
    AnyStore, Delta, EntryKey, EntryProbe, Exporter, FolderMark, FolderState, Importer, Marks, Problem, Snapshot,
    Store, StoreEvent,
};
use crate::types::{
    AlertEntry, AnyEntry, CatalogEntry, Current, DocKey, DocKind, DocName, Etag, FolderId, FolderTitle, Saved,
    StoreDocument, StoreError, Uid, ValidVersion, ValidationError, Version, VersionKind, VersionMeta, WriteMeta,
};

/// A start rule that the first load found broken (5.43). The text names the store, the file and the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartIssue(pub String);

impl std::fmt::Display for StartIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The counts of the store at the first load, for the log (5.43).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoreReport {
    /// Valid folders.
    pub folders: usize,
    /// Valid dashboards.
    pub dashboards: usize,
    /// Valid alerts.
    pub alerts: usize,
    /// Invalid entries of both kinds and invalid folders.
    pub invalid: usize,
}

/// The key of a file of a volume of one kind: the kind, the uid and the place.
type KindKey = (DocKind, EntryKey);

/// The size of a page of history that the toggles read.
const HISTORY_PAGE: u32 = 100;

#[derive(Default)]
struct State {
    /// The snapshot of the checked first load. `Store::load` takes it one time.
    first: Option<Snapshot>,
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
    store: AnyStore,
    path: Option<PathBuf>,
    interval: Duration,
    read_only: bool,
    state: Mutex<State>,
}

/// The store of the process. A clone shares the state.
#[derive(Clone)]
pub struct OpenStore {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for OpenStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenStore")
            .field("backend", &self.inner.store.backend_name())
            .field("read_only", &self.inner.read_only)
            .finish()
    }
}

fn reasons(errors: &[ValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

// The texts of the start rules of 5.43 that remain with one store. `open_checked` (the start) and `check_files`
// (13.19a) use the same texts.

/// 5.43 item 2: a folder file of a volume that is not valid.
fn folder_file_fault(shown: &str, root: &str, id: &FolderId, reason: &str) -> StartIssue {
    StartIssue(format!("{shown}: the folder file {root}/{id}/_folder.json is not valid: {reason}"))
}

/// 5.43 item 2: a dashboard file or an alert file of a volume that is not valid. `file` is the path relative to the
/// root.
fn file_fault(shown: &str, root: &str, file: &str, reason: &str) -> StartIssue {
    StartIssue(format!("{shown}: the file {root}/{file} is not valid: {reason}"))
}

/// 13.19a item 5: a valid file that a check of the save refuses. The start does not stop for it.
fn save_check_fault(shown: &str, root: &str, file: &str, reason: &str) -> StartIssue {
    StartIssue(format!("{shown}: the file {root}/{file} fails the save checks: {reason}"))
}

/// The checks of the save that read the configuration (7.18 for a dashboard, K3 of 22.5 for an alert). A valid stored
/// document is valid on each instance (4.3 item 5), so the start does not run them. `check-files` runs them with the
/// configuration of its file (13.19a item 5), so a file that the save would refuse gives a fault before the deploy.
pub trait SaveChecks: Sync {
    /// The errors that the save gives for this dashboard.
    fn dashboard(&self, doc: &crate::types::CanonicalDocument) -> Vec<ValidationError>;
    /// The errors that the save gives for this alert.
    fn alert(&self, alert: &crate::types::CanonicalAlert) -> Vec<ValidationError>;
}

/// 5.43 item 3: a read-only store with no dashboard and no alert.
fn empty_store_fault(shown: &str) -> StartIssue {
    StartIssue(format!("{shown} is a read-only store and has no dashboard and no alert"))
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

/// The counts of the entries of one kind at the first load.
#[derive(Default)]
struct Counted {
    valid: usize,
    invalid: usize,
}

impl OpenStore {
    /// Makes the wrapper of the store. It reads nothing. `path` is the root of a volume (for the text of the start
    /// faults), `None` for PostgreSQL. `interval` is the period of the poller. `read_only` is `storage.read_only`.
    pub fn new(store: AnyStore, path: Option<PathBuf>, interval: Duration, read_only: bool) -> OpenStore {
        OpenStore { inner: Arc::new(Inner { store, path, interval, read_only, state: Mutex::new(State::default()) }) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// True for a volume: only a volume has the stale tracking of 5.44.
    fn is_volume(&self) -> bool {
        matches!(self.inner.store, AnyStore::Volume(_))
    }

    /// The name of the store in a message: the block of the configuration.
    fn shown(&self) -> &'static str {
        match self.inner.store {
            AnyStore::Volume(_) => "storage.volume",
            AnyStore::Postgres(_) => "storage.postgres",
        }
    }

    /// The root of the volume as text, for the messages. Empty for PostgreSQL.
    fn root_text(&self) -> String {
        self.inner.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
    }

    /// Gives `StoreError::ReadOnly` when `storage.read_only` is true. Each write of the trait calls it first.
    fn writable(&self) -> Result<(), StoreError> {
        if self.inner.read_only { Err(StoreError::ReadOnly) } else { Ok(()) }
    }

    /// `storage.read_only`: the store accepts no write.
    pub fn read_only(&self) -> bool {
        self.inner.read_only
    }

    /// The store behind the wrapper.
    pub fn any(&self) -> &AnyStore {
        &self.inner.store
    }

    /// The PostgreSQL store, or `None` for a volume.
    pub fn pg(&self) -> Option<&PgStore> {
        match &self.inner.store {
            AnyStore::Postgres(s) => Some(s),
            AnyStore::Volume(_) => None,
        }
    }

    /// The root of the volume, or `None` for PostgreSQL.
    pub fn path(&self) -> Option<&Path> {
        self.inner.path.as_deref()
    }

    /// The name of the backend for the log: `volume` or `postgres`.
    pub fn backend_name(&self) -> &'static str {
        self.inner.store.backend_name()
    }

    /// The period of the poller.
    pub fn poll_interval(&self) -> Duration {
        self.inner.interval
    }

    /// The number of versions that the store validated for a restore (tests only).
    #[doc(hidden)]
    pub fn restore_checks(&self) -> u64 {
        self.inner.store.restore_checks()
    }

    /// Takes the events that the store holds for the log, and the events of the stale tracking.
    pub fn drain_events(&self) -> Vec<StoreEvent> {
        let mut out = self.inner.store.drain_events();
        out.extend(std::mem::take(&mut self.state().events));
        out
    }

    /// True when the document shows its last valid state because its file is not valid now (5.44). A `Uid` names a
    /// dashboard.
    pub fn is_stale<K: DocName>(&self, uid: &K) -> bool {
        self.state().stale.keys().any(|(kind, (u, _))| *kind == uid.kind() && u == uid.uid())
    }

    /// The number of files that are not valid now: the stale entries, the files with no last valid state and the
    /// folders. Always 0 for PostgreSQL.
    pub fn invalid_files(&self) -> usize {
        let st = self.state();
        st.stale.len() + st.rejected.len() + st.bad_folders.len()
    }

    /// Reads the store one time and checks the start rules of 5.43 that remain with one store. The next call of
    /// `Store::load` gives the same state without a second read.
    pub async fn open_checked(&self) -> Result<StoreReport, StartIssue> {
        let snap = self.inner.store.load().await.map_err(|e| StartIssue(format!("{}: {e}", self.shown())))?;
        let shown = self.shown();
        let root = self.root_text();
        let volume = self.is_volume();
        let mut folders = 0;
        let mut invalid = 0;
        for f in &snap.folders {
            match f {
                FolderState::Valid(_) => folders += 1,
                FolderState::Invalid { id, errors } => {
                    invalid += 1;
                    if volume {
                        return Err(folder_file_fault(shown, &root, id, &reasons(errors)));
                    }
                }
            }
        }
        let dashboards = self.count_first(&snap.entries)?;
        let alerts = self.count_first(&snap.alerts)?;
        invalid += dashboards.invalid + alerts.invalid;
        if self.inner.read_only && dashboards.valid + alerts.valid + invalid == 0 {
            return Err(empty_store_fault(shown));
        }
        let report = StoreReport { folders, dashboards: dashboards.valid, alerts: alerts.valid, invalid };
        let mut st = self.state();
        if volume {
            note_known(&mut st, &snap.entries);
            note_known(&mut st, &snap.alerts);
            for f in &snap.folders {
                st.known_folders.insert(f.id().clone(), f.clone());
            }
        }
        st.first = Some(snap);
        Ok(report)
    }

    /// Counts the entries of one kind at the first load, and checks the start rule of 5.43 item 2 (22.12 item 2): a
    /// file of a volume that is not valid.
    fn count_first<D: StoreDocument>(&self, entries: &[Arc<CatalogEntry<D>>]) -> Result<Counted, StartIssue> {
        let root = self.root_text();
        let mut out = Counted::default();
        for e in entries {
            match &**e {
                CatalogEntry::Valid { .. } => out.valid += 1,
                CatalogEntry::Invalid { uid, folder, errors, .. } => {
                    out.invalid += 1;
                    if self.is_volume() {
                        let file = crate::types::document_file(D::KIND, folder, uid);
                        return Err(file_fault(self.shown(), &root, &file, &reasons(errors)));
                    }
                }
            }
        }
        Ok(out)
    }

    /// The faults that `check-files` finds (13.19a). Each text is the text of the start for the same fault (5.43). It
    /// keeps nothing: the store stays as before the call, and a later `open_checked` reads it again.
    ///
    /// A store that cannot be read gives one fault. Item 2 gives one fault for each error of a file, and the files
    /// come in the byte order of their paths relative to the root. Item 3 comes last.
    pub async fn check_files(&self) -> Vec<StartIssue> {
        self.check_files_with(None).await
    }

    /// Like [`OpenStore::check_files`], with the checks of the save for each valid file of a volume (13.19a item 5).
    /// A file that fails them gives one fault for each error, after the faults of 5.43 item 2 of the same file.
    pub async fn check_files_with(&self, save: Option<&dyn SaveChecks>) -> Vec<StartIssue> {
        match self.inner.store.load().await {
            Ok(snap) => self.file_faults_of(&snap, save),
            Err(e) => vec![StartIssue(format!("{}: {e}", self.shown()))],
        }
    }

    /// The faults of 5.43 for one snapshot: item 2 for each folder file and each file of a volume that is not valid,
    /// the checks of the save for each valid file when `save` is given, then item 3.
    fn file_faults_of(&self, snap: &Snapshot, save: Option<&dyn SaveChecks>) -> Vec<StartIssue> {
        let shown = self.shown();
        let root = self.root_text();
        let mut files: Vec<(String, StartIssue)> = Vec::new();
        let mut each = |file: String, errors: &[ValidationError], fault: &dyn Fn(&str) -> StartIssue| {
            if errors.is_empty() {
                files.push((file.clone(), fault("")));
            }
            for e in errors {
                files.push((file.clone(), fault(&e.to_string())));
            }
        };
        let volume = self.is_volume();
        let mut invalid = 0;
        for f in &snap.folders {
            if let FolderState::Invalid { id, errors } = f {
                invalid += 1;
                if volume {
                    each(format!("{id}/_folder.json"), errors, &|reason| folder_file_fault(shown, &root, id, reason));
                }
            }
        }
        let mut valid = 0;
        for e in &snap.entries {
            match &**e {
                CatalogEntry::Valid { current, doc } => {
                    valid += 1;
                    if let (true, Some(save)) = (volume, save) {
                        let file = crate::types::document_file(DocKind::Dashboard, &current.folder, &current.uid);
                        let errors = save.dashboard(doc);
                        if !errors.is_empty() {
                            each(file.clone(), &errors, &|reason| save_check_fault(shown, &root, &file, reason));
                        }
                    }
                }
                CatalogEntry::Invalid { uid, folder, errors, .. } => {
                    invalid += 1;
                    if volume {
                        let file = crate::types::document_file(DocKind::Dashboard, folder, uid);
                        each(file.clone(), errors, &|reason| file_fault(shown, &root, &file, reason));
                    }
                }
            }
        }
        for e in &snap.alerts {
            match &**e {
                CatalogEntry::Valid { current, doc } => {
                    valid += 1;
                    if let (true, Some(save)) = (volume, save) {
                        let file = crate::types::document_file(DocKind::Alert, &current.folder, &current.uid);
                        let errors = save.alert(doc);
                        if !errors.is_empty() {
                            each(file.clone(), &errors, &|reason| save_check_fault(shown, &root, &file, reason));
                        }
                    }
                }
                CatalogEntry::Invalid { uid, folder, errors, .. } => {
                    invalid += 1;
                    if volume {
                        let file = crate::types::document_file(DocKind::Alert, folder, uid);
                        each(file.clone(), errors, &|reason| file_fault(shown, &root, &file, reason));
                    }
                }
            }
        }
        // A stable sort: the errors of one file keep the order of their list.
        files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let mut out: Vec<StartIssue> = files.into_iter().map(|(_, fault)| fault).collect();
        if self.inner.read_only && valid + invalid == 0 {
            out.push(empty_store_fault(shown));
        }
        out
    }

    /// Keeps the last valid state of the files of a volume that are not valid now (5.44).
    fn filter_volume_delta(&self, st: &mut State, d: &mut Delta) {
        let root = self.root_text();
        d.entries = self.keep_last_valid(st, &root, std::mem::take(&mut d.entries), &d.removed_entries);
        d.alerts = self.keep_last_valid(st, &root, std::mem::take(&mut d.alerts), &d.removed_alerts);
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
                            store: self.backend_name().to_owned(),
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
        root: &str,
        changed: Vec<Arc<CatalogEntry<D>>>,
        removed: &[EntryKey],
    ) -> Vec<Arc<CatalogEntry<D>>> {
        let shown = self.shown();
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
                                store: self.backend_name().to_owned(),
                                path,
                                reason: format!("{reason}; the last valid state stays"),
                            });
                        }
                        entries.push(good);
                    } else if st.rejected.get(&kkey) != Some(etag) {
                        st.rejected.insert(kkey, *etag);
                        st.events.push(StoreEvent::RescanRejected {
                            store: self.backend_name().to_owned(),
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

    /// The versions of the alert `uid` that are of the kind `enable` or `disable`, newest first, from the history of
    /// the store. With `newest_only` the read stops when it holds one version of each kind. An alert that the store
    /// does not have, and a text that is no uid, give no version.
    async fn toggle_versions(&self, uid: &str, newest_only: bool) -> Result<Vec<VersionMeta>, StoreError> {
        let Ok(uid) = Uid::parse(uid) else { return Ok(Vec::new()) };
        let key = DocKey::alert(uid);
        let mut out: Vec<VersionMeta> = Vec::new();
        let mut before: Option<u64> = None;
        loop {
            let page = match self.inner.store.history(&key, before, HISTORY_PAGE).await {
                Ok(page) => page,
                Err(StoreError::NotFound) => break,
                Err(e) => return Err(e),
            };
            let Some(last) = page.last().map(|v| v.version) else { break };
            // The next page holds smaller numbers only. A store that does not follow this would loop for ever.
            if before.is_some_and(|b| last >= b) {
                break;
            }
            before = Some(last);
            out.extend(page.into_iter().filter(|v| matches!(v.kind, VersionKind::Enable | VersionKind::Disable)));
            if newest_only
                && out.iter().any(|v| v.kind == VersionKind::Enable)
                && out.iter().any(|v| v.kind == VersionKind::Disable)
            {
                break;
            }
        }
        Ok(out)
    }

    /// Fills `rows.toggles` of the alerts `uids` from the history of the store (kinds `enable` and `disable`,
    /// `state::toggles::status_toggles`). It does nothing for a PostgreSQL store.
    pub async fn complete_status_toggles(&self, rows: &mut StatusRows, uids: &[String]) -> Result<(), StoreError> {
        if !self.is_volume() {
            return Ok(());
        }
        for uid in uids {
            let versions = self.toggle_versions(uid, true).await?;
            let toggles = status_toggles(&versions);
            if toggles.0.is_some() || toggles.1.is_some() {
                rows.toggles.insert(uid.clone(), toggles);
            }
        }
        Ok(())
    }

    /// Fills `rows.toggles` of the alert `uid` from the history of the store (`state::toggles::span_toggles`). It does
    /// nothing for a PostgreSQL store.
    pub async fn complete_span_toggles(&self, rows: &mut SpanRows, uid: &str) -> Result<(), StoreError> {
        if !self.is_volume() {
            return Ok(());
        }
        let versions = self.toggle_versions(uid, false).await?;
        rows.toggles = span_toggles(&versions);
        Ok(())
    }
}

/// Keeps the valid entries of a volume as their last valid state (5.44).
fn note_known<D: KnownOf>(st: &mut State, entries: &[Arc<CatalogEntry<D>>]) {
    for e in entries {
        if matches!(**e, CatalogEntry::Valid { .. }) {
            D::known(st).insert((e.uid().clone(), e.folder().clone()), e.clone());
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

impl From<AnyStore> for OpenStore {
    /// The store of a command line that works on one store: no path, the poll period of the backend, not read-only.
    fn from(store: AnyStore) -> OpenStore {
        let interval = store.poll_interval();
        OpenStore::new(store, None, interval, false)
    }
}

impl Store for OpenStore {
    async fn load(&self) -> Result<Snapshot, StoreError> {
        let first = self.state().first.take();
        if let Some(snap) = first {
            return Ok(snap);
        }
        // No checked first load: read, with no start rule.
        let snap = self.inner.store.load().await?;
        if self.is_volume() {
            let mut st = self.state();
            note_known(&mut st, &snap.entries);
            note_known(&mut st, &snap.alerts);
            for f in &snap.folders {
                if matches!(f, FolderState::Valid(_)) {
                    st.known_folders.insert(f.id().clone(), f.clone());
                }
            }
        }
        Ok(snap)
    }

    async fn poll(&self, marks: &Marks) -> Result<Delta, StoreError> {
        let mut d = self.inner.store.poll(marks).await?;
        if self.is_volume() {
            let mut st = self.state();
            self.filter_volume_delta(&mut st, &mut d);
        }
        Ok(d)
    }

    async fn get<K: DocName>(&self, uid: &K) -> Result<Current, StoreError> {
        self.inner.store.get(uid).await
    }

    async fn raw_current<K: DocName>(&self, uid: &K, folder: &FolderId) -> Result<(Vec<u8>, Etag), StoreError> {
        self.inner.store.raw_current(uid, folder).await
    }

    async fn create<D: StoreDocument>(
        &self,
        folder: &FolderId,
        doc: &D,
        kind: VersionKind,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.writable()?;
        self.inner.store.create(folder, doc, kind, meta).await
    }

    async fn save<D: StoreDocument>(
        &self,
        doc: &D,
        if_match: &Etag,
        expected_folder: &FolderId,
        kind: VersionKind,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.writable()?;
        self.inner.store.save(doc, if_match, expected_folder, kind, meta).await
    }

    async fn move_to<K: DocName>(
        &self,
        uid: &K,
        folder: &FolderId,
        if_match: &Etag,
        expected_folder: &FolderId,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.writable()?;
        self.inner.store.move_to(uid, folder, if_match, expected_folder, meta).await
    }

    async fn delete<K: DocName>(
        &self,
        uid: &K,
        if_match: &Etag,
        expected_folder: &FolderId,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.writable()?;
        self.inner.store.delete(uid, if_match, expected_folder, meta).await
    }

    async fn restore<K: DocName>(
        &self,
        uid: &K,
        version: u64,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.writable()?;
        self.inner.store.restore(uid, version, if_match, expected_folder, meta).await
    }

    async fn history<K: DocName>(
        &self,
        uid: &K,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<VersionMeta>, StoreError> {
        self.inner.store.history(uid, before, limit).await
    }

    async fn version<K: DocName>(&self, uid: &K, version: u64) -> Result<Version, StoreError> {
        self.inner.store.version(uid, version).await
    }

    async fn create_folder(&self, id: &FolderId, title: &FolderTitle) -> Result<(), StoreError> {
        self.writable()?;
        self.inner.store.create_folder(id, title).await
    }

    async fn rename_folder(&self, id: &FolderId, title: &FolderTitle) -> Result<(), StoreError> {
        self.writable()?;
        self.inner.store.rename_folder(id, title).await
    }

    async fn delete_folder(&self, id: &FolderId) -> Result<(), StoreError> {
        self.writable()?;
        self.inner.store.delete_folder(id).await
    }

    async fn export_begin(&self) -> Result<Exporter, StoreError> {
        self.inner.store.export_begin().await
    }

    async fn import_begin(&self) -> Result<Importer, StoreError> {
        self.writable()?;
        self.inner.store.import_begin().await
    }

    async fn restore_valid<D: StoreDocument>(
        &self,
        version: &ValidVersion<D>,
        if_match: Option<&Etag>,
        expected_folder: Option<&FolderId>,
        meta: &WriteMeta,
    ) -> Result<Saved, StoreError> {
        self.writable()?;
        self.inner.store.restore_valid(version, if_match, expected_folder, meta).await
    }

    async fn entry_probe<D: StoreDocument>(&self, uid: &Uid) -> Result<EntryProbe<D>, StoreError> {
        let probe = self.inner.store.entry_probe::<D>(uid).await?;
        // An own write changes the last valid state of a volume: the next poll compares a file that is not valid with it.
        if self.is_volume() {
            let mut st = self.state();
            forget_known(&mut st, D::KIND, uid);
            for (entry, _) in &probe.entries {
                if matches!(**entry, CatalogEntry::Valid { .. }) {
                    remember_known(&mut st, entry);
                }
            }
        }
        Ok(probe)
    }

    async fn folder_probe(&self) -> Result<Vec<(FolderState, FolderMark)>, StoreError> {
        let probe = self.inner.store.folder_probe().await?;
        if self.is_volume() {
            let mut st = self.state();
            // The catalog replaces all its folders with the probe (`Catalog::refresh_folders`): a folder that the probe
            // does not hold is gone. A folder file that is not valid keeps its last valid state for the next poll.
            let ids: BTreeSet<&FolderId> = probe.iter().map(|(s, _)| s.id()).collect();
            st.known_folders.retain(|id, _| ids.contains(id));
            st.bad_folders.retain(|id| ids.contains(id));
            for (state, _) in &probe {
                if matches!(state, FolderState::Valid(_)) {
                    st.known_folders.insert(state.id().clone(), state.clone());
                    st.bad_folders.remove(state.id());
                }
            }
        }
        Ok(probe)
    }

    async fn check_consistency(&self) -> Result<Vec<Problem>, StoreError> {
        self.inner.store.check_consistency().await
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The read side of the volume backend: the scan (5.10, 5.17, 22.10), `get`, `history`, `version`.
//!
//! The functions read both kinds of document. A dashboard is `<folder>/<uid>.json` or `<uid>.json` at the root. An
//! alert is `<folder>/<uid>.alert.json`; the scan reads it only when the options of the volume say so (22.10 item 3).
//! An alert has versions in `.history-alert` like a dashboard has in `.history` (0.10.0): the head version of an alert
//! gives the fields `version`, `saved_at` and `saved_by` of its current file. A change of an alert file outside Hune
//! gives no `external` version, because an alert never has this version kind (`DocKind::allows`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use hune_core::document::parse_folder_file;
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::ids::is_valid_id;
use hune_core::time::UtcMillis;
use rustix::io::Errno;

use super::dir::{Dir, DirItem, FType, FileStat};
use super::meta::{VersionFile, decode_meta_of, meta_name, parse_version_name_of, version_file};
use super::{FOLDER_FILE, Inner, MAX_SMALL_FILE, io_err};
use crate::store::{Delta, EntryKey, EntryMark, EntryProbe, FileSig, FolderMark, FolderState, Marks, StoreEvent};
use crate::types::{
    CanonicalAlert, CanonicalDocument, CatalogEntry, Current, DocKind, Etag, FolderId, FolderRecord, FolderTitle,
    MAX_HISTORY_PAGE, StoreDocument, StoreError, Subject, Uid, Version, VersionKind, VersionMeta,
};

/// Bit of `EntryMark::ctx`: the folder of the entry is invalid.
const CTX_FOLDER_INVALID: u8 = 1;
/// Bit of `EntryMark::ctx`: the uid is in more than one folder.
const CTX_DUPLICATE: u8 = 2;

/// The document of either kind, for the code that does not depend on the kind.
pub(crate) enum AnyDoc {
    Dashboard(CanonicalDocument),
    Alert(CanonicalAlert),
}

impl AnyDoc {
    fn bytes(&self) -> &[u8] {
        match self {
            AnyDoc::Dashboard(d) => d.bytes(),
            AnyDoc::Alert(a) => a.bytes(),
        }
    }
}

/// The current file of a uid, read from its folder. The type parameter is the kind of the document.
pub(crate) struct CurFile<D = AnyDoc> {
    pub folder: FolderId,
    pub stat: FileStat,
    /// The etag that a write compares (5.14, step 4). For a valid document of the current format, the etag of the
    /// canonical bytes. For a valid document of an older format, and for a document that is not valid, the SHA-256
    /// of the file bytes (4.39, item 3, and 4.42).
    pub etag: Etag,
    /// The result of the reader chain: the document upgraded to the current format.
    pub doc: Result<D, Vec<ValidationError>>,
    /// The format of the file bytes when the document is valid: 1, 2 or the current format. 0 otherwise.
    pub format: u32,
    /// The file bytes of a valid document of an older format. The history keeps them as they are (4.42). `None`
    /// for a document of the current format, which has them as canonical bytes, and for a document that is not valid.
    pub old_bytes: Option<Vec<u8>>,
}

impl<D> CurFile<D> {
    /// The same file with its document in another type.
    fn map_doc<E>(self, f: impl FnOnce(D) -> E) -> CurFile<E> {
        CurFile {
            folder: self.folder,
            stat: self.stat,
            etag: self.etag,
            doc: self.doc.map(f),
            format: self.format,
            old_bytes: self.old_bytes,
        }
    }
}

impl CurFile<AnyDoc> {
    /// The bytes that the history keeps for the current file: the file bytes of an older format, else the
    /// canonical bytes. `None` for a file that is not valid.
    pub(crate) fn history_bytes(&self) -> Option<&[u8]> {
        match (&self.old_bytes, &self.doc) {
            (Some(raw), _) => Some(raw),
            (None, Ok(doc)) => Some(doc.bytes()),
            (None, Err(_)) => None,
        }
    }
}

/// The head version of a uid and the highest version number in the directory.
pub(crate) struct Head {
    pub meta: Option<VersionMeta>,
    pub max_n: u64,
}

/// A document that the reader chain read, with the format of its bytes.
pub(crate) type Stored<D> = (D, u32);

/// Reads the raw bytes of a file of the kind `D` with the reader chain and the checks of the kind (4.36, 4.42, 5.10
/// item 4; 22.5 class S, 22.10 item 4) and gives its etag. The etag is the etag of the canonical bytes for a document
/// of the current format. It is the SHA-256 of the file bytes for a document of an older format and for a document
/// that is not valid. The file is never changed.
pub(crate) fn classify<D: StoreDocument>(raw: &[u8], uid: &Uid) -> (Etag, Result<Stored<D>, Vec<ValidationError>>) {
    let max = D::KIND.max_bytes();
    if raw.len() > max {
        let e = ValidationError::new("", ErrorCode::TooLarge, format!("the file has more than {max} bytes"));
        return (Etag::of(raw), Err(vec![e]));
    }
    match D::read_stored(raw, Some(uid)) {
        Ok((doc, format)) if doc.is_current_format(format) => (*doc.etag(), Ok((doc, format))),
        Ok(s) => (Etag::of(raw), Ok(s)),
        Err(errs) => (Etag::of(raw), Err(errs)),
    }
}

fn one_error(code: ErrorCode, message: impl Into<String>) -> Vec<ValidationError> {
    vec![ValidationError::new("", code, message)]
}

/// The uid of a file at the root of the volume that is a dashboard without a folder: a regular file `<uid>.json` (5.10, rule 5).
fn root_dashboard_uid(item: &DirItem) -> Option<Uid> {
    if item.ftype != FType::File || !item.name_ok {
        return None;
    }
    item.name.strip_suffix(".json").and_then(|stem| Uid::parse(stem).ok())
}

/// The uid of a file name `<uid>.alert.json` (22.10). A name whose stem does not fit the uid rule gives `None`.
pub(crate) fn alert_file_uid(name: &str) -> Option<Uid> {
    name.strip_suffix(DocKind::Alert.file_suffix()).and_then(|stem| Uid::parse(stem).ok())
}

/// The uid of a file name of the kind: `<uid>.json` for a dashboard, `<uid>.alert.json` for an alert.
pub(crate) fn file_uid_of(kind: DocKind, name: &str) -> Option<Uid> {
    match kind {
        DocKind::Dashboard => name.strip_suffix(kind.file_suffix()).and_then(|stem| Uid::parse(stem).ok()),
        DocKind::Alert => alert_file_uid(name),
    }
}

/// The error of an alert file at the root of a volume: an alert needs a folder (22.10, 22.17).
pub(crate) fn alert_needs_a_folder() -> Vec<ValidationError> {
    one_error(ErrorCode::NotPermitted, "an alert needs a folder: an alert file at the root of a volume is not valid")
}

/// The files of one kind that a scan found: the place, the uid and the stat of each file.
type Found = Vec<(FolderId, Uid, FileStat)>;

fn read_error_entry<D>(folder: &FolderId, uid: &Uid, e: Errno) -> Arc<CatalogEntry<D>> {
    Arc::new(CatalogEntry::Invalid {
        uid: uid.clone(),
        folder: folder.clone(),
        etag: Etag::of(b""),
        errors: one_error(ErrorCode::NotPermitted, format!("the file cannot be read: {e}")),
    })
}

impl Inner {
    /// The folder directories of the root.
    pub(crate) fn folder_ids(&self) -> Result<Vec<FolderId>, StoreError> {
        let mut out = Vec::new();
        for item in self.root.list().map_err(|e| io_err(e, "list the root"))? {
            if item.ftype == FType::Dir && item.name_ok {
                out.extend(FolderId::parse(&item.name));
            }
        }
        out.sort();
        Ok(out)
    }

    /// Opens the directory of a folder. `None` when it is absent or a link.
    pub(crate) fn open_folder(&self, folder: &FolderId) -> Result<Option<Dir>, StoreError> {
        // The place of the dashboards without a folder is the root of the volume itself (5.9).
        let name = if folder.is_root() { "." } else { folder.as_str() };
        match self.root.open_dir(name) {
            Ok(d) => Ok(Some(d)),
            Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => Ok(None),
            Err(e) => Err(io_err(e, format!("open the folder {folder}"))),
        }
    }

    /// Reads the folder file and gives the state of the folder. `None`: no such directory.
    pub(crate) fn read_folder_state(
        &self,
        folder: &FolderId,
    ) -> Result<Option<(FolderState, Option<FileSig>)>, StoreError> {
        // The root is not a folder: it has no folder file and no state.
        if folder.is_root() {
            return Ok(None);
        }
        let Some(dir) = self.open_folder(folder)? else { return Ok(None) };
        Ok(Some(self.folder_state_in(&dir, folder)?))
    }

    fn folder_state_in(&self, dir: &Dir, folder: &FolderId) -> Result<(FolderState, Option<FileSig>), StoreError> {
        let invalid = |errors| FolderState::Invalid { id: folder.clone(), errors };
        match dir.read_file(FOLDER_FILE, MAX_SMALL_FILE) {
            Err(Errno::NOENT) => Ok((
                invalid(one_error(ErrorCode::MissingMember, format!("the folder file {FOLDER_FILE} is absent"))),
                None,
            )),
            Err(e) => Err(io_err(e, format!("read {folder}/{FOLDER_FILE}"))),
            Ok((bytes, st)) => {
                let state = if bytes.len() > MAX_SMALL_FILE {
                    invalid(one_error(ErrorCode::TooLarge, "the folder file is too large"))
                } else {
                    match parse_folder_file(&bytes) {
                        Err(errs) => invalid(errs),
                        Ok(f) => match FolderTitle::parse(&f.title) {
                            Ok(title) => FolderState::Valid(FolderRecord { id: folder.clone(), title }),
                            Err(e) => {
                                invalid(vec![ValidationError::new("/title", ErrorCode::BadFormat, e.to_string())])
                            }
                        },
                    }
                };
                Ok((state, Some(st.sig)))
            }
        }
    }

    /// The places that hold the file of a document of the kind, in byte order: `<uid>.json` or `<uid>.alert.json`.
    pub(crate) fn locate_kind(&self, kind: DocKind, uid: &Uid) -> Result<Vec<FolderId>, StoreError> {
        let name = format!("{uid}{}", kind.file_suffix());
        let mut out = Vec::new();
        // The root comes first, as in the order of folders (6.24).
        let mut places = vec![FolderId::root()];
        places.extend(self.folder_ids()?);
        for f in places {
            let Some(dir) = self.open_folder(&f)? else { continue };
            match dir.stat(&name) {
                Ok(st) if st.ftype == FType::File => out.push(f),
                Ok(_) | Err(Errno::NOENT) => {}
                Err(e) => return Err(io_err(e, format!("stat {f}/{name}"))),
            }
        }
        Ok(out)
    }

    /// Reads the current file of a document of the kind in a place, for the code of the writes. `None` when it is
    /// absent.
    pub(crate) fn read_cur(&self, kind: DocKind, folder: &FolderId, uid: &Uid) -> Result<Option<CurFile>, StoreError> {
        Ok(match kind {
            DocKind::Dashboard => {
                self.read_doc::<CanonicalDocument>(folder, uid)?.map(|c| c.map_doc(AnyDoc::Dashboard))
            }
            DocKind::Alert => self.read_doc::<CanonicalAlert>(folder, uid)?.map(|c| c.map_doc(AnyDoc::Alert)),
        })
    }

    /// Reads the file of a document of the kind `D` in a place. `None` when it is absent.
    pub(crate) fn read_doc<D: StoreDocument>(
        &self,
        folder: &FolderId,
        uid: &Uid,
    ) -> Result<Option<CurFile<D>>, StoreError> {
        let Some(dir) = self.open_folder(folder)? else { return Ok(None) };
        let name = format!("{uid}{}", D::KIND.file_suffix());
        match dir.read_file(&name, D::KIND.max_bytes()) {
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(io_err(e, format!("read {folder}/{name}"))),
            Ok((raw, stat)) => {
                let (etag, read) = classify::<D>(&raw, uid);
                let (doc, format, old_bytes) = match read {
                    Ok((doc, format)) if doc.is_current_format(format) => (Ok(doc), format, None),
                    Ok((doc, format)) => (Ok(doc), format, Some(raw)),
                    Err(errors) => (Err(errors), 0, None),
                };
                Ok(Some(CurFile { folder: folder.clone(), stat, etag, doc, format, old_bytes }))
            }
        }
    }

    /// Opens `.history/<uid>` or `.history-alert/<uid>`. `None` when it is absent, or a link.
    pub(crate) fn hist_dir_of(&self, kind: DocKind, uid: &Uid) -> Result<Option<Dir>, StoreError> {
        let top = kind.history_dir();
        let history = match self.root.open_dir(top) {
            Ok(d) => d,
            Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => return Ok(None),
            Err(e) => return Err(io_err(e, format!("open {top}"))),
        };
        match history.open_dir(uid.as_str()) {
            Ok(d) => Ok(Some(d)),
            Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => Ok(None),
            Err(e) => Err(io_err(e, format!("open {top}/{uid}"))),
        }
    }

    /// The version numbers with a metadata file in the version directory of a document of the kind, from the lowest
    /// to the highest. Other entries that are not permitted give the event `store.entry_ignored`.
    pub(crate) fn list_versions_of(&self, kind: DocKind, uid: &Uid, dir: &Dir) -> Result<Vec<u64>, StoreError> {
        let top = kind.history_dir();
        let mut metas = Vec::new();
        for item in dir.list().map_err(|e| io_err(e, format!("list {top}/{uid}")))? {
            if item.name.starts_with('.') {
                continue;
            }
            match parse_version_name_of(kind, &item.name) {
                Some((n, VersionFile::Meta)) if item.ftype == FType::File => metas.push(n),
                Some((_, VersionFile::Json)) if item.ftype == FType::File => {}
                _ => self.note_ignored(
                    format!("{top}/{uid}/{}", item.name),
                    &format!("not a version file ({})", item.ftype.describe()),
                    0,
                    false,
                ),
            }
        }
        metas.sort_unstable();
        Ok(metas)
    }

    /// Reads one metadata file of a version of a document of the kind. A file that breaks a rule is skipped with an
    /// event (5.11, item 4).
    pub(crate) fn read_meta_of(
        &self,
        kind: DocKind,
        dir: &Dir,
        uid: &Uid,
        n: u64,
    ) -> Result<Option<VersionMeta>, StoreError> {
        let top = kind.history_dir();
        let name = meta_name(n);
        match dir.read_file(&name, MAX_SMALL_FILE) {
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(io_err(e, format!("read {top}/{uid}/{name}"))),
            Ok((bytes, st)) => {
                let result = if bytes.len() > MAX_SMALL_FILE {
                    Err("metadata file too large".to_owned())
                } else {
                    decode_meta_of(kind, &bytes, uid, n)
                };
                match result {
                    Ok(m) => Ok(Some(m)),
                    Err(reason) => {
                        self.note_ignored(
                            format!("{top}/{uid}/{name}"),
                            &reason,
                            st.sig.size ^ (st.sig.mtime_ns as u64),
                            false,
                        );
                        Ok(None)
                    }
                }
            }
        }
    }

    /// The head version of a document of the kind: the valid metadata file with the highest number.
    pub(crate) fn head_of(&self, kind: DocKind, uid: &Uid) -> Result<Head, StoreError> {
        let Some(dir) = self.hist_dir_of(kind, uid)? else { return Ok(Head { meta: None, max_n: 0 }) };
        let metas = self.list_versions_of(kind, uid, &dir)?;
        let max_n = metas.last().copied().unwrap_or(0);
        for n in metas.iter().rev() {
            if let Some(m) = self.read_meta_of(kind, &dir, uid, *n)? {
                return Ok(Head { meta: Some(m), max_n });
            }
        }
        Ok(Head { meta: None, max_n })
    }

    /// The `version`, `saved_at` and `saved_by` of a current document (5.2, `Current`).
    pub(crate) fn current_fields(
        etag: &Etag,
        mtime: UtcMillis,
        head: Option<&VersionMeta>,
    ) -> (u64, UtcMillis, Subject) {
        match head {
            Some(h) if h.etag.as_ref() == Some(etag) => (h.version, h.saved_at, h.saved_by.clone()),
            Some(h) => (h.version, mtime, Subject::external()),
            None => (0, mtime, Subject::external()),
        }
    }

    fn valid_entry<D: StoreDocument>(
        &self,
        cur_folder: &FolderId,
        uid: &Uid,
        stat: &FileStat,
        stored: Stored<D>,
        etag: Etag,
    ) -> Arc<CatalogEntry<D>> {
        let (doc, format) = stored;
        let head = match self.head_of(D::KIND, uid) {
            Ok(h) => h,
            Err(e) => {
                return Arc::new(CatalogEntry::Invalid {
                    uid: uid.clone(),
                    folder: cur_folder.clone(),
                    etag,
                    errors: one_error(ErrorCode::NotPermitted, format!("the history cannot be read: {e}")),
                });
            }
        };
        let (version, saved_at, saved_by) = Self::current_fields(&etag, stat.mtime, head.meta.as_ref());
        let current = Current {
            uid: uid.clone(),
            folder: cur_folder.clone(),
            version,
            etag,
            format,
            bytes: Arc::new(doc.bytes().to_vec()),
            saved_at,
            saved_by,
        };
        // The names of 6.14 are made here, in `spawn_blocking`, so that the first read never makes them on an
        // async worker (3.7).
        doc.prepare();
        Arc::new(CatalogEntry::Valid { current, doc: Arc::new(doc) })
    }

    /// Builds the catalog entry of one file, with the context of the folder and the uniqueness.
    fn build_entry<D: StoreDocument>(
        &self,
        folder: &FolderId,
        uid: &Uid,
        folder_state: Option<&FolderState>,
        raw: &[u8],
        stat: &FileStat,
        ctx: u8,
    ) -> Arc<CatalogEntry<D>> {
        let invalid = |errors| {
            Arc::new(CatalogEntry::Invalid { uid: uid.clone(), folder: folder.clone(), etag: Etag::of(raw), errors })
        };
        if ctx & CTX_FOLDER_INVALID != 0 {
            let reason = match folder_state {
                Some(FolderState::Invalid { errors, .. }) => {
                    errors.first().map(|e| e.message.clone()).unwrap_or_default()
                }
                _ => String::new(),
            };
            return invalid(one_error(
                ErrorCode::NotPermitted,
                format!("the folder {folder} has no valid folder file: {reason}"),
            ));
        }
        if ctx & CTX_DUPLICATE != 0 {
            return invalid(one_error(ErrorCode::NotUnique, format!("the uid {uid} is in more than one place")));
        }
        if D::KIND == DocKind::Alert && folder.is_root() {
            return invalid(alert_needs_a_folder());
        }
        match classify::<D>(raw, uid) {
            (etag, Ok(stored)) => self.valid_entry(folder, uid, stat, stored, etag),
            (_, Err(errors)) => invalid(errors),
        }
    }

    /// Writes the event `store.entry_ignored` for an entry of a scan. A change of the entry
    /// (its size, its times or its inode) gives the event again.
    fn ignore_entry(&self, dir: &Dir, path: String, name: &str, reason: &str) {
        let stamp = dir.stat(name).map_or(0, |s| (s.sig.mtime_ns as u64) ^ s.sig.size ^ s.sig.ino);
        self.note_ignored(path, reason, stamp, true);
    }

    /// The scan of 5.10 and 5.17. `emit_changes` makes the events `ExternalChange`.
    pub(crate) fn scan(&self, marks: &Marks, emit_changes: bool) -> Result<Delta, StoreError> {
        self.begin_scan();
        let out = self.scan_inner(marks, emit_changes);
        self.end_scan();
        out
    }

    fn scan_inner(&self, marks: &Marks, emit_changes: bool) -> Result<Delta, StoreError> {
        self.faults.check(super::faults::FaultPoint::Scan).map_err(|e| io_err(e, "scan the root"))?;
        let alerts = self.opts.alerts;
        // 1. The root.
        let mut folder_names = Vec::new();
        let mut root_files: Found = Vec::new();
        let mut alert_files: Found = Vec::new();
        for item in self.root.list().map_err(|e| io_err(e, "list the root"))? {
            if item.name.starts_with('.') {
                continue;
            }
            if item.ftype == FType::Dir && item.name_ok && is_valid_id(&item.name) {
                if let Ok(id) = FolderId::parse(&item.name) {
                    folder_names.push(id);
                }
            } else if let Some(uid) = root_dashboard_uid(&item) {
                // A file `<uid>.json` at the root is a dashboard without a folder (5.10).
                match self.root.stat(&item.name) {
                    Ok(st) => root_files.push((FolderId::root(), uid, st)),
                    Err(Errno::NOENT) => {}
                    Err(e) => return Err(io_err(e, format!("stat {}", item.name))),
                }
            } else if let Some(uid) = alert_file_uid(&item.name).filter(|_| alerts && is_file(&item)) {
                // A file `<uid>.alert.json` at the root is an invalid entry: an alert needs a folder (22.10).
                match self.root.stat(&item.name) {
                    Ok(st) => alert_files.push((FolderId::root(), uid, st)),
                    Err(Errno::NOENT) => {}
                    Err(e) => return Err(io_err(e, format!("stat {}", item.name))),
                }
            } else {
                self.ignore_entry(
                    &self.root,
                    item.name.clone(),
                    &item.name,
                    &format!("{} with a name that is not a folder id", item.ftype.describe()),
                );
            }
        }
        folder_names.sort();
        // 2. The folders and their files.
        let mut new_marks = Marks::default();
        let mut changed_folders = Vec::new();
        let mut files: Found = root_files;
        for f in &folder_names {
            let Some(dir) = self.open_folder(f)? else { continue };
            let listing = match dir.list() {
                Ok(l) => l,
                Err(Errno::NOENT) => continue,
                Err(e) => return Err(io_err(e, format!("list the folder {f}"))),
            };
            let folder_stat = match dir.stat(FOLDER_FILE) {
                Ok(st) if st.ftype == FType::File => Some(st.sig),
                Ok(st) => {
                    self.ignore_entry(
                        &dir,
                        format!("{f}/{FOLDER_FILE}"),
                        FOLDER_FILE,
                        &format!("{} instead of a file", st.ftype.describe()),
                    );
                    None
                }
                Err(Errno::NOENT) => None,
                Err(e) => return Err(io_err(e, format!("stat {f}/{FOLDER_FILE}"))),
            };
            let (state, sig) = match marks.folders.get(f) {
                Some(m) if m.sig == folder_stat => (m.state.clone(), m.sig),
                _ => self.folder_state_in(&dir, f)?,
            };
            let changed = marks.folders.get(f).is_none_or(|m| m.state != state);
            if changed {
                changed_folders.push(state.clone());
            }
            new_marks.folders.insert(f.clone(), FolderMark { sig, state });
            for item in listing {
                if item.name.starts_with('.') || item.name == FOLDER_FILE {
                    continue;
                }
                // A file `<uid>.alert.json` is an alert when the module is on (22.10). Else its stem is not a uid,
                // and the dashboard rule below ignores it.
                let (uid, list) = match alert_file_uid(&item.name).filter(|_| alerts) {
                    Some(uid) => (Some(uid), &mut alert_files),
                    None => (item.name.strip_suffix(".json").and_then(|stem| Uid::parse(stem).ok()), &mut files),
                };
                match uid {
                    Some(uid) if is_file(&item) => match dir.stat(&item.name) {
                        Ok(st) => list.push((f.clone(), uid, st)),
                        Err(Errno::NOENT) => {}
                        Err(e) => return Err(io_err(e, format!("stat {f}/{}", item.name))),
                    },
                    _ => {
                        let reason = if uid.is_some() {
                            format!("{} instead of a file", item.ftype.describe())
                        } else {
                            format!("{} that is not a dashboard file", item.ftype.describe())
                        };
                        self.ignore_entry(&dir, format!("{f}/{}", item.name), &item.name, &reason);
                    }
                }
            }
        }
        // 3. The entries of each kind, with the duplicate uids of each kind (5.10 item 3, 22.10 item 5).
        let entries = self.scan_entries::<CanonicalDocument>(files, marks, &mut new_marks, emit_changes);
        let alerts = self.scan_entries::<CanonicalAlert>(alert_files, marks, &mut new_marks, emit_changes);
        let removed_folders: Vec<FolderId> =
            marks.folders.keys().filter(|f| !new_marks.folders.contains_key(*f)).cloned().collect();
        let removed_entries: Vec<_> =
            marks.entries.keys().filter(|k| !new_marks.entries.contains_key(*k)).cloned().collect();
        let removed_alerts: Vec<_> =
            marks.alerts.keys().filter(|k| !new_marks.alerts.contains_key(*k)).cloned().collect();
        Ok(Delta {
            folders: changed_folders,
            removed_folders,
            entries,
            removed_entries,
            alerts,
            removed_alerts,
            marks: new_marks,
        })
    }

    /// The entries of the files of the kind `D` that a scan found. A file whose mark did not change keeps its mark
    /// and gives no entry. `new_marks` holds the folder marks of the scan.
    fn scan_entries<D: StoreDocument>(
        &self,
        mut files: Found,
        marks: &Marks,
        new_marks: &mut Marks,
        emit_changes: bool,
    ) -> Vec<Arc<CatalogEntry<D>>> {
        let mut counts: HashMap<&Uid, usize> = HashMap::new();
        for (_, uid, _) in &files {
            *counts.entry(uid).or_default() += 1;
        }
        let duplicates: BTreeSet<Uid> = counts.iter().filter(|(_, n)| **n > 1).map(|(u, _)| (*u).clone()).collect();
        let mut entries = Vec::new();
        files.sort_by(|a, b| (&a.1, &a.0).cmp(&(&b.1, &b.0)));
        for (folder, uid, st) in files {
            // The root has no folder file, so it has no state: its files have no folder context.
            let state = new_marks.folders.get(&folder).map(|m| m.state.clone());
            let mut ctx = 0;
            if matches!(state, Some(FolderState::Invalid { .. })) {
                ctx |= CTX_FOLDER_INVALID;
            }
            if duplicates.contains(&uid) {
                ctx |= CTX_DUPLICATE;
            }
            let key: EntryKey = (uid.clone(), folder.clone());
            let previous = marks.of_kind(D::KIND).get(&key);
            if let Some(m) = previous
                && m.sig == Some(st.sig)
                && m.ctx == ctx
            {
                new_marks.of_kind_mut(D::KIND).insert(key, m.clone());
                continue;
            }
            let entry: Arc<CatalogEntry<D>> = match self.read_raw(D::KIND, &folder, &uid) {
                Ok(Some((raw, stat))) => self.build_entry(&folder, &uid, state.as_ref(), &raw, &stat, ctx),
                Ok(None) => continue,
                Err(e) => read_error_entry(&folder, &uid, e),
            };
            let own = self.is_own_write(D::KIND, &uid, entry.etag());
            if emit_changes && previous.is_none_or(|m| m.etag != *entry.etag()) && !own {
                self.push_event(StoreEvent::ExternalChange {
                    kind: D::KIND,
                    uid: uid.clone(),
                    folder: folder.clone(),
                    etag_before: previous.map(|m| m.etag),
                    etag_after: Some(*entry.etag()),
                });
            }
            new_marks.of_kind_mut(D::KIND).insert(key, EntryMark { etag: *entry.etag(), sig: Some(st.sig), ctx });
            entries.push(entry);
        }
        entries
    }

    /// Reads the raw bytes of the file of a document of the kind, without the validation.
    fn read_raw(&self, kind: DocKind, folder: &FolderId, uid: &Uid) -> Result<Option<(Vec<u8>, FileStat)>, Errno> {
        let dir = match self.root.open_dir(if folder.is_root() { "." } else { folder.as_str() }) {
            Ok(d) => d,
            Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => return Ok(None),
            Err(e) => return Err(e),
        };
        match dir.read_file(&format!("{uid}{}", kind.file_suffix()), kind.max_bytes()) {
            Ok(r) => Ok(Some(r)),
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The entries of one uid of the kind `D` with their marks (the extension `entry_probe`). With the alert files off
    /// (22.10 item 3), an alert has no entry.
    pub(crate) fn entry_probe_sync<D: StoreDocument>(&self, uid: &Uid) -> Result<EntryProbe<D>, StoreError> {
        if D::KIND == DocKind::Alert && !self.opts.alerts {
            return Ok(EntryProbe { entries: Vec::new() });
        }
        let folders = self.locate_kind(D::KIND, uid)?;
        let dup = folders.len() > 1;
        let mut out = Vec::new();
        for f in folders {
            // The root has no folder state: its files have no folder context.
            let state = if f.is_root() {
                None
            } else {
                match self.read_folder_state(&f)? {
                    Some((state, _)) => Some(state),
                    None => continue,
                }
            };
            let name = format!("{uid}{}", D::KIND.file_suffix());
            let Some(dir) = self.open_folder(&f)? else { continue };
            let (raw, stat) = match dir.read_file(&name, D::KIND.max_bytes()) {
                Ok(r) => r,
                Err(Errno::NOENT) => continue,
                Err(e) => return Err(io_err(e, format!("read {f}/{name}"))),
            };
            let mut ctx = 0;
            if matches!(state, Some(FolderState::Invalid { .. })) {
                ctx |= CTX_FOLDER_INVALID;
            }
            if dup {
                ctx |= CTX_DUPLICATE;
            }
            let entry = self.build_entry::<D>(&f, uid, state.as_ref(), &raw, &stat, ctx);
            let mark = EntryMark { etag: *entry.etag(), sig: Some(stat.sig), ctx };
            out.push((entry, mark));
        }
        Ok(EntryProbe { entries: out })
    }

    /// All folders with their marks (the extension `folder_probe`).
    pub(crate) fn folder_probe_sync(&self) -> Result<Vec<(FolderState, FolderMark)>, StoreError> {
        let mut out = Vec::new();
        for f in self.folder_ids()? {
            if let Some((state, sig)) = self.read_folder_state(&f)? {
                out.push((state.clone(), FolderMark { sig, state }));
            }
        }
        Ok(out)
    }

    /// `Store::get` (5.4) for a document of the kind.
    pub(crate) fn get_current(&self, kind: DocKind, uid: &Uid) -> Result<Current, StoreError> {
        match kind {
            DocKind::Dashboard => self.get_current_as::<CanonicalDocument>(uid),
            DocKind::Alert => self.get_current_as::<CanonicalAlert>(uid),
        }
    }

    fn get_current_as<D: StoreDocument>(&self, uid: &Uid) -> Result<Current, StoreError> {
        if D::KIND == DocKind::Alert && !self.opts.alerts {
            return Err(StoreError::NotFound);
        }
        let folders = self.locate_kind(D::KIND, uid)?;
        let folder = match folders.as_slice() {
            [] => return Err(StoreError::NotFound),
            [f] => f.clone(),
            _ => {
                return Err(StoreError::Invalid(one_error(
                    ErrorCode::NotUnique,
                    format!("the uid {uid} is in more than one folder"),
                )));
            }
        };
        if D::KIND == DocKind::Alert && folder.is_root() {
            return Err(StoreError::Invalid(alert_needs_a_folder()));
        }
        if let Some((FolderState::Invalid { errors, .. }, _)) = self.read_folder_state(&folder)? {
            let first = errors.first().map(|e| e.message.clone()).unwrap_or_default();
            return Err(StoreError::Invalid(one_error(
                ErrorCode::NotPermitted,
                format!("the folder {folder} has no valid folder file: {first}"),
            )));
        }
        let Some(cur) = self.read_doc::<D>(&folder, uid)? else { return Err(StoreError::NotFound) };
        match cur.doc {
            Err(errors) => Err(StoreError::Invalid(errors)),
            Ok(doc) => {
                let head = self.head_of(D::KIND, uid)?;
                let (version, saved_at, saved_by) = Self::current_fields(&cur.etag, cur.stat.mtime, head.meta.as_ref());
                Ok(Current {
                    uid: uid.clone(),
                    folder,
                    version,
                    etag: cur.etag,
                    format: cur.format,
                    bytes: Arc::new(doc.bytes().to_vec()),
                    saved_at,
                    saved_by,
                })
            }
        }
    }

    /// `Store::raw_current`: the stored bytes of the file of a document in a place, without the validation.
    pub(crate) fn raw_current_sync(
        &self,
        kind: DocKind,
        uid: &Uid,
        folder: &FolderId,
    ) -> Result<(Vec<u8>, Etag), StoreError> {
        if kind == DocKind::Alert && !self.opts.alerts {
            return Err(StoreError::NotFound);
        }
        let Some(dir) = self.open_folder(folder)? else { return Err(StoreError::NotFound) };
        let name = format!("{uid}{}", kind.file_suffix());
        match dir.read_file(&name, kind.max_bytes()) {
            Err(Errno::NOENT) => Err(StoreError::NotFound),
            Err(e) => Err(io_err(e, format!("read {folder}/{name}"))),
            Ok((raw, _)) => {
                let etag = Etag::of(&raw);
                Ok((raw, etag))
            }
        }
    }

    /// The size of the bytes of version `n`, when its file exists.
    fn version_size(&self, kind: DocKind, dir: &Dir, n: u64) -> Option<u64> {
        dir.stat(&version_file(kind, n)).ok().filter(|s| s.ftype == FType::File).map(|s| s.sig.size)
    }

    /// `Store::history` (5.4). A `limit` above 100 gives 100. With the alert files off (22.10 item 3), an alert has no
    /// history: `NotFound`.
    pub(crate) fn history_sync(
        &self,
        kind: DocKind,
        uid: &Uid,
        before: Option<u64>,
        limit: u32,
    ) -> Result<Vec<VersionMeta>, StoreError> {
        if kind == DocKind::Alert && !self.opts.alerts {
            return Err(StoreError::NotFound);
        }
        let limit = limit.min(MAX_HISTORY_PAGE) as usize;
        let hist = self.hist_dir_of(kind, uid)?;
        let metas = match &hist {
            Some(d) => self.list_versions_of(kind, uid, d)?,
            None => Vec::new(),
        };
        if metas.is_empty() && self.locate_kind(kind, uid)?.is_empty() {
            return Err(StoreError::NotFound);
        }
        let mut out = Vec::new();
        let Some(dir) = hist else { return Ok(out) };
        for n in metas.iter().rev().filter(|n| before.is_none_or(|b| **n < b)) {
            if out.len() >= limit {
                break;
            }
            if let Some(mut m) = self.read_meta_of(kind, &dir, uid, *n)? {
                m.size = if m.kind == VersionKind::Delete { None } else { self.version_size(kind, &dir, *n) };
                out.push(m);
            }
        }
        Ok(out)
    }

    /// `Store::version` (5.4). With the alert files off, an alert has no version: `VersionNotFound`.
    pub(crate) fn version_sync(&self, kind: DocKind, uid: &Uid, n: u64) -> Result<Version, StoreError> {
        if kind == DocKind::Alert && !self.opts.alerts {
            return Err(StoreError::VersionNotFound);
        }
        self.read_version(kind, uid, n)
    }

    /// Reads version `n` of a document of the kind from its version directory. The export and the checks of a
    /// layout read the versions of `.history-alert` with it (22.20).
    pub(crate) fn read_version(&self, kind: DocKind, uid: &Uid, n: u64) -> Result<Version, StoreError> {
        if n == 0 || n > i64::MAX as u64 {
            return Err(StoreError::VersionNotFound);
        }
        let top = kind.history_dir();
        let Some(dir) = self.hist_dir_of(kind, uid)? else { return Err(StoreError::VersionNotFound) };
        let Some(mut meta) = self.read_meta_of(kind, &dir, uid, n)? else { return Err(StoreError::VersionNotFound) };
        let Some(etag) = meta.etag else { return Ok(Version { meta, bytes: None }) };
        let name = version_file(kind, n);
        match dir.read_file(&name, kind.max_bytes()) {
            Err(Errno::NOENT) => Ok(Version { meta, bytes: None }),
            Err(e) => Err(io_err(e, format!("read {top}/{uid}/{name}"))),
            Ok((bytes, _)) => {
                if Etag::of(&bytes) != etag {
                    self.note_ignored(
                        format!("{top}/{uid}/{name}"),
                        "the SHA-256 of the bytes differs from the etag",
                        bytes.len() as u64,
                        false,
                    );
                    return Err(StoreError::VersionNotFound);
                }
                meta.size = Some(bytes.len() as u64);
                Ok(Version { meta, bytes: Some(bytes) })
            }
        }
    }

    /// The uids with a version directory in the history directory of the kind (`.history` or `.history-alert`). Used
    /// by the export and the checks.
    pub(crate) fn history_uids_of(&self, kind: DocKind) -> Result<BTreeMap<Uid, ()>, StoreError> {
        let top = kind.history_dir();
        let mut out = BTreeMap::new();
        let history = match self.root.open_dir(top) {
            Ok(d) => d,
            Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => return Ok(out),
            Err(e) => return Err(io_err(e, format!("open {top}"))),
        };
        for item in history.list().map_err(|e| io_err(e, format!("list {top}")))? {
            if item.name.starts_with('.') {
                continue;
            }
            match Uid::parse(&item.name) {
                Ok(uid) if item.ftype == FType::Dir && item.name_ok => {
                    out.insert(uid, ());
                }
                _ => self.note_ignored(
                    format!("{top}/{}", item.name),
                    &format!("{} that is not a uid directory", item.ftype.describe()),
                    0,
                    false,
                ),
            }
        }
        Ok(out)
    }
}

/// True for a regular file with a name that is valid UTF-8.
fn is_file(item: &DirItem) -> bool {
    item.ftype == FType::File && item.name_ok
}

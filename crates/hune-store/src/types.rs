// SPDX-License-Identifier: MIT OR Apache-2.0
//! The types of the store contract (5.2) and the errors (5.6).
//!
//! The store holds two kinds of document: the dashboard and the alert (22.14). The key of a document is its kind and
//! its uid ([`DocKey`]). A plain [`Uid`] names a dashboard, as its type says. The trait [`StoreDocument`] gives the
//! store the facts of a valid document of each kind: [`CanonicalDocument`] for a dashboard, [`CanonicalAlert`] for an
//! alert. The store has no parser of its own: `hune-core` makes both types.

use std::fmt;
use std::sync::Arc;

pub use hune_core::alert::CanonicalAlert;
pub use hune_core::document::CanonicalDocument;
pub use hune_core::error::ValidationError;
pub use hune_core::etag::Etag;
pub use hune_core::ids::{FolderId, Uid};
pub use hune_core::time::UtcMillis;

/// The largest number of current dashboards in one store (5.7).
pub const MAX_DASHBOARDS: usize = 10_000;
/// The largest number of current alerts in one store (5.7, 22.22).
pub const MAX_ALERTS: usize = 1_000;
/// The largest number of folders in one store (5.7).
pub const MAX_FOLDERS: usize = 1_000;
/// The largest number of characters in one history message (5.7).
pub const MAX_MESSAGE_CHARS: usize = 500;
/// The largest number of characters in `saved_by` (5.7).
pub const MAX_SUBJECT_CHARS: usize = 256;
/// The largest number of versions in one answer of `history` (5.7).
pub const MAX_HISTORY_PAGE: u32 = 100;

/// The error of a value that does not fit its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError(pub String);

impl fmt::Display for TypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TypeError {}

/// The kind of a document of the store (5.2, 22.14). The kind is not a member of the document: it comes from the
/// file name in a volume and from the table in PostgreSQL (22.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DocKind {
    /// A dashboard (section 4).
    Dashboard,
    /// An alert (section 22).
    Alert,
}

impl DocKind {
    /// The text of the kind: `dashboard` or `alert`.
    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Dashboard => "dashboard",
            DocKind::Alert => "alert",
        }
    }

    /// The suffix of the file of a current document and of a version in a volume: `.json` or `.alert.json` (5.9,
    /// 22.10).
    pub(crate) fn file_suffix(self) -> &'static str {
        match self {
            DocKind::Dashboard => ".json",
            DocKind::Alert => ".alert.json",
        }
    }

    /// The name of the history directory of the kind in a volume: `.history` or `.history-alert` (5.9, 22.10).
    pub(crate) fn history_dir(self) -> &'static str {
        match self {
            DocKind::Dashboard => ".history",
            DocKind::Alert => ".history-alert",
        }
    }

    /// The largest document of the kind: `MAX_DOCUMENT_BYTES` or `MAX_ALERT_BYTES` (4.35, 22.22).
    pub(crate) fn max_bytes(self) -> usize {
        match self {
            DocKind::Dashboard => hune_core::limits::MAX_DOCUMENT_BYTES,
            DocKind::Alert => hune_core::limits::MAX_ALERT_BYTES,
        }
    }

    /// The largest number of current documents of the kind in one store (5.7, 22.22).
    pub(crate) fn max_current(self) -> usize {
        match self {
            DocKind::Dashboard => MAX_DASHBOARDS,
            DocKind::Alert => MAX_ALERTS,
        }
    }

    /// Tells if a version of this kind of document can have the version kind `v` (5.2, 22.15). The store never
    /// checks the kind of a write (5.2): only the readers of a layout use this rule.
    pub(crate) fn allows(self, v: VersionKind) -> bool {
        match self {
            DocKind::Dashboard => !matches!(v, VersionKind::Enable | VersionKind::Disable),
            DocKind::Alert => !matches!(v, VersionKind::Import | VersionKind::External | VersionKind::Migrate),
        }
    }
}

impl fmt::Display for DocKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The key of a document of the store: its kind and its uid (22.9, 22.14). The uids of dashboards and the uids of
/// alerts are two name spaces.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocKey {
    /// The kind.
    pub kind: DocKind,
    /// The uid.
    pub uid: Uid,
}

impl DocKey {
    /// The key of a dashboard.
    pub fn dashboard(uid: Uid) -> DocKey {
        DocKey { kind: DocKind::Dashboard, uid }
    }

    /// The key of an alert.
    pub fn alert(uid: Uid) -> DocKey {
        DocKey { kind: DocKind::Alert, uid }
    }
}

impl fmt::Display for DocKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.uid)
    }
}

/// The name of one document in a method of the `Store` trait: its kind and its uid (22.14). A [`Uid`] names a
/// dashboard. A [`DocKey`] names a document of either kind.
pub trait DocName: Send + Sync {
    /// The kind of the document.
    fn kind(&self) -> DocKind;
    /// The uid of the document.
    fn uid(&self) -> &Uid;
    /// The key of the document.
    fn key(&self) -> DocKey {
        DocKey { kind: self.kind(), uid: self.uid().clone() }
    }
}

impl DocName for Uid {
    fn kind(&self) -> DocKind {
        DocKind::Dashboard
    }
    fn uid(&self) -> &Uid {
        self
    }
}

impl DocName for DocKey {
    fn kind(&self) -> DocKind {
        self.kind
    }
    fn uid(&self) -> &Uid {
        &self.uid
    }
}

/// A valid document that the store reads and writes (5.2): the `CanonicalDocument` of the kind `dashboard` or
/// `alert`. Only `hune-core` makes a value: the validation of 4.36 for a dashboard, the class S checks of 22.5 for an
/// alert.
pub trait StoreDocument: Clone + PartialEq + fmt::Debug + Send + Sync + 'static {
    /// The kind of the document.
    const KIND: DocKind;
    /// The format that this binary writes: `FORMAT_VERSION` or `ALERT_FORMAT_VERSION` (4.42, 22.8).
    const FORMAT: u32;
    /// The canonical bytes (4.38, 22.7).
    fn bytes(&self) -> &[u8];
    /// The etag of the canonical bytes (4.39).
    fn etag(&self) -> &Etag;
    /// The member `uid`.
    fn uid(&self) -> &Uid;
    /// The member `title`.
    fn title(&self) -> &str;
    /// The format of the canonical bytes: [`StoreDocument::FORMAT`] for a dashboard, and the lowest format that holds
    /// the document for an alert (22.8 rule 3).
    fn format_version(&self) -> u32;
    /// Tells if bytes that a reader gave with the stored format `format` are the canonical bytes of this document
    /// as the writer makes them. A dashboard of an older format is not. An alert of the format 1 is, when it holds no
    /// destination, because the writer gives the lowest format (22.8 rule 5).
    fn is_current_format(&self, format: u32) -> bool {
        format == Self::FORMAT
    }
    /// Reads stored bytes with the reader chain and the checks of the kind (4.42 and 4.36; 22.8 and 22.5 class S). It
    /// gives the document in the current format and the format of the bytes.
    fn read_stored(bytes: &[u8], expected_uid: Option<&Uid>) -> Result<(Self, u32), Vec<ValidationError>>;
    /// The canonical bytes of the document in an older format of its chain, or `None` (4.42 item 5).
    fn bytes_in_format(&self, format: u32) -> Option<Vec<u8>>;
    /// The work that a catalog entry does one time, off the async workers (3.7): the names of 6.14 of a dashboard.
    fn prepare(&self) {}
    /// The entry of the kind as an entry of either kind.
    fn any_entry(entry: Arc<CatalogEntry<Self>>) -> AnyEntry;
    /// The key of the document.
    fn key(&self) -> DocKey {
        DocKey { kind: Self::KIND, uid: self.uid().clone() }
    }
}

impl StoreDocument for CanonicalDocument {
    const KIND: DocKind = DocKind::Dashboard;
    const FORMAT: u32 = hune_core::document::FORMAT_VERSION;
    fn bytes(&self) -> &[u8] {
        CanonicalDocument::bytes(self)
    }
    fn etag(&self) -> &Etag {
        CanonicalDocument::etag(self)
    }
    fn uid(&self) -> &Uid {
        CanonicalDocument::uid(self)
    }
    fn title(&self) -> &str {
        CanonicalDocument::title(self)
    }
    fn format_version(&self) -> u32 {
        CanonicalDocument::format_version(self)
    }
    fn read_stored(bytes: &[u8], expected_uid: Option<&Uid>) -> Result<(Self, u32), Vec<ValidationError>> {
        hune_core::document::read_stored(bytes, expected_uid).map(|s| (s.doc, s.format))
    }
    fn bytes_in_format(&self, format: u32) -> Option<Vec<u8>> {
        CanonicalDocument::bytes_in_format(self, format)
    }
    fn prepare(&self) {
        let _ = self.names_json();
    }
    fn any_entry(entry: Arc<CatalogEntry<Self>>) -> AnyEntry {
        AnyEntry::Dashboard(entry)
    }
}

impl StoreDocument for CanonicalAlert {
    const KIND: DocKind = DocKind::Alert;
    const FORMAT: u32 = hune_core::alert::ALERT_FORMAT_VERSION;
    fn bytes(&self) -> &[u8] {
        CanonicalAlert::bytes(self)
    }
    fn etag(&self) -> &Etag {
        CanonicalAlert::etag(self)
    }
    fn uid(&self) -> &Uid {
        CanonicalAlert::uid(self)
    }
    fn title(&self) -> &str {
        CanonicalAlert::title(self)
    }
    fn format_version(&self) -> u32 {
        CanonicalAlert::format_version(self)
    }
    fn read_stored(bytes: &[u8], expected_uid: Option<&Uid>) -> Result<(Self, u32), Vec<ValidationError>> {
        hune_core::alert::read_stored_alert(bytes, expected_uid).map(|s| (s.alert, s.format))
    }
    fn is_current_format(&self, format: u32) -> bool {
        format == CanonicalAlert::format_version(self)
    }
    fn bytes_in_format(&self, format: u32) -> Option<Vec<u8>> {
        // The chain of the alert format has no step (22.8 rule 7): the document has one format, the lowest that holds it.
        self.is_current_format(format).then(|| self.bytes().to_vec())
    }
    fn any_entry(entry: Arc<CatalogEntry<Self>>) -> AnyEntry {
        AnyEntry::Alert(entry)
    }
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// A folder title: a text of 1 to 256 characters with no control character.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FolderTitle(String);

impl FolderTitle {
    /// Checks the title.
    pub fn parse(s: &str) -> Result<Self, TypeError> {
        let n = s.chars().count();
        if n == 0 || n > 256 || has_control(s) {
            return Err(TypeError(format!("expected a title of 1 to 256 characters, found {n} characters")));
        }
        Ok(FolderTitle(s.to_owned()))
    }
    /// The title as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The UUID of one save attempt (6.6). Text form: `8-4-4-4-12` lower-case hex.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SaveId([u8; 16]);

impl SaveId {
    /// Makes a save id from 16 raw bytes.
    pub fn from_bytes(b: [u8; 16]) -> Self {
        SaveId(b)
    }
    /// Makes the deterministic save id of one transition: a UUID version 8 from the SHA-256 of the text. The same
    /// text always gives the same id, so two writers of the same transition give the same save id and the store
    /// answers `Replayed` to the second (5.5, rule 3). `hune import-grafana` and the seed use it.
    pub fn of_transition(transition: &str) -> Self {
        let hash = Etag::of(transition.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&hash.as_bytes()[..16]);
        bytes[6] = (bytes[6] & 0x0f) | 0x80;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        SaveId(bytes)
    }
    /// The 16 raw bytes.
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
    /// Reads the canonical text form: 36 characters, lower-case hex, with four `-`.
    pub fn parse(s: &str) -> Result<Self, TypeError> {
        let b = s.as_bytes();
        let err = || TypeError("expected a UUID in the form 8-4-4-4-12 with lower-case hex".to_owned());
        if b.len() != 36 {
            return Err(err());
        }
        let mut out = [0u8; 16];
        let mut n = 0;
        let mut i = 0;
        while i < 36 {
            if i == 8 || i == 13 || i == 18 || i == 23 {
                if b[i] != b'-' {
                    return Err(err());
                }
                i += 1;
                continue;
            }
            let hv = |c: u8| match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                _ => None,
            };
            let hi = hv(b[i]).ok_or_else(err)?;
            let lo = hv(b[i + 1]).ok_or_else(err)?;
            out[n] = (hi << 4) | lo;
            n += 1;
            i += 2;
        }
        Ok(SaveId(out))
    }
}

impl fmt::Display for SaveId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
        )
    }
}

impl fmt::Debug for SaveId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SaveId({self})")
    }
}

/// The author of a write: a ProcurAuth subject, or one of the reserved texts `-`, `external`, `import-grafana` and
/// `seed` (5.2). A text of 1 to 256 characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Subject(String);

impl Subject {
    /// The subject of the mode `open` and of the command line.
    pub const ANONYMOUS: &'static str = "-";
    /// The subject of an outside change (5.5, rule 7).
    pub const EXTERNAL: &'static str = "external";
    /// The subject of the Grafana importer (section 15).
    pub const IMPORT_GRAFANA: &'static str = "import-grafana";
    /// The subject of the seed of a PostgreSQL store: the start of `serve` makes the documents of
    /// `storage.postgres.seed_path` that the store never held (5.45).
    pub const SEED: &'static str = "seed";

    /// Checks the subject: 1 to 256 characters, no control character.
    pub fn parse(s: &str) -> Result<Self, TypeError> {
        let n = s.chars().count();
        if n == 0 || n > MAX_SUBJECT_CHARS || has_control(s) {
            return Err(TypeError(format!("expected a subject of 1 to 256 characters, found {n} characters")));
        }
        Ok(Subject(s.to_owned()))
    }
    /// The subject `-`.
    pub fn anonymous() -> Self {
        Subject(Self::ANONYMOUS.to_owned())
    }
    /// The subject `external`.
    pub fn external() -> Self {
        Subject(Self::EXTERNAL.to_owned())
    }
    /// The subject `import-grafana`.
    pub fn import_grafana() -> Self {
        Subject(Self::IMPORT_GRAFANA.to_owned())
    }
    /// The subject `seed`.
    pub fn seed() -> Self {
        Subject(Self::SEED.to_owned())
    }
    /// The subject as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A history message: a text of 0 to 500 characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Message(String);

impl Message {
    /// Checks the message: 0 to 500 characters.
    pub fn parse(s: &str) -> Result<Self, TypeError> {
        let n = s.chars().count();
        if n > MAX_MESSAGE_CHARS {
            return Err(TypeError(format!("expected a message of 0 to 500 characters, found {n} characters")));
        }
        Ok(Message(s.to_owned()))
    }
    /// The message as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The metadata of one write (5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteMeta {
    /// The author.
    pub saved_by: Subject,
    /// The time of the write, from the clock of the instance, cut to the millisecond.
    pub saved_at: UtcMillis,
    /// The history message.
    pub message: Message,
    /// The id of the save attempt, from `Idempotency-Key`.
    pub save_id: Option<SaveId>,
}

/// The kind of a history version (5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VersionKind {
    /// `Store::create` from the API.
    Create,
    /// `Store::save` from the API.
    Save,
    /// `Store::restore`.
    Restore,
    /// `Store::move_to`.
    Move,
    /// `Store::delete`: a tombstone with no document and no etag.
    Delete,
    /// `hune import-grafana --write`.
    Import,
    /// An outside change that the store found (5.5, rule 7).
    External,
    /// A version that an older release wrote when it changed the format of the documents.
    Migrate,
    /// `Store::save` from the control route of an alert, when `enabled` becomes `true` (22.18). An alert only.
    Enable,
    /// `Store::save` from the control route of an alert, when `enabled` becomes `false` (22.18). An alert only.
    Disable,
}

impl VersionKind {
    /// The text of the kind.
    pub fn as_str(&self) -> &'static str {
        match self {
            VersionKind::Create => "create",
            VersionKind::Save => "save",
            VersionKind::Restore => "restore",
            VersionKind::Move => "move",
            VersionKind::Delete => "delete",
            VersionKind::Import => "import",
            VersionKind::External => "external",
            VersionKind::Migrate => "migrate",
            VersionKind::Enable => "enable",
            VersionKind::Disable => "disable",
        }
    }
    /// Reads the text of a kind.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "create" => VersionKind::Create,
            "save" => VersionKind::Save,
            "restore" => VersionKind::Restore,
            "move" => VersionKind::Move,
            "delete" => VersionKind::Delete,
            "import" => VersionKind::Import,
            "external" => VersionKind::External,
            "migrate" => VersionKind::Migrate,
            "enable" => VersionKind::Enable,
            "disable" => VersionKind::Disable,
            _ => return None,
        })
    }
}

/// The metadata of one history version (5.2, 5.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionMeta {
    /// The uid of the document. The kind of the document comes from the call.
    pub uid: Uid,
    /// The version number, from 1.
    pub version: u64,
    /// The kind of the version.
    pub kind: VersionKind,
    /// The folder of the document at this version.
    pub folder: FolderId,
    /// The etag of the document. Absent for `delete`.
    pub etag: Option<Etag>,
    /// The time of the write.
    pub saved_at: UtcMillis,
    /// The author.
    pub saved_by: Subject,
    /// The history message.
    pub message: Message,
    /// The id of the save attempt.
    pub save_id: Option<SaveId>,
    /// The size of the bytes. Absent for `delete` and for an `external` version without bytes.
    pub size: Option<u64>,
}

/// One history version with its bytes (5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// The metadata.
    pub meta: VersionMeta,
    /// The bytes of the document. Absent for `delete` and for an `external` version without bytes.
    pub bytes: Option<Vec<u8>>,
}

/// A version that passed the validation of 4.36 for a restore (5.4, item 4): its number and its valid document. The
/// type parameter is the kind of the document: a dashboard by default, or a [`CanonicalAlert`] (22.14).
///
/// Only [`ValidVersion::check`] and [`ValidVersion::check_as`] make it, from a version that `Store::version` gave.
/// Thus the document is the document of that version, upgraded in memory to the current format (4.42).
/// `Store::restore_valid` writes it and never parses or validates it again.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidVersion<D: StoreDocument = CanonicalDocument> {
    number: u64,
    doc: D,
    format: u32,
    stored_etag: Etag,
}

impl ValidVersion {
    /// Reads the bytes of a version of the dashboard `uid` with the expected uid `uid` through the reader chain
    /// (4.36, 4.42). See [`ValidVersion::check_as`].
    pub fn check(uid: &Uid, version: &Version) -> Result<ValidVersion, StoreError> {
        Self::check_as(uid, version)
    }
}

impl<D: StoreDocument> ValidVersion<D> {
    /// Reads the bytes of a version of `uid` with the expected uid `uid` through the reader chain and the checks of
    /// the kind `D` (4.36 and 4.42; 22.5 class S and 22.8). A version without bytes, or with bytes that no released
    /// format reads, gives `NotRestorable`. The work is linear in the bytes and uses the CPU: run it in
    /// `spawn_blocking`, never on an async worker and never under a lock of the store.
    pub fn check_as(uid: &Uid, version: &Version) -> Result<ValidVersion<D>, StoreError> {
        let Some(bytes) = &version.bytes else { return Err(StoreError::NotRestorable) };
        let (doc, format) = D::read_stored(bytes, Some(uid)).map_err(|_| StoreError::NotRestorable)?;
        let stored_etag = if doc.is_current_format(format) { *doc.etag() } else { Etag::of(bytes) };
        Ok(ValidVersion { number: version.meta.version, doc, format, stored_etag })
    }

    /// The format of the stored bytes of the version: 1, 2 or the current format.
    pub fn format(&self) -> u32 {
        self.format
    }

    /// The etag that the store keeps for the stored bytes of the version. A restore compares it with the etag of
    /// the metadata of the version. For a version of an older format it is not the etag of [`Self::document`].
    pub fn stored_etag(&self) -> &Etag {
        &self.stored_etag
    }

    /// The number of the version.
    pub fn number(&self) -> u64 {
        self.number
    }

    /// The valid document of the version, in the current format.
    pub fn document(&self) -> &D {
        &self.doc
    }
}

/// The current document of a uid, read from the backend (5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    /// The uid.
    pub uid: Uid,
    /// The folder.
    pub folder: FolderId,
    /// The version number of the head version, or 0 without a head version.
    pub version: u64,
    /// The etag of the stored bytes (4.39, 4.42). For a document of the current format, the etag of the
    /// canonical bytes. For a document of an older format, the SHA-256 of the stored bytes: it stays the same
    /// until a save writes the current format. A write compares `If-Match` with this etag.
    pub etag: Etag,
    /// The format of the stored bytes: 1, 2 or the current format (4.42).
    pub format: u32,
    /// The canonical bytes of the document in the current format. For a document of an older format, these are the
    /// bytes of the document that the reader chain upgraded in memory, and not the stored bytes.
    pub bytes: Arc<Vec<u8>>,
    /// The time of the current version.
    pub saved_at: UtcMillis,
    /// The author of the current version, or `external` after an outside change.
    pub saved_by: Subject,
}

/// The outcome of a write (5.2, 5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The store wrote a new version.
    Written,
    /// The new etag equals the current etag: no version (5.5, rule 5).
    Unchanged,
    /// The `save_id` names an applied version of the same request (5.5, rule 3).
    Replayed,
}

/// The result of a write (5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The uid.
    pub uid: Uid,
    /// The folder after the write.
    pub folder: FolderId,
    /// The version number after the write.
    pub version: u64,
    /// The etag after the write. Absent after a delete.
    pub etag: Option<Etag>,
    /// The outcome.
    pub outcome: Outcome,
}

/// The state of a dashboard that a `Conflict` carries (5.6, 6.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictInfo {
    /// The current etag.
    pub etag: Etag,
    /// The current version number.
    pub version: u64,
    /// The current folder.
    pub folder: FolderId,
    /// The time of the current version.
    pub saved_at: UtcMillis,
    /// The author of the current version.
    pub saved_by: Subject,
}

/// The path of a dashboard file below the root of a volume, for a message: `<folder>/<uid>.json`, or `<uid>.json` for a dashboard
/// without a folder (5.9).
pub fn dashboard_file(folder: &FolderId, uid: &Uid) -> String {
    document_file(DocKind::Dashboard, folder, uid)
}

/// The path of the file of a document below the root of a volume, for a message: `<folder>/<uid>.json` or
/// `<folder>/<uid>.alert.json`, without the folder at the root (5.9, 22.10).
pub fn document_file(kind: DocKind, folder: &FolderId, uid: &Uid) -> String {
    let suffix = kind.file_suffix();
    if folder.is_root() { format!("{uid}{suffix}") } else { format!("{folder}/{uid}{suffix}") }
}

/// One folder of a store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRecord {
    /// The folder id.
    pub id: FolderId,
    /// The folder title.
    pub title: FolderTitle,
}

/// One entry of the catalog (5.2, 5.8). The type parameter is the kind of the document: a dashboard by default, or a
/// [`CanonicalAlert`] for an [`AlertEntry`] (22.14).
#[derive(Debug, Clone)]
pub enum CatalogEntry<D = CanonicalDocument> {
    /// A valid current document.
    Valid {
        /// The current document as the backend gives it.
        current: Current,
        /// The typed document.
        doc: Arc<D>,
    },
    /// A stored document that is not valid. The server does not serve it.
    Invalid {
        /// The uid (the file stem or the row key).
        uid: Uid,
        /// The folder.
        folder: FolderId,
        /// The SHA-256 of the raw bytes (4.39, item 3).
        etag: Etag,
        /// The errors of 4.37.
        errors: Vec<ValidationError>,
    },
}

/// One alert entry of the catalog (22.14).
pub type AlertEntry = CatalogEntry<CanonicalAlert>;

/// One catalog entry of either kind.
#[derive(Debug, Clone)]
pub enum AnyEntry {
    /// A dashboard entry.
    Dashboard(Arc<CatalogEntry>),
    /// An alert entry.
    Alert(Arc<AlertEntry>),
}

impl<D> CatalogEntry<D> {
    /// The uid of the entry.
    pub fn uid(&self) -> &Uid {
        match self {
            CatalogEntry::Valid { current, .. } => &current.uid,
            CatalogEntry::Invalid { uid, .. } => uid,
        }
    }
    /// The folder of the entry.
    pub fn folder(&self) -> &FolderId {
        match self {
            CatalogEntry::Valid { current, .. } => &current.folder,
            CatalogEntry::Invalid { folder, .. } => folder,
        }
    }
    /// The etag of the entry.
    pub fn etag(&self) -> &Etag {
        match self {
            CatalogEntry::Valid { current, .. } => &current.etag,
            CatalogEntry::Invalid { etag, .. } => etag,
        }
    }
}

/// The errors of a store (5.6).
#[derive(Debug, Clone, PartialEq)]
pub enum StoreError {
    /// No current document of the kind with this uid. 404 `not_found`.
    NotFound,
    /// No valid folder with this id. 404 `not_found`.
    FolderNotFound,
    /// No version at this number. 404 `not_found`.
    VersionNotFound,
    /// The uid or the folder id exists. For a uid, the folder of the current dashboard or of
    /// the head version of a deleted dashboard. 409 `already_exists`.
    Exists {
        /// The folder of the uid, when the id is a uid.
        folder: Option<FolderId>,
    },
    /// `if_match` or `expected_folder` differs. 409 `conflict`.
    Conflict(Box<ConflictInfo>),
    /// The folder holds a dashboard, an alert or another entry (22.16). 409 `folder_not_empty`.
    FolderNotEmpty,
    /// The store is read-only: `storage.read_only` is true, or a command opened the volume read-only. This holds for
    /// the dashboards and the alerts. 403 `read_only_store`.
    ReadOnly,
    /// A stored document is not valid in the current format. 422 `stored_document_invalid`.
    Invalid(Vec<ValidationError>),
    /// The version cannot be restored. 422 `not_restorable`.
    NotRestorable,
    /// The `save_id` belongs to a version of another request. 422 `idempotency_key_reused`.
    SaveIdReused,
    /// No space, or a limit of 5.7 or of 22.22. 507 `storage_full`.
    Full,
    /// The backend does not answer, or an I/O error. 503 `storage_unavailable`. The text is
    /// for the log only and never goes to a client.
    Unavailable(String),
    /// The target of an import is not empty. Command line only.
    NotEmpty,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::NotFound => f.write_str("not found"),
            StoreError::FolderNotFound => f.write_str("folder not found"),
            StoreError::VersionNotFound => f.write_str("version not found"),
            StoreError::Exists { .. } => f.write_str("already exists"),
            StoreError::Conflict(c) => write!(f, "conflict: current etag {}", c.etag),
            StoreError::FolderNotEmpty => f.write_str("folder not empty"),
            StoreError::ReadOnly => f.write_str("read-only store"),
            StoreError::Invalid(e) => write!(f, "stored document not valid ({} errors)", e.len()),
            StoreError::NotRestorable => f.write_str("version not restorable"),
            StoreError::SaveIdReused => f.write_str("save id reused by another request"),
            StoreError::Full => f.write_str("storage full"),
            StoreError::Unavailable(s) => write!(f, "storage unavailable: {s}"),
            StoreError::NotEmpty => f.write_str("target store not empty"),
        }
    }
}

impl std::error::Error for StoreError {}

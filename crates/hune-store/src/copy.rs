// SPDX-License-Identifier: MIT OR Apache-2.0
//! `hune copy-store`, `hune export` and `hune import` (5.37 to 5.39, 22.20).
//!
//! The functions read through the `Store` trait and write through the importer of the target.
//! The volume layout writer is in `volume/` (R4). Each function carries the dashboards and the alerts with their
//! versions, and never the state of the alert module (22.21).

use std::fmt;
use std::path::Path;

use crate::store::{AnyStore, DocumentRecord, ImportReport, Importer, Problem, Store};
use crate::types::{DocKind, FolderRecord, StoreError, Subject, VersionKind};
use crate::volume::{DirTarget, VolumeOptions, VolumeStore};

/// The error of a copy, an export or an import.
#[derive(Debug, Clone)]
pub enum TransferError {
    /// A store error.
    Store(StoreError),
    /// The source holds invalid folders, invalid documents or invalid metadata files.
    /// Nothing is written (5.37 item 4, 5.38 item 4, 5.39 item 3).
    InvalidSource(Vec<Problem>),
    /// The verification found a difference (5.37, item 8).
    Verify(String),
    /// An error after the first write: the target can hold a partial copy.
    Partial(Box<TransferError>),
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransferError::Store(e) => write!(f, "{e}"),
            TransferError::InvalidSource(list) => {
                write!(f, "the source has {} problem(s):", list.len())?;
                for p in list {
                    write!(f, "\n{p}")?;
                }
                Ok(())
            }
            TransferError::Verify(m) => write!(f, "verification failed: {m}"),
            TransferError::Partial(e) => {
                write!(f, "{e}; the target can hold a partial copy: remove the target before the next attempt")
            }
        }
    }
}

impl std::error::Error for TransferError {}

impl From<StoreError> for TransferError {
    fn from(e: StoreError) -> Self {
        TransferError::Store(e)
    }
}

enum Sink {
    Store(Importer),
    Dir(DirTarget),
}

impl Sink {
    async fn folder(&mut self, rec: &FolderRecord) -> Result<(), StoreError> {
        match self {
            Sink::Store(i) => i.folder(rec).await,
            Sink::Dir(d) => d.folder(rec).await,
        }
    }
    async fn document(&mut self, rec: &DocumentRecord) -> Result<(), StoreError> {
        match self {
            Sink::Store(i) => i.document(rec).await,
            Sink::Dir(d) => d.document(rec).await,
        }
    }
    async fn finish(self) -> Result<ImportReport, StoreError> {
        match self {
            Sink::Store(i) => i.commit().await,
            Sink::Dir(d) => d.finish().await,
        }
    }
}

async fn check_source(from: &AnyStore) -> Result<(), TransferError> {
    let problems = from.check_consistency().await?;
    if problems.is_empty() { Ok(()) } else { Err(TransferError::InvalidSource(problems)) }
}

/// Reads the folders, then each document with its versions from the lowest number to the highest, and writes them.
async fn pump(from: &AnyStore, sink: &mut Sink) -> Result<(), StoreError> {
    let exporter = from.export_begin().await?;
    for f in exporter.folders().await? {
        sink.folder(&f).await?;
    }
    for key in exporter.uids().await? {
        let rec = exporter.document(&key).await?;
        sink.document(&rec).await?;
    }
    exporter.end().await
}

/// Tells if `b` is the record that the import into PostgreSQL makes of the record `a` of an alert of a volume with no
/// version: the same current alert, and one version 1 of the kind `create` by `-` with the message `import` and the
/// current bytes (22.20 item 6). The time of that version is the time of the import.
fn is_import_of_bare_alert(a: &DocumentRecord, b: &DocumentRecord) -> bool {
    let (Some(cur), [v]) = (&a.current, b.versions.as_slice()) else { return false };
    a.kind == DocKind::Alert
        && a.versions.is_empty()
        && a.current == b.current
        && v.bytes.as_deref() == Some(cur.bytes.as_slice())
        && v.meta.version == 1
        && v.meta.kind == VersionKind::Create
        && v.meta.folder == cur.folder
        && v.meta.saved_by.as_str() == Subject::ANONYMOUS
        && v.meta.message.as_str() == crate::postgres::IMPORT_MESSAGE
        && v.meta.save_id.is_none()
}

async fn run(from: &AnyStore, mut sink: Sink) -> Result<ImportReport, TransferError> {
    pump(from, &mut sink).await.map_err(|e| TransferError::Partial(Box::new(e.into())))?;
    sink.finish().await.map_err(|e| TransferError::Partial(Box::new(e.into())))
}

/// Compares two stores: each folder, each version (metadata and bytes) and each current
/// document (5.37, item 8).
pub async fn verify_equal(a: &AnyStore, b: &AnyStore) -> Result<(), TransferError> {
    let (ea, eb) = (a.export_begin().await?, b.export_begin().await?);
    let (fa, fb) = (ea.folders().await?, eb.folders().await?);
    if fa != fb {
        return Err(TransferError::Verify("the folders differ".to_owned()));
    }
    let (ua, ub) = (ea.uids().await?, eb.uids().await?);
    if ua != ub {
        return Err(TransferError::Verify("the lists of uids differ".to_owned()));
    }
    for key in &ua {
        let (ra, rb) = (ea.document(key).await?, eb.document(key).await?);
        if ra != rb && !is_import_of_bare_alert(&ra, &rb) {
            return Err(TransferError::Verify(format!("the versions or the current document of the {key} differ")));
        }
    }
    ea.end().await?;
    eb.end().await?;
    Ok(())
}

/// Copies a store into an empty store, then verifies the copy (5.37, steps 4 to 8).
/// A volume source MUST be open with `read_only = true`, so it takes no lock (5.37, item 2).
pub async fn copy_store(from: &AnyStore, to: &AnyStore) -> Result<ImportReport, TransferError> {
    check_source(from).await?;
    let importer = to.import_begin().await?;
    let report = run(from, Sink::Store(importer)).await?;
    verify_equal(from, to).await.map_err(|e| TransferError::Partial(Box::new(e)))?;
    Ok(report)
}

/// Writes the whole store as a volume layout into a new or empty directory (5.38).
pub async fn export_to_dir(from: &AnyStore, dir: &Path) -> Result<ImportReport, TransferError> {
    check_source(from).await?;
    let target = DirTarget::create(dir).await?;
    run(from, Sink::Dir(target)).await
}

/// Reads a volume layout into the empty store `to`, then verifies it (5.39).
/// The directory is opened as a read-only volume: no lock, no write, no link followed.
pub async fn import_from_dir(dir: &Path, to: &AnyStore) -> Result<ImportReport, TransferError> {
    // The tools carry the alerts whatever the value of `alerting.enabled` (22.20 item 8).
    let opts = VolumeOptions {
        root: dir.to_owned(),
        read_only: true,
        rescan_interval: std::time::Duration::from_secs(5),
        history_keep: 100,
        alerts: true,
    };
    let source: AnyStore = VolumeStore::open(opts).await.map_err(StoreError::from)?.into();
    check_source(&source).await?;
    let importer = to.import_begin().await?;
    let report = run(&source, Sink::Store(importer)).await?;
    verify_equal(&source, to).await.map_err(|e| TransferError::Partial(Box::new(e)))?;
    Ok(report)
}

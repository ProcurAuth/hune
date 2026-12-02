// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hune store. It holds the `Store` trait (5.3) for the two kinds of document, dashboard and alert (22.14), the
//! volume backend (5.9 to 5.22, 22.10) and the catalog (5.8). It also holds the PostgreSQL backend (5.23 to 5.32,
//! 26.3), `copy_store` (5.37) and the conformance suite (5.33 to 5.36, feature `conformance`).
//!
//! The enum [`AnyStore`] dispatches the calls (rule R8 of 3.4): no `dyn` trait object.
#![forbid(unsafe_code)]

pub mod catalog;
pub mod copy;
pub mod postgres;
pub mod store;
pub mod stores;
pub mod types;
mod upgrade;
pub mod volume;

#[cfg(feature = "conformance")]
pub mod conformance;

pub use catalog::{Catalog, CatalogStats, PollResult, PollSummary, Source, SyncTransition};
pub use copy::{TransferError, copy_store, export_to_dir, import_from_dir, verify_equal};
pub use postgres::{
    MIN_READER, PgOpenError, PgOpenErrorKind, PgOptions, PgOwnerOptions, PgSslMode, PgStore, SCHEMA_VERSION,
    SchemaError, SchemaErrorKind, SchemaEvent, prepare_schema,
};
pub use store::{
    AnyStore, CurrentRecord, Delta, DocumentRecord, EntryKey, EntryMark, EntryProbe, Exporter, FileSig, FolderMark,
    FolderState, ImportReport, Importer, Marks, Problem, Snapshot, Store, StoreEvent,
};
pub use stores::{FileFaults, MemberReport, StartIssue, StoreInfo, StoreKind, StoreSpec, Stores};
pub use types::*;
pub use volume::{OpenError, OpenErrorKind, VolumeOptions, VolumeStore};

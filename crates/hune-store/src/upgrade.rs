// SPDX-License-Identifier: MIT OR Apache-2.0
//! The upgrade of a record of an export to the current format (4.42).
//!
//! An export shows the upgraded form. The current document of a record is already upgraded, because the backends
//! read it through the reader chain. This module upgrades the versions: a version of an older format gets the
//! canonical bytes of the current format and the etag of these bytes. Thus the etag of each version matches the
//! bytes that the export writes, the head version matches the current document, and `import` of the export
//! passes its checks. A version that no released format reads keeps its bytes and its etag. The stores keep their
//! stored bytes: the upgrade changes the record in memory only.

use hune_core::document::{FORMAT_VERSION, read_stored, stored_format};

use crate::store::DocumentRecord;
use crate::types::DocKind;

/// Upgrades each version of an older format in the record. The chain of the alert format has no step (22.8 item 7),
/// so a record of an alert does not change.
pub(crate) fn upgrade_versions(mut rec: DocumentRecord) -> DocumentRecord {
    if rec.kind == DocKind::Alert {
        return rec;
    }
    for v in &mut rec.versions {
        let Some(bytes) = &v.bytes else { continue };
        if !stored_format(bytes).is_some_and(|f| f < FORMAT_VERSION) {
            continue;
        }
        let Ok(stored) = read_stored(bytes, Some(&rec.uid)) else { continue };
        v.meta.etag = Some(*stored.doc.etag());
        v.meta.size = Some(stored.doc.bytes().len() as u64);
        v.bytes = Some(stored.doc.bytes().to_vec());
    }
    rec
}

/// The same work as [`upgrade_versions`], on a thread of the blocking pool: the reader chain uses the CPU, so it
/// never runs on an async worker.
pub(crate) async fn upgrade_versions_off_thread(rec: DocumentRecord) -> Result<DocumentRecord, crate::StoreError> {
    tokio::task::spawn_blocking(move || upgrade_versions(rec))
        .await
        .map_err(|e| crate::StoreError::Unavailable(format!("export task failed: {e}")))
}

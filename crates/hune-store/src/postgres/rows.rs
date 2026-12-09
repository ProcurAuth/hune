// SPDX-License-Identifier: MIT OR Apache-2.0
//! Decoding of rows into the types of the store, and the check of a stored document (5.24, item 8).

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hune_core::error::{ErrorCode, ValidationError};
use hune_core::ids::ROOT_FOLDER_TEXT;
use tokio_postgres::Row;

use crate::store::{EntryMark, FolderMark, FolderState};
use crate::types::{
    CanonicalDocument, CatalogEntry, Current, Etag, FolderId, FolderRecord, FolderTitle, Message, SaveId,
    StoreDocument, StoreError, Subject, Uid, UtcMillis, VersionKind, VersionMeta,
};

/// The answer for a row that the backend cannot decode. A row that breaks a `CHECK` of 5.24
/// cannot exist, so this means a change outside Hune.
pub(super) fn corrupt(what: impl std::fmt::Display) -> StoreError {
    StoreError::Unavailable(format!("a row cannot be decoded: {what}"))
}

/// The `SystemTime` of a `UtcMillis`.
pub(super) fn to_system(t: UtcMillis) -> SystemTime {
    let ms = t.as_millis();
    if ms >= 0 {
        UNIX_EPOCH + Duration::from_millis(ms.unsigned_abs())
    } else {
        UNIX_EPOCH - Duration::from_millis(ms.unsigned_abs())
    }
}

/// The `UtcMillis` of a `SystemTime`, cut to the millisecond.
pub(super) fn from_system(t: SystemTime) -> UtcMillis {
    let ms = match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    };
    UtcMillis::from_millis(ms)
}

/// The instance clock, cut to the millisecond.
pub(super) fn now() -> SystemTime {
    to_system(from_system(SystemTime::now()))
}

pub(super) fn parse_etag(s: &str) -> Result<Etag, StoreError> {
    Etag::parse_hex(s).map_err(|_| corrupt(format!("the etag {s:?} is not 64 hex characters")))
}

pub(super) fn parse_uid(s: &str) -> Result<Uid, StoreError> {
    Uid::parse(s).map_err(|e| corrupt(format!("the uid {s:?}: {e}")))
}

pub(super) fn parse_folder(s: &str) -> Result<FolderId, StoreError> {
    // A value of a column `folder_id` that was null is the root text (see `folder_text`): a dashboard without a folder.
    if s == ROOT_FOLDER_TEXT {
        return Ok(FolderId::root());
    }
    FolderId::parse(s).map_err(|e| corrupt(format!("the folder id {s:?}: {e}")))
}

/// Reads a column `folder_id`. A null is a dashboard without a folder: the text of the root (5.24, rule 9).
pub(super) fn folder_text<I: tokio_postgres::row::RowIndex + std::fmt::Display>(
    row: &Row,
    index: I,
) -> Result<String, tokio_postgres::Error> {
    Ok(row.try_get::<_, Option<String>>(index)?.unwrap_or_else(|| ROOT_FOLDER_TEXT.to_owned()))
}

/// The value to bind for a column `folder_id`: null for the root text, else the text.
pub(super) fn folder_param(text: &str) -> Option<&str> {
    if text == ROOT_FOLDER_TEXT { None } else { Some(text) }
}

fn parse_subject(s: &str) -> Result<Subject, StoreError> {
    Subject::parse(s).map_err(corrupt)
}

pub(super) fn parse_save_id(s: Option<String>) -> Result<Option<SaveId>, StoreError> {
    match s {
        None => Ok(None),
        Some(t) => SaveId::parse(&t).map(Some).map_err(corrupt),
    }
}

fn one(code: ErrorCode, message: &str) -> Vec<ValidationError> {
    vec![ValidationError::new("", code, message)]
}

/// A stored document that passed the check of a row: the reader chain read it, and the column etag is the etag of
/// the stored bytes.
pub(super) struct Classified<D = CanonicalDocument> {
    /// The document, upgraded in memory to the current format (4.42).
    pub doc: D,
    /// The format of the column document: 1, 2 or the current format.
    pub format: u32,
    /// The column `etag`: the SHA-256 of the column document.
    pub etag: Etag,
}

/// Checks a stored document with its column `etag` (5.24, item 8). The document is valid when the reader chain
/// reads it (4.42), its bytes are the canonical bytes in its own format, and the column etag is the SHA-256 of
/// these bytes. For a document of the current format, the etag is the etag of the canonical bytes. The error of a
/// column that is wrong has the code `not_permitted` and names the column. The row is never changed. The type
/// parameter is the kind of the document: the checks of an alert are the class S checks (22.5).
pub(super) fn classify<D: StoreDocument>(
    uid: &Uid,
    document: &str,
    column_etag: &str,
) -> Result<Classified<D>, Vec<ValidationError>> {
    let max = D::KIND.max_bytes();
    if document.len() > max {
        return Err(one(ErrorCode::TooLarge, &format!("the column document has more than {max} bytes")));
    }
    let (doc, format) = D::read_stored(document.as_bytes(), Some(uid))?;
    let canonical = if doc.is_current_format(format) {
        doc.bytes() == document.as_bytes()
    } else {
        doc.bytes_in_format(format).is_some_and(|own| own == document.as_bytes())
    };
    if !canonical {
        return Err(one(ErrorCode::NotPermitted, "the column document is not in canonical form"));
    }
    let etag = Etag::of(document.as_bytes());
    if etag.to_hex() != column_etag {
        return Err(one(ErrorCode::NotPermitted, "the column etag differs from the SHA-256 of the column document"));
    }
    Ok(Classified { doc, format, etag })
}

/// The head version of a uid, as P11 and the join of P5, P7 and P8 give it.
#[derive(Debug, Clone)]
pub(super) struct HeadRow {
    pub version: i64,
    pub etag: Option<String>,
}

/// The fields `version`, `saved_at` and `saved_by` of a `Current` (5.2). The head version gives
/// the number. An outside change (the head etag differs, or no head exists) gives `external`.
pub(super) fn current_fields(
    column_etag: &str,
    updated_at: SystemTime,
    updated_by: &str,
    head: Option<&HeadRow>,
) -> Result<(u64, UtcMillis, Subject), StoreError> {
    let at = from_system(updated_at);
    let n = |v: i64| u64::try_from(v).unwrap_or(0);
    match head {
        Some(h) if h.etag.as_deref() == Some(column_etag) => Ok((n(h.version), at, parse_subject(updated_by)?)),
        Some(h) => Ok((n(h.version), at, Subject::external())),
        None => Ok((0, at, Subject::external())),
    }
}

/// One row of P5, P7 or P8, or of A5, A7 or A8 for an alert.
pub(super) struct DashRow {
    pub uid: String,
    pub folder: String,
    pub etag: String,
    pub document: String,
    pub updated_at: SystemTime,
    pub updated_by: String,
    pub head: Option<HeadRow>,
}

impl DashRow {
    pub(super) fn of(row: &Row) -> Result<DashRow, tokio_postgres::Error> {
        let h_version: Option<i64> = row.try_get("h_version")?;
        let h_etag: Option<String> = row.try_get("h_etag")?;
        Ok(DashRow {
            uid: row.try_get("uid")?,
            folder: folder_text(row, "folder_id")?,
            etag: row.try_get("etag")?,
            document: row.try_get("document")?,
            updated_at: row.try_get("updated_at")?,
            updated_by: row.try_get("updated_by")?,
            head: h_version.map(|version| HeadRow { version, etag: h_etag }),
        })
    }

    /// The catalog entry of the row and its mark. The mark holds the column etag, because the
    /// poll compares it with P6 (A6 for an alert).
    pub(super) fn entry<D: StoreDocument>(&self) -> Result<(Arc<CatalogEntry<D>>, EntryMark), StoreError> {
        let uid = parse_uid(&self.uid)?;
        let folder = parse_folder(&self.folder)?;
        let mark_etag = parse_etag(&self.etag)?;
        let mark = EntryMark { etag: mark_etag, sig: None, ctx: 0 };
        let entry = match classify::<D>(&uid, &self.document, &self.etag) {
            Ok(Classified { doc, format, etag }) => {
                let (version, saved_at, saved_by) =
                    current_fields(&self.etag, self.updated_at, &self.updated_by, self.head.as_ref())?;
                let current = Current {
                    uid,
                    folder,
                    version,
                    etag,
                    format,
                    bytes: Arc::new(doc.bytes().to_vec()),
                    saved_at,
                    saved_by,
                };
                // The names of 6.14 are made here, with the check, so that the first read never makes them on an
                // async worker (3.7).
                doc.prepare();
                CatalogEntry::Valid { current, doc: Arc::new(doc) }
            }
            Err(errors) => CatalogEntry::Invalid { uid, folder, etag: Etag::of(self.document.as_bytes()), errors },
        };
        Ok((Arc::new(entry), mark))
    }
}

/// The stored bytes of a row and their etag (the SHA-256 of the bytes, 4.39). The row must
/// be in the folder: else the answer is `NotFound`.
pub(super) fn raw_of_row(row: &DashRow, folder: &FolderId) -> Result<(Vec<u8>, Etag), StoreError> {
    if parse_folder(&row.folder)? != *folder {
        return Err(StoreError::NotFound);
    }
    let bytes = row.document.clone().into_bytes();
    let etag = Etag::of(&bytes);
    Ok((bytes, etag))
}

/// The state of a folder from a row of P4.
pub(super) fn folder_state(row: &Row) -> Result<(FolderState, FolderMark), StoreError> {
    let id: String = row.try_get("id").map_err(corrupt)?;
    let title: String = row.try_get("title").map_err(corrupt)?;
    let id = parse_folder(&id)?;
    let state = match FolderTitle::parse(&title) {
        Ok(t) => FolderState::Valid(FolderRecord { id, title: t }),
        Err(e) => FolderState::Invalid {
            id,
            errors: vec![ValidationError::new("/title", ErrorCode::BadFormat, e.to_string())],
        },
    };
    Ok((state.clone(), FolderMark { sig: None, state }))
}

/// The metadata of a version from the columns of P20, P21 or P26. The caller gives the uid,
/// the number and the size.
#[allow(clippy::too_many_arguments)]
pub(super) fn version_meta(
    uid: &Uid,
    version: i64,
    kind: &str,
    folder: &str,
    etag: Option<&str>,
    saved_at: SystemTime,
    saved_by: &str,
    message: &str,
    save_id: Option<String>,
    size: Option<u64>,
) -> Result<VersionMeta, StoreError> {
    Ok(VersionMeta {
        uid: uid.clone(),
        version: u64::try_from(version).map_err(|_| corrupt("a negative version number"))?,
        kind: VersionKind::parse(kind).ok_or_else(|| corrupt(format!("the kind {kind:?}")))?,
        folder: parse_folder(folder)?,
        etag: etag.map(parse_etag).transpose()?,
        saved_at: from_system(saved_at),
        saved_by: parse_subject(saved_by)?,
        message: Message::parse(message).map_err(corrupt)?,
        save_id: parse_save_id(save_id)?,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(folder: &str, document: &str) -> DashRow {
        DashRow {
            uid: "d1".to_owned(),
            folder: folder.to_owned(),
            etag: "0".repeat(64),
            document: document.to_owned(),
            updated_at: UNIX_EPOCH,
            updated_by: "user:a".to_owned(),
            head: None,
        }
    }

    #[test]
    fn raw_of_row_gives_the_stored_bytes_and_their_digest() {
        let folder = parse_folder("f").unwrap();
        let (bytes, etag) = raw_of_row(&row("f", "{ not a document"), &folder).unwrap();
        assert_eq!(bytes, b"{ not a document");
        assert_eq!(etag, Etag::of(b"{ not a document"));
    }

    #[test]
    fn raw_of_row_in_another_folder_is_not_found() {
        let other = parse_folder("g").unwrap();
        assert!(matches!(raw_of_row(&row("f", "x"), &other), Err(StoreError::NotFound)));
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The document routes of an alert (30.5 to 30.11): create, read, save, delete, history, restore, move, control and
//! validate. Each route does the steps of 6.28 and 30.20: the shape of the body, the pre-pass of 27.9, the lookup of
//! 27.13, the questions of 27.8, the checks of 22.4 in `spawn_blocking`, then the write.

use super::check;
use super::common::{self, quoted, rfc3339, trim_end};
use super::gate::{self, Named, Others, Target};
use super::prepass::{Pair, pairs_of, write_channels};
use crate::config::LogLevel;
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::handlers::paging::{history_cursor, parse_history_cursor, parse_limit};
use crate::server::handlers::support::{
    StoreOp, check_permit, format_faults, map_store_error, read_folder_id, read_message, run_check, write_meta,
};
use crate::server::headers::{IDEMPOTENT_REPLAYED, etag_header_value};
use crate::server::json::{Member, Shape, parse_and_check_with};
use crate::server::response::{Response, bytes_response, json_response};
use crate::server::state::Services;
use bytes::Bytes;
use http::StatusCode;
use http::header::{ETAG, HeaderValue, LOCATION};
use hune_core::alert::{CanonicalAlert, read_stored_alert, validate_alert, with_enabled};
use hune_core::error::ValidationError;
use hune_core::ids::Uid;
use hune_store::{
    AlertEntry, CatalogEntry, DocKey, Etag, FolderId, MAX_HISTORY_PAGE, Outcome, Saved, Store, StoreError,
    ValidVersion, VersionKind, VersionMeta, WriteMeta,
};
use serde::Serialize;
use std::sync::Arc;

static FOLDER_TEXT: Shape = Shape::Str { min_chars: 1, max_chars: 40 };
static MESSAGE: Shape = Shape::Str { min_chars: 0, max_chars: 500 };
static CREATE_MEMBERS: [Member; 3] = [
    Member { name: "folder", shape: Shape::Nullable(&FOLDER_TEXT), required: true },
    Member { name: "message", shape: MESSAGE, required: false },
    Member { name: "document", shape: Shape::Any, required: true },
];
static CREATE_SHAPE: Shape = Shape::Object(&CREATE_MEMBERS);
static SAVE_MEMBERS: [Member; 2] = [
    Member { name: "message", shape: MESSAGE, required: false },
    Member { name: "document", shape: Shape::Any, required: true },
];
static SAVE_SHAPE: Shape = Shape::Object(&SAVE_MEMBERS);
static RESTORE_MEMBERS: [Member; 2] = [
    Member { name: "version", shape: Shape::Int { min: 1, max: i64::MAX }, required: true },
    Member { name: "message", shape: MESSAGE, required: false },
];
static RESTORE_SHAPE: Shape = Shape::Object(&RESTORE_MEMBERS);
static MOVE_MEMBERS: [Member; 2] = [
    Member { name: "folder", shape: Shape::Nullable(&FOLDER_TEXT), required: true },
    Member { name: "message", shape: MESSAGE, required: false },
];
static MOVE_SHAPE: Shape = Shape::Object(&MOVE_MEMBERS);
static CONTROL_MEMBERS: [Member; 2] = [
    Member { name: "enabled", shape: Shape::Bool, required: true },
    Member { name: "message", shape: MESSAGE, required: false },
];
static CONTROL_SHAPE: Shape = Shape::Object(&CONTROL_MEMBERS);
static DRAFT_MEMBERS: [Member; 3] = [
    Member { name: "uid", shape: FOLDER_TEXT, required: false },
    Member { name: "folder", shape: FOLDER_TEXT, required: false },
    Member { name: "document", shape: Shape::Any, required: true },
];
/// The closed body of the validate route and of the dry run (30.10).
pub static DRAFT_SHAPE: Shape = Shape::Object(&DRAFT_MEMBERS);

/// The text of an unknown alert.
pub const NO_ALERT: &str = "No such alert.";
/// The text of an unknown folder.
pub const NO_FOLDER: &str = "No such folder.";

/// `400 bad_request` for `folder` = `null`: an alert needs a folder (22.17).
fn folder_needed() -> ApiError {
    ApiError::bad_request_errors(
        "The body does not follow the schema.",
        &[ValidationError::new("/folder", hune_core::error::ErrorCode::BadFormat, "an alert needs a folder")],
    )
}

/// Reads the member `folder` of a create or a move: a folder id; `null` gives `400 bad_request` (30.5, 30.7).
fn read_folder(value: &serde_json::Value) -> Result<FolderId, ApiError> {
    match value.as_str() {
        Some(text) => read_folder_id(text, "/folder"),
        None => Err(folder_needed()),
    }
}

/// Writes the log line `alert.changed` (26.19). It holds no document body and no SQL.
#[allow(clippy::too_many_arguments)]
fn log_changed(
    ctx: &Ctx,
    action: &str,
    saved: &Saved,
    from_folder: Option<&str>,
    etag_before: Option<&str>,
    bytes: Option<u64>,
) {
    if saved.outcome != Outcome::Written {
        return;
    }
    ctx.state
        .logger
        .event(LogLevel::Info, "alert.changed")
        .request_id(&ctx.request_id)
        .field("action", action)
        .field("uid", saved.uid.as_str())
        .field("folder", saved.folder.as_str())
        .opt_str("from_folder", from_folder)
        .field("version", saved.version)
        .opt_str("etag_before", etag_before)
        .opt_str("etag_after", saved.etag.as_ref().map(Etag::to_hex).as_deref())
        .field("subject", ctx.subject.as_str())
        .opt_str("save_id", ctx.save_id.map(|s| s.to_string()).as_deref())
        .field("bytes", bytes.map_or(serde_json::Value::Null, serde_json::Value::from))
        .emit();
}

/// Refreshes the catalog entry of the alert after an own write (5.8 item 3), and writes the store events.
async fn refresh(ctx: &Ctx, services: &Services, uid: &Uid) {
    services.catalog.refresh_alert(&services.store, uid).await;
    crate::server::startup::log_store_events(&ctx.state, services.catalog.take_events());
}

/// The time and the author of the version that an answer names (6.13): the write, its replay, or the current version
/// for a write with no change.
async fn stamp(services: &Services, saved: &Saved, meta: &WriteMeta) -> Result<(String, String), ApiError> {
    let own = || (rfc3339(meta.saved_at), meta.saved_by.as_str().to_owned());
    let key = DocKey::alert(saved.uid.clone());
    Ok(match saved.outcome {
        Outcome::Written => own(),
        Outcome::Replayed => match services.store.version(&key, saved.version).await {
            Ok(v) => (rfc3339(v.meta.saved_at), v.meta.saved_by.as_str().to_owned()),
            Err(e) => return Err(map_store_error(&e)),
        },
        Outcome::Unchanged => match services.store.get(&key).await {
            Ok(c) => (rfc3339(c.saved_at), c.saved_by.as_str().to_owned()),
            Err(_) => own(),
        },
    })
}

/// The answer of a create, a save and a restore (30.5): `201` with `Location` for a create, else `200`.
#[derive(Serialize)]
struct WriteAnswer<'a> {
    uid: &'a str,
    folder: &'a str,
    etag: String,
    version: u64,
    saved_at: String,
    saved_by: String,
    noop: bool,
    warnings: &'a [hune_core::report::Warning],
}

fn with_write_headers(mut r: Response, saved: &Saved, etag: &Etag) -> Response {
    let h = r.headers_mut();
    h.insert(ETAG, etag_header_value(etag));
    if saved.outcome == Outcome::Replayed {
        h.insert(IDEMPOTENT_REPLAYED, HeaderValue::from_static("true"));
    }
    r
}

async fn write_answer(
    services: &Services,
    saved: &Saved,
    meta: &WriteMeta,
    warnings: &[hune_core::report::Warning],
    created: bool,
    doc_etag: &Etag,
) -> Result<Response, ApiError> {
    let (saved_at, saved_by) = stamp(services, saved, meta).await?;
    let etag = saved.etag.unwrap_or(*doc_etag);
    let body = WriteAnswer {
        uid: saved.uid.as_str(),
        folder: saved.folder.as_str(),
        etag: etag.to_hex(),
        version: saved.version,
        saved_at,
        saved_by,
        noop: saved.outcome == Outcome::Unchanged,
        warnings,
    };
    let status = if created { StatusCode::CREATED } else { StatusCode::OK };
    let mut r = with_write_headers(json_response(status, &body), saved, &etag);
    // 6.4, 30.5: a reference relative to the target of the request.
    if created && let Ok(v) = HeaderValue::from_str(&format!("alerts/{}", saved.uid.as_str())) {
        r.headers_mut().insert(LOCATION, v);
    }
    Ok(r)
}

/// Maps the error of a write and refreshes the catalog after a conflict, so the next write can pass (7.15).
async fn write_error(ctx: &Ctx, services: &Services, uid: &Uid, e: StoreError) -> ApiError {
    if matches!(e, StoreError::Conflict(_)) {
        refresh(ctx, services, uid).await;
    }
    match e {
        StoreError::NotFound => ApiError::not_found(NO_ALERT),
        other => map_store_error(&other),
    }
}

/// The alert entry of the path, or the error of 27.13 for a uid that the catalog does not hold, with the others of
/// the route. A text of the path that is not a uid names no alert.
async fn lookup(ctx: &Ctx, services: &Services, others: Others<'_>) -> Result<Arc<AlertEntry>, ApiError> {
    if let Some(uid) = common::path_uid(ctx)
        && let Some(entry) = common::entry(services, &uid)
    {
        return Ok(entry);
    }
    Err(gate::unknown(ctx, NO_ALERT, others).await)
}

/// The destinations of the current version of an alert (27.7): none for a stored document that is not valid.
fn stored_pairs(entry: &AlertEntry) -> Vec<Pair> {
    match entry {
        CatalogEntry::Valid { doc, .. } => pairs_of(doc.alert()),
        CatalogEntry::Invalid { .. } => Vec::new(),
    }
}

/// The node A(uid) of an entry.
fn target(entry: &AlertEntry) -> Target<'_> {
    Target::Alert { folder: entry.folder().as_str(), uid: entry.uid().as_str() }
}

// ------------------------------------------------------------------ create (30.5)

/// `POST /api/alerts` (30.5).
pub async fn create(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let body =
        parse_and_check_with(&req.body, &CREATE_SHAPE, &["document"], |v| format_faults(v, &["folder"], false, true))?;
    let folder = read_folder(&body.value["folder"])?;
    let message = read_message(&body.value)?;
    let bytes = body.member_bytes(&req.body, "document").ok_or_else(ApiError::internal)?;
    let services = common::services(&ctx)?;
    // The pre-pass comes before the lookup, so a folder that exists and one that does not get the same work (27.9).
    let named = check::prepass(&ctx, bytes, keys);
    // A create has no stored version, so each destination is new (27.7).
    let writes = write_channels(&named.pairs, &[]);
    let others = Named { sources: &named.sources, channels: &named.channels, writes: &writes };
    if !common::folder_exists(services, &folder) {
        return Err(gate::unknown(&ctx, NO_FOLDER, Others::Named(others)).await);
    }
    if common::folder_is_read_only(services, &folder) {
        return Err(gate::read_only_refusal(&ctx, Target::Folder(folder.as_str())).await);
    }
    gate::write_document(&ctx, Target::Folder(folder.as_str()), others, false).await?;
    let asked = check::asked(&ctx, &named, true, &[]);
    let checked = check::check_write(&ctx, req.place.take(), bytes.to_vec(), None, asked, true).await?;
    let valid = check::valid_or_error(&ctx, checked)?;
    // 30.3: the uids `validate`, `dry-run` and `run-query` are route words, after step 9 of 22.4.
    if let Some(fault) = hune_core::alert::create_uid_fault(valid.alert.uid()) {
        return Err(ApiError::invalid_document(&[fault]));
    }
    let uid = valid.alert.uid().clone();
    // 27.13 rule 6: a uid that a store holds, also a deleted alert, gives `409 already_exists` after `alert.read` on
    // the alert, in the folder of its last version.
    // A failed read gives its error: the create must not reach `409 already_exists` with no question.
    let held = match common::entry(services, &uid) {
        Some(entry) => Some(entry.folder().clone()),
        None => match services.store.history(&DocKey::alert(uid.clone()), None, 1).await {
            Ok(v) => v.into_iter().next().map(|m| m.folder),
            Err(StoreError::NotFound) => None,
            Err(e) => return Err(map_store_error(&e)),
        },
    };
    if let Some(held_folder) = held {
        return Err(gate::already_exists(&ctx, held_folder.as_str(), uid.as_str()).await);
    }
    let meta = write_meta(&ctx, message);
    let op = StoreOp::begin(&ctx, "create");
    let result = services.store.create(&folder, &valid.alert, VersionKind::Create, &meta).await;
    op.end(&ctx.state, "create", &result);
    let saved = match result {
        Ok(s) => s,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    refresh(&ctx, services, &uid).await;
    log_changed(&ctx, "create", &saved, None, None, Some(valid.alert.bytes().len() as u64));
    write_answer(services, &saved, &meta, &valid.warnings, true, valid.alert.etag()).await
}

// ------------------------------------------------------------------ read (30.6)

/// `GET /api/alerts/{uid}` (30.6): the document in canonical order, its metadata, its flags and its state.
pub async fn get(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let services = common::services(&ctx)?;
    let entry = lookup(&ctx, services, Others::None).await?;
    gate::read(&ctx, entry.folder().as_str(), entry.uid().as_str()).await?;
    let CatalogEntry::Valid { current, doc } = &*entry else {
        let CatalogEntry::Invalid { errors, .. } = &*entry else { return Err(ApiError::internal()) };
        return Err(ApiError::stored_document_invalid(errors));
    };
    let uid = &current.uid;
    let read_only = common::alert_is_read_only(services, uid);
    let flags = gate::alert_flags(&ctx, current.folder.as_str(), uid.as_str(), read_only).await?;
    let input = super::status::StatusInput {
        uid: uid.as_str(),
        folder: current.folder.as_str(),
        alert: Some(doc.alert()),
        read_only,
    };
    let status = super::status::statuses(&ctx, std::slice::from_ref(&input))
        .await
        .and_then(|mut m| m.remove(uid.as_str()))
        .map_or_else(|| "null".to_owned(), |s| serde_json::to_string(&s).unwrap_or_else(|_| "null".to_owned()));
    let stale = if services.store.is_stale(&DocKey::alert(uid.clone())) { ",\"stale\":\"file_invalid\"" } else { "" };
    let head = format!(
        "{{\"uid\":{},\"folder\":{},\"etag\":{},\"version\":{},\"updated_at\":{},\"updated_by\":{},\"access\":{},\"read_only\":{}{},\"document\":",
        quoted(uid.as_str()),
        quoted(current.folder.as_str()),
        quoted(&current.etag.to_hex()),
        current.version,
        quoted(&rfc3339(current.saved_at)),
        quoted(current.saved_by.as_str()),
        serde_json::to_string(&flags).map_err(|_| ApiError::internal())?,
        read_only,
        stale,
    );
    let mut body = Vec::with_capacity(head.len() + doc.bytes().len() + status.len() + 16);
    body.extend_from_slice(head.as_bytes());
    body.extend_from_slice(trim_end(doc.bytes()));
    body.extend_from_slice(b",\"status\":");
    body.extend_from_slice(status.as_bytes());
    body.push(b'}');
    let mut r = bytes_response(StatusCode::OK, "application/json", Bytes::from(body));
    r.headers_mut().insert(ETAG, etag_header_value(&current.etag));
    Ok(r)
}

// ------------------------------------------------------------------ save and delete (30.7)

/// `PUT /api/alerts/{uid}` (30.7).
pub async fn save(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let body = parse_and_check_with(&req.body, &SAVE_SHAPE, &["document"], |v| format_faults(v, &[], false, true))?;
    let message = read_message(&body.value)?;
    let bytes = body.member_bytes(&req.body, "document").ok_or_else(ApiError::internal)?;
    let services = common::services(&ctx)?;
    let named = check::prepass(&ctx, bytes, keys);
    // An alert that the catalog does not hold has no stored version, so each destination is new (27.7, 27.13).
    let unknown_writes = write_channels(&named.pairs, &[]);
    let unknown = Named { sources: &named.sources, channels: &named.channels, writes: &unknown_writes };
    let entry = lookup(&ctx, services, Others::Named(unknown)).await?;
    let uid = entry.uid().clone();
    if common::alert_is_read_only(services, &uid) {
        return Err(gate::read_only_refusal(&ctx, target(&entry)).await);
    }
    // The question 4 compares with the stored version of the same uid (27.7). A stored version that is not valid
    // holds no destination that Hune can trust, so each destination is new.
    let stored = stored_pairs(&entry);
    let writes = write_channels(&named.pairs, &stored);
    let others = Named { sources: &named.sources, channels: &named.channels, writes: &writes };
    gate::write_document(&ctx, target(&entry), others, false).await?;
    let asked = check::asked(&ctx, &named, true, &stored);
    let checked = check::check_write(&ctx, req.place.take(), bytes.to_vec(), Some(uid.clone()), asked, true).await?;
    let valid = check::valid_or_error(&ctx, checked)?;
    let if_match = ctx.if_match.ok_or_else(ApiError::internal)?;
    // The folder of the decision is the folder that the store compares (30.7 step 7, 27.4).
    let folder = entry.folder().clone();
    let etag_before = entry.etag().to_hex();
    let meta = write_meta(&ctx, message);
    let op = StoreOp::begin(&ctx, "save");
    let result = services.store.save(&valid.alert, &if_match, &folder, VersionKind::Save, &meta).await;
    op.end(&ctx.state, "save", &result);
    let saved = match result {
        Ok(s) => s,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    refresh(&ctx, services, &uid).await;
    log_changed(&ctx, "save", &saved, None, Some(&etag_before), Some(valid.alert.bytes().len() as u64));
    write_answer(services, &saved, &meta, &valid.warnings, false, valid.alert.etag()).await
}

#[derive(Serialize)]
struct DeleteAnswer<'a> {
    uid: &'a str,
    version: u64,
    deleted: bool,
    saved_at: String,
    saved_by: String,
}

/// `DELETE /api/alerts/{uid}` (30.7): a version of the kind `delete`. After it, the routes of the uid answer as for
/// an unknown uid (27.13).
pub async fn delete(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let services = common::services(&ctx)?;
    let entry = lookup(&ctx, services, Others::None).await?;
    let uid = entry.uid().clone();
    if common::alert_is_read_only(services, &uid) {
        return Err(gate::read_only_refusal(&ctx, target(&entry)).await);
    }
    gate::write_use(&ctx, target(&entry)).await?;
    let if_match = ctx.if_match.ok_or_else(ApiError::internal)?;
    let folder = entry.folder().clone();
    let etag_before = entry.etag().to_hex();
    let meta = write_meta(&ctx, hune_store::Message::default());
    let op = StoreOp::begin(&ctx, "delete");
    let result = services.store.delete(&DocKey::alert(uid.clone()), &if_match, &folder, &meta).await;
    op.end(&ctx.state, "delete", &result);
    let saved = match result {
        Ok(s) => s,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    refresh(&ctx, services, &uid).await;
    log_changed(&ctx, "delete", &saved, None, Some(&etag_before), None);
    let (saved_at, saved_by) = stamp(services, &saved, &meta).await?;
    let body = DeleteAnswer { uid: uid.as_str(), version: saved.version, deleted: true, saved_at, saved_by };
    let mut r = json_response(StatusCode::OK, &body);
    if saved.outcome == Outcome::Replayed {
        r.headers_mut().insert(IDEMPOTENT_REPLAYED, HeaderValue::from_static("true"));
    }
    Ok(r)
}

// ------------------------------------------------------------------ history (30.8)

#[derive(Serialize)]
struct HistoryItem {
    version: u64,
    kind: &'static str,
    etag: Option<String>,
    saved_at: String,
    saved_by: String,
    message: String,
    folder: String,
    size: Option<u64>,
}

fn history_item(m: &VersionMeta) -> HistoryItem {
    HistoryItem {
        version: m.version,
        kind: m.kind.as_str(),
        etag: m.etag.as_ref().map(Etag::to_hex),
        saved_at: rfc3339(m.saved_at),
        saved_by: m.saved_by.as_str().to_owned(),
        message: m.message.as_str().to_owned(),
        folder: m.folder.as_str().to_owned(),
        size: m.size,
    }
}

#[derive(Serialize)]
struct HistoryPage {
    items: Vec<HistoryItem>,
    next: Option<String>,
}

/// The questions of the two history routes (30.8): `server.history` first, at step 6 of 6.28, then `alert.read`, then
/// `404 history_unavailable` for an alert of a read-only store.
async fn history_gate(ctx: &Ctx, services: &Services) -> Result<Uid, ApiError> {
    let entry = lookup(ctx, services, Others::None).await?;
    let uid = entry.uid().clone();
    gate::history(ctx, entry.folder().as_str(), uid.as_str(), common::alert_is_read_only(services, &uid)).await?;
    Ok(uid)
}

/// `GET /api/alerts/{uid}/history` (30.8): the versions, the newest first.
pub async fn history(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let limit = parse_limit(ctx.query.get("limit"), MAX_HISTORY_PAGE)?;
    let before = ctx.query.get("after").map(parse_history_cursor).transpose()?;
    let services = common::services(&ctx)?;
    let uid = history_gate(&ctx, services).await?;
    let key = DocKey::alert(uid);
    let op = StoreOp::begin(&ctx, "history");
    let result = services.store.history(&key, before, limit).await;
    op.end(&ctx.state, "history", &result);
    let versions = result.map_err(|e| map_store_error(&e))?;
    let mut next = None;
    if versions.len() == limit as usize
        && let Some(last) = versions.last()
    {
        let more = services.store.history(&key, Some(last.version), 1).await.map_err(|e| map_store_error(&e))?;
        if !more.is_empty() {
            next = Some(history_cursor(last.version));
        }
    }
    Ok(json_response(StatusCode::OK, &HistoryPage { items: versions.iter().map(history_item).collect(), next }))
}

/// `GET /api/alerts/{uid}/history/{n}` (30.8): one version with the member `document`.
pub async fn version(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let n_text = ctx.params.get("n").unwrap_or("");
    let n = match n_text.parse::<u64>() {
        Ok(n) if n >= 1 && n_text.bytes().all(|b| b.is_ascii_digit()) && !n_text.starts_with('0') => n,
        _ => return Err(ApiError::bad_request("The version must be a whole number from 1.")),
    };
    let services = common::services(&ctx)?;
    let uid = history_gate(&ctx, services).await?;
    // The permit comes before the store read, so a request that waits holds no bytes of a version (6.27).
    let permit = check_permit(&ctx.state, &ctx.subject).await?;
    let op = StoreOp::begin(&ctx, "version");
    let result = services.store.version(&DocKey::alert(uid.clone()), n).await;
    op.end(&ctx.state, "version", &result);
    let v = result.map_err(|e| map_store_error(&e))?;
    let document: Vec<u8> = match v.bytes {
        None => b"null".to_vec(),
        Some(bytes) => {
            // The reader chain of 22.8 reads the version in `spawn_blocking` (6.27).
            let read = run_check(&ctx.state, permit, None, move || {
                read_stored_alert(&bytes, None).map(|s| trim_end(s.alert.bytes()).to_vec())
            })
            .await?;
            read.map_err(|errors| ApiError::stored_document_invalid(&errors))?
        }
    };
    let item = serde_json::to_string(&history_item(&v.meta)).map_err(|_| ApiError::internal())?;
    let mut body = item.into_bytes();
    body.pop();
    body.extend_from_slice(b",\"document\":");
    body.extend_from_slice(&document);
    body.push(b'}');
    let mut r = bytes_response(StatusCode::OK, "application/json", Bytes::from(body));
    if let Some(etag) = &v.meta.etag {
        r.headers_mut().insert(ETAG, etag_header_value(etag));
    }
    Ok(r)
}

// ------------------------------------------------------------------ restore (30.7)

/// What the checks of a version give for a restore (30.7).
enum Restorable {
    Yes(Box<ValidVersion<CanonicalAlert>>, Vec<hune_core::report::Warning>),
    /// A deletion version, or a version that fails a class S check: `422 not_restorable`.
    No,
    /// A version that fails only a class C check: `422 invalid_document`.
    Invalid(Vec<ValidationError>),
}

/// `POST /api/alerts/{uid}/restore` (30.7, 27.8): the use alone first, then the read of the version, its checks in
/// `spawn_blocking`, then the others of the restored version and the use.
pub async fn restore(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let body = parse_and_check_with(&req.body, &RESTORE_SHAPE, &[], |v| format_faults(v, &[], false, true))?;
    let message = read_message(&body.value)?;
    let number = body.value["version"].as_u64().ok_or_else(ApiError::internal)?;
    let services = common::services(&ctx)?;
    let entry = lookup(&ctx, services, Others::None).await?;
    let uid = entry.uid().clone();
    if common::alert_is_read_only(services, &uid) {
        return Err(gate::read_only_refusal(&ctx, target(&entry)).await);
    }
    // The use alone: the others name the sources and the channels of the version, which Hune has not read yet.
    gate::write_use(&ctx, target(&entry)).await?;
    let permit = check_permit(&ctx.state, &ctx.subject).await?;
    let op = StoreOp::begin(&ctx, "version");
    let read = services.store.version(&DocKey::alert(uid.clone()), number).await;
    op.end(&ctx.state, "version", &read);
    let version = read.map_err(|e| map_store_error(&e))?;
    let state = Arc::clone(&ctx.state);
    let expected = uid.clone();
    let checked = run_check(&ctx.state, permit, req.place.take(), move || {
        let Ok(valid) = ValidVersion::<CanonicalAlert>::check_as(&expected, &version) else { return Restorable::No };
        let crate::config::AlertingConfig::Enabled(keys) = &state.config.alerting else { return Restorable::No };
        let config = crate::alerting::ConfigChecks::new(&state.config, keys);
        let (errors, warnings) = hune_core::alert::check_class_c(valid.document().alert(), &config);
        if errors.is_empty() { Restorable::Yes(Box::new(valid), warnings) } else { Restorable::Invalid(errors) }
    })
    .await?;
    let (valid, warnings) = match checked {
        Restorable::Yes(v, w) => (v, w),
        Restorable::No => return Err(ApiError::new(Code::NotRestorable, "This version cannot be restored.")),
        Restorable::Invalid(errors) => return Err(ApiError::invalid_document(&errors)),
    };
    // The others of the restored version, then the use (27.8): `alert.read` on A(uid), `source.query` on each
    // source and `channel.notify` on each channel. A write route never uses a kept answer.
    let alert = valid.document().alert();
    let sources: Vec<String> = alert.sources().into_iter().map(str::to_owned).collect();
    let channels: Vec<String> = alert.channels().map(str::to_owned).collect();
    // A restore of a version compares with the current version (27.7).
    let writes = write_channels(&pairs_of(alert), &stored_pairs(&entry));
    let named = Named { sources: &sources, channels: &channels, writes: &writes };
    gate::write_document(&ctx, target(&entry), named, true).await?;
    let if_match = ctx.if_match.ok_or_else(ApiError::internal)?;
    let folder = entry.folder().clone();
    let etag_before = entry.etag().to_hex();
    let meta = write_meta(&ctx, message);
    let op = StoreOp::begin(&ctx, "restore");
    let result = services.store.restore_valid(&*valid, Some(&if_match), Some(&folder), &meta).await;
    op.end(&ctx.state, "restore", &result);
    let saved = match result {
        Ok(s) => s,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    refresh(&ctx, services, &uid).await;
    log_changed(&ctx, "restore", &saved, None, Some(&etag_before), Some(valid.document().bytes().len() as u64));
    write_answer(services, &saved, &meta, &warnings, false, valid.document().etag()).await
}

// ------------------------------------------------------------------ move (30.7)

#[derive(Serialize)]
struct MoveAnswer<'a> {
    uid: &'a str,
    folder: &'a str,
    etag: String,
    version: u64,
    saved_at: String,
    saved_by: String,
    noop: bool,
}

/// `POST /api/alerts/{uid}/move` (30.7): the bytes and the etag stay.
pub async fn move_to(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let body = parse_and_check_with(&req.body, &MOVE_SHAPE, &[], |v| format_faults(v, &["folder"], false, true))?;
    let target_folder = read_folder(&body.value["folder"])?;
    let message = read_message(&body.value)?;
    let services = common::services(&ctx)?;
    let entry = lookup(&ctx, services, Others::None).await?;
    let uid = entry.uid().clone();
    if !common::folder_exists(services, &target_folder) {
        // 27.13 rule 5: the other permission names the alert, which exists.
        let others = Others::Alert { folder: entry.folder().as_str(), uid: uid.as_str() };
        return Err(gate::unknown(&ctx, NO_FOLDER, others).await);
    }
    // 27.18 rule 1: a move needs a writable store (`storage.read_only = false`).
    if common::alert_is_read_only(services, &uid) {
        return Err(gate::read_only_refusal(&ctx, target(&entry)).await);
    }
    if common::folder_is_read_only(services, &target_folder) {
        return Err(gate::read_only_refusal(&ctx, Target::Folder(target_folder.as_str())).await);
    }
    gate::move_alert(&ctx, entry.folder().as_str(), uid.as_str(), target_folder.as_str()).await?;
    let if_match = ctx.if_match.ok_or_else(ApiError::internal)?;
    let from = entry.folder().clone();
    let etag = *entry.etag();
    let meta = write_meta(&ctx, message);
    let op = StoreOp::begin(&ctx, "move_to");
    let result = services.store.move_to(&DocKey::alert(uid.clone()), &target_folder, &if_match, &from, &meta).await;
    op.end(&ctx.state, "move_to", &result);
    let saved = match result {
        Ok(s) => s,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    refresh(&ctx, services, &uid).await;
    log_changed(&ctx, "move", &saved, Some(from.as_str()), Some(&etag.to_hex()), None);
    let (saved_at, saved_by) = stamp(services, &saved, &meta).await?;
    let etag = saved.etag.unwrap_or(etag);
    let answer = MoveAnswer {
        uid: uid.as_str(),
        folder: saved.folder.as_str(),
        etag: etag.to_hex(),
        version: saved.version,
        saved_at,
        saved_by,
        noop: saved.outcome == Outcome::Unchanged,
    };
    Ok(with_write_headers(json_response(StatusCode::OK, &answer), &saved, &etag))
}

// ------------------------------------------------------------------ control (30.9)

#[derive(Serialize)]
struct ControlAnswer<'a> {
    uid: &'a str,
    enabled: bool,
    etag: String,
    version: u64,
    saved_at: String,
    saved_by: String,
    noop: bool,
}

/// An etag that no document has (32 zero bytes). A store that compares it with the current etag gives
/// `409 conflict`, after the check of the `save_id` (6.6).
fn no_document_etag() -> Etag {
    Etag::from_bytes([0; 32])
}

/// `POST /api/alerts/{uid}/control` (30.9, 22.18): changes the member `enabled` and nothing else. The use is
/// `alert.control` alone (27.10).
pub async fn control(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let body = parse_and_check_with(&req.body, &CONTROL_SHAPE, &[], |v| format_faults(v, &[], false, true))?;
    let enabled = body.value["enabled"].as_bool().ok_or_else(ApiError::internal)?;
    let message = read_message(&body.value)?;
    let services = common::services(&ctx)?;
    let entry = lookup(&ctx, services, Others::None).await?;
    let uid = entry.uid().clone();
    if common::alert_is_read_only(services, &uid) {
        return Err(gate::read_only_refusal(&ctx, target(&entry)).await);
    }
    gate::control(&ctx, target(&entry)).await?;
    let if_match = ctx.if_match.ok_or_else(ApiError::internal)?;
    // 22.18 rule 1, 30.9: the route reads the current alert from the store. The catalog of this instance can lag the
    // store, and a version made from an older document would write its queries and its channels again, with no
    // question of 27.7 (27.10).
    let op = StoreOp::begin(&ctx, "get");
    let read = services.store.get(&DocKey::alert(uid.clone())).await;
    op.end(&ctx.state, "get", &read);
    let current = match read {
        Ok(c) => c,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    // The checks of 22.18 in `spawn_blocking`: an enable runs the class S and the class C checks on the result, and a
    // disable runs the class S checks as a self-check. The same value changes no byte and runs no check (30.9).
    let permit = check_permit(&ctx.state, &ctx.subject).await?;
    let state = Arc::clone(&ctx.state);
    let bytes = Arc::clone(&current.bytes);
    let expected = uid.clone();
    let checked = run_check(&ctx.state, permit, req.place.take(), move || {
        let stored = read_stored_alert(&bytes, Some(&expected)).map_err(|e| (true, e))?.alert;
        if stored.alert().enabled == enabled {
            return Ok(stored);
        }
        let changed = with_enabled(stored.alert(), enabled).map_err(|e| (true, e))?;
        if enabled {
            let crate::config::AlertingConfig::Enabled(keys) = &state.config.alerting else {
                return Err((true, Vec::new()));
            };
            let config = crate::alerting::ConfigChecks::new(&state.config, keys);
            validate_alert(changed.bytes(), Some(&expected), &config).map(|v| v.alert).map_err(|e| (false, e))
        } else {
            read_stored_alert(changed.bytes(), Some(&expected)).map(|s| s.alert).map_err(|e| (true, e))
        }
    })
    .await?;
    let changed = match checked {
        Ok(c) => c,
        Err((false, errors)) => return Err(ApiError::invalid_document(&errors)),
        Err((true, _)) => return Err(ApiError::internal()),
    };
    // The folder of the decision is the folder that the store compares (27.4). The bytes come from the version of
    // `current`, so the store must compare `If-Match` with that version: a different `If-Match` gives
    // `409 conflict`, also for the same value, and a replay of the key keeps its answer (6.6).
    let folder = entry.folder().clone();
    let etag_before = current.etag.to_hex();
    let precondition = if current.etag == if_match { if_match } else { no_document_etag() };
    let kind = if enabled { VersionKind::Enable } else { VersionKind::Disable };
    let meta = write_meta(&ctx, message);
    let op = StoreOp::begin(&ctx, "save");
    let result = services.store.save(&changed, &precondition, &folder, kind, &meta).await;
    op.end(&ctx.state, "save", &result);
    let saved = match result {
        Ok(s) => s,
        Err(e) => return Err(write_error(&ctx, services, &uid, e).await),
    };
    refresh(&ctx, services, &uid).await;
    log_changed(&ctx, kind.as_str(), &saved, None, Some(&etag_before), Some(changed.bytes().len() as u64));
    let (saved_at, saved_by) = stamp(services, &saved, &meta).await?;
    let etag = saved.etag.unwrap_or(*changed.etag());
    let answer = ControlAnswer {
        uid: uid.as_str(),
        enabled,
        etag: etag.to_hex(),
        version: saved.version,
        saved_at,
        saved_by,
        noop: saved.outcome == Outcome::Unchanged,
    };
    Ok(with_write_headers(json_response(StatusCode::OK, &answer), &saved, &etag))
}

// ------------------------------------------------------------------ the draft of validate and dry run (30.10)

/// The target of a draft (30.10): a saved alert under edit, or a new alert in a folder.
pub enum DraftTarget {
    /// A saved alert of the catalog.
    Saved(Arc<AlertEntry>),
    /// A folder of the catalog.
    New(FolderId),
}

impl DraftTarget {
    /// The node of the questions.
    pub fn node(&self) -> Target<'_> {
        match self {
            DraftTarget::Saved(e) => target(e),
            DraftTarget::New(f) => Target::Folder(f.as_str()),
        }
    }

    /// The uid that the member `uid` of the document MUST equal (30.10).
    pub fn expected_uid(&self) -> Option<Uid> {
        match self {
            DraftTarget::Saved(e) => Some(e.uid().clone()),
            DraftTarget::New(_) => None,
        }
    }
}

/// Reads the body of 30.10 and finds its target: exactly one of `uid` and `folder` (`400`), the lookup of 27.13 with
/// the others of the route, then the refusal of a read-only store (27.18 rule 2).
pub async fn draft_target(
    ctx: &Ctx,
    services: &Services,
    value: &serde_json::Value,
    others: Others<'_>,
) -> Result<DraftTarget, ApiError> {
    let uid = value.get("uid").and_then(serde_json::Value::as_str);
    let folder = value.get("folder").and_then(serde_json::Value::as_str);
    let target = match (uid, folder) {
        (Some(u), None) => match Uid::parse(u).ok().and_then(|u| common::entry(services, &u)) {
            Some(entry) => DraftTarget::Saved(entry),
            None => return Err(gate::unknown(ctx, NO_ALERT, others).await),
        },
        (None, Some(f)) => {
            let folder = read_folder_id(f, "/folder")?;
            if !common::folder_exists(services, &folder) {
                return Err(gate::unknown(ctx, NO_FOLDER, others).await);
            }
            DraftTarget::New(folder)
        }
        _ => return Err(ApiError::bad_request("The body holds exactly one of uid and folder.")),
    };
    let read_only = match &target {
        DraftTarget::Saved(e) => common::alert_is_read_only(services, e.uid()),
        DraftTarget::New(f) => common::folder_is_read_only(services, f),
    };
    if read_only {
        return Err(gate::read_only_refusal(ctx, target.node()).await);
    }
    Ok(target)
}

/// The format faults of a draft body: `uid` and `folder` are ids of 4.3.
pub fn draft_faults(v: &serde_json::Value) -> Vec<ValidationError> {
    format_faults(v, &["uid", "folder"], false, false)
}

#[derive(Serialize)]
struct ValidateAnswer<'a> {
    valid: bool,
    etag: Option<String>,
    canonical: Option<String>,
    warnings: &'a [hune_core::report::Warning],
    errors: &'a [ValidationError],
}

/// `POST /api/alerts/validate` (30.11): the steps 2 to 9 of 22.4 after the use alone. It answers `200` also for a
/// draft with errors, sends no query and writes nothing.
pub async fn validate(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let body = parse_and_check_with(&req.body, &DRAFT_SHAPE, &["document"], draft_faults)?;
    let bytes = body.member_bytes(&req.body, "document").ok_or_else(ApiError::internal)?.to_vec();
    let services = common::services(&ctx)?;
    let target = draft_target(&ctx, services, &body.value, Others::None).await?;
    gate::write_use(&ctx, target.node()).await?;
    let expected = target.expected_uid();
    let permit = check_permit(&ctx.state, &ctx.subject).await?;
    let state = Arc::clone(&ctx.state);
    let result = run_check(&ctx.state, permit, req.place.take(), move || {
        let crate::config::AlertingConfig::Enabled(keys) = &state.config.alerting else { return None };
        let config = crate::alerting::ConfigChecks::new(&state.config, keys);
        Some(validate_alert(&bytes, expected.as_ref(), &config))
    })
    .await?
    .ok_or_else(ApiError::internal)?;
    let answer = match &result {
        Ok(v) => ValidateAnswer {
            valid: true,
            etag: Some(v.alert.etag().to_hex()),
            canonical: Some(String::from_utf8_lossy(v.alert.bytes()).into_owned()),
            warnings: &v.warnings,
            errors: &[],
        },
        Err(errors) => ValidateAnswer { valid: false, etag: None, canonical: None, warnings: &[], errors },
    };
    Ok(json_response(StatusCode::OK, &answer))
}

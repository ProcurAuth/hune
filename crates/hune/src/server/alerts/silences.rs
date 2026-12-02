// SPDX-License-Identifier: MIT OR Apache-2.0
//! The silence routes (30.16): create, list and cancel. A silence is a state row (25.13), not a document: it works
//! for an alert or a folder of a read-only store (27.18 rule 8). The use is `alert.control` on A(uid) or on F(f)
//! (27.10).

use super::common::{self, rfc3339};
use super::gate::{self, Others, Target};
use super::incidents::{RowCursor, is_uuid_text, next_cursor, pick_rows};
use super::limits::{MAX_ACTIVE_SILENCES, MAX_ROWS_EXAMINED, MAX_SILENCES_PER_HOUR};
use super::session::MAX_NOTE_CHARS;
use super::visibility::{Oracle, Seen};
use crate::config::LogLevel;
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::handlers::paging::parse_limit;
use crate::server::handlers::support::read_folder_id;
use crate::server::json::{Member, Shape, parse_and_check};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::ids::{Uid, is_valid_id};
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_api::{NewSilence, SilenceCreated, SilenceQuery, SilenceRow, SilenceScope};
use serde::Serialize;

/// The text of an unknown silence.
const NO_SILENCE: &str = "No such silence.";

static ID_TEXT: Shape = Shape::Str { min_chars: 1, max_chars: 40 };
static CREATE_MEMBERS: [Member; 6] = [
    Member { name: "uid", shape: ID_TEXT, required: false },
    Member { name: "folder", shape: ID_TEXT, required: false },
    Member { name: "series", shape: Shape::Str { min_chars: 0, max_chars: 16_384 }, required: false },
    Member { name: "start_ms", shape: Shape::Int { min: i64::MIN, max: i64::MAX }, required: true },
    Member { name: "end_ms", shape: Shape::Int { min: i64::MIN, max: i64::MAX }, required: true },
    Member { name: "note", shape: Shape::Str { min_chars: 1, max_chars: MAX_NOTE_CHARS }, required: true },
];
static CREATE_SHAPE: Shape = Shape::Object(&CREATE_MEMBERS);

/// One silence of an answer (30.16).
#[derive(Serialize)]
struct SilenceItem {
    id: String,
    uid: Option<String>,
    folder: Option<String>,
    series: Option<String>,
    start_ms: i64,
    end_ms: i64,
    note: String,
    state: &'static str,
    created_at: String,
    created_by: String,
    cancelled_at: Option<String>,
    cancelled_by: Option<String>,
}

/// The state of a silence at `now` (30.16): `pending`, `active` or `ended`.
fn state_of(s: &SilenceRow, now: UtcMillis) -> &'static str {
    if s.cancelled_at.is_some() || s.ends_at <= now {
        "ended"
    } else if s.starts_at > now {
        "pending"
    } else {
        "active"
    }
}

fn item(s: &SilenceRow, now: UtcMillis) -> SilenceItem {
    SilenceItem {
        id: s.id.clone(),
        uid: s.uid.clone(),
        folder: s.folder.clone(),
        series: s.series.clone(),
        start_ms: s.starts_at.as_millis(),
        end_ms: s.ends_at.as_millis(),
        note: s.note.clone(),
        state: state_of(s, now),
        created_at: rfc3339(s.created_at),
        created_by: s.created_by.clone(),
        cancelled_at: s.cancelled_at.map(rfc3339),
        cancelled_by: s.cancelled_by.clone(),
    }
}

/// `422 invalid_silence` with its reason (30.16, 30.19).
fn invalid(reason: &'static str, message: &str) -> ApiError {
    ApiError::new(Code::InvalidSilence, message).with("reason", reason)
}

/// The node of the scope of a silence row: A(u) in the folder of the alert now, or F(f).
enum Scope {
    Alert { folder: String, uid: String },
    Folder(String),
}

fn scope_of(services: &crate::server::state::Services, s: &SilenceRow) -> Option<Scope> {
    match (&s.uid, &s.folder) {
        (Some(uid), None) => {
            let entry = common::entry(services, &Uid::parse(uid).ok()?)?;
            Some(Scope::Alert { folder: entry.folder().as_str().to_owned(), uid: uid.clone() })
        }
        (None, Some(folder)) => Some(Scope::Folder(folder.clone())),
        _ => None,
    }
}

/// `POST /api/silences` (30.16).
pub async fn create(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let body = parse_and_check(&req.body, &CREATE_SHAPE, &[])?;
    let v = &body.value;
    let note = v["note"].as_str().ok_or_else(ApiError::internal)?.to_owned();
    if !hune_core::annotation::text_chars_ok(&note) {
        return Err(ApiError::bad_request_errors(
            "The body does not follow the schema.",
            &[ValidationError::new("/note", ErrorCode::BadFormat, "the note has a character that 7.37 rule 9 refuses")],
        ));
    }
    let uid = v.get("uid").and_then(serde_json::Value::as_str);
    let folder = v.get("folder").and_then(serde_json::Value::as_str);
    let series = v.get("series").and_then(serde_json::Value::as_str);
    if uid.is_some() == folder.is_some() {
        return Err(ApiError::bad_request("The body holds exactly one of uid and folder."));
    }
    let services = common::services(&ctx)?;
    // The lookup of 27.13, then the use `alert.control` on the node of the scope (27.10).
    let (scope, target_folder);
    match (uid, folder) {
        (Some(u), None) => {
            let entry = match Uid::parse(u).ok().and_then(|u| common::entry(services, &u)) {
                Some(e) => e,
                None => return Err(gate::unknown(&ctx, super::docs::NO_ALERT, Others::None).await),
            };
            target_folder = entry.folder().as_str().to_owned();
            gate::control(&ctx, Target::Alert { folder: &target_folder, uid: entry.uid().as_str() }).await?;
            scope = SilenceScope::Alert { uid: entry.uid().as_str().to_owned(), series: series.map(str::to_owned) };
        }
        (None, Some(f)) => {
            let folder = read_folder_id(f, "/folder")?;
            if !common::folder_exists(services, &folder) {
                return Err(gate::unknown(&ctx, super::docs::NO_FOLDER, Others::None).await);
            }
            gate::control(&ctx, Target::Folder(folder.as_str())).await?;
            scope = SilenceScope::Folder(folder.as_str().to_owned());
        }
        _ => return Err(ApiError::internal()),
    }
    // The checks of 30.16, after the decision.
    let (start, end) = (v["start_ms"].as_i64().unwrap_or(-1), v["end_ms"].as_i64().unwrap_or(-1));
    if !(0 <= start && start < end && end <= 4_294_967_295_999) {
        return Err(ApiError::new(
            Code::InvalidTimeRange,
            "The window must have 0 <= start_ms < end_ms <= 4294967295999.",
        ));
    }
    let now = common::now();
    if series.is_some() && folder.is_some() {
        return Err(invalid("series_with_folder", "A silence of a folder has no series."));
    }
    if end <= now.as_millis() {
        return Err(invalid("ended", "The end of the silence is not after now."));
    }
    let max_ms = i64::try_from(crate::alerting::millis(keys.max_silence)).unwrap_or(i64::MAX);
    if end - start > max_ms {
        return Err(invalid("too_long", "The silence is longer than alerting.max_silence."));
    }
    if let Some(key) = series
        && (key.len() > hune_core::alert::expr::threshold::MAX_SERIES_KEY_BYTES
            || hune_core::alert::expr::threshold::is_bad_key(key))
    {
        return Err(invalid("bad_series", "The series is not a series key of 24.6."));
    }
    let pool = common::state_pool(&ctx)?;
    let new = NewSilence {
        id: hune_store::postgres::alert_state::id_text(crate::alerting::new_row_id()),
        scope,
        starts_at: UtcMillis::from_millis(start),
        ends_at: UtcMillis::from_millis(end),
        note,
        created_by: ctx.subject.clone(),
        created_at: now,
    };
    let created =
        common::state_result(&ctx, pool.alert_silence_create(&new, MAX_ACTIVE_SILENCES, MAX_SILENCES_PER_HOUR).await)?;
    let row = match created {
        SilenceCreated::Written(row) => *row,
        SilenceCreated::TooMany => return Err(invalid("too_many", "The scope has too many silences.")),
    };
    ctx.state
        .logger
        .event(LogLevel::Info, "silence.created")
        .request_id(&ctx.request_id)
        .field("silence", row.id.as_str())
        .opt_str("uid", row.uid.as_deref())
        .opt_str("folder", row.folder.as_deref())
        .field("series", row.series.is_some())
        .field("ends_at", rfc3339(row.ends_at))
        .field("subject", ctx.subject.as_str())
        .emit();
    Ok(json_response(StatusCode::CREATED, &item(&row, now)))
}

#[derive(Serialize)]
struct Page {
    items: Vec<SilenceItem>,
    next: Option<String>,
}

/// `GET /api/silences` (30.16): the silences that the display filter of 27.14 keeps.
pub async fn list(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let limit = parse_limit(ctx.query.get("limit"), 100)? as usize;
    let cursor = ctx.query.get("after").map(RowCursor::parse).transpose()?.unwrap_or_default();
    let uid = ctx.query.get("uid");
    let folder = ctx.query.get("folder");
    if uid.is_some() && folder.is_some() {
        return Err(ApiError::bad_request("The query parameters uid and folder do not come together."));
    }
    if uid.is_some_and(|u| !is_valid_id(u)) || folder.is_some_and(|f| !is_valid_id(f)) {
        return Err(ApiError::bad_request("The query parameters uid and folder are ids."));
    }
    let state = match ctx.query.get("state") {
        None => None,
        Some(s @ ("pending" | "active" | "ended")) => Some(s.to_owned()),
        Some(_) => return Err(ApiError::bad_request("The query parameter state is pending, active or ended.")),
    };
    let services = common::services(&ctx)?;
    let pool = common::state_pool(&ctx)?;
    // `uid` selects the silences of the folder of the alert only when the alert shows (27.14). For an alert that the
    // subject cannot see, they would tell that the alert exists and its folder (27.13): the uid then selects its own
    // silences only, which the filter hides.
    let uid_folder = match uid.and_then(|u| Uid::parse(u).ok()).and_then(|u| common::entry(services, &u)) {
        Some(entry) => {
            let id = entry.uid().as_str();
            let mut oracle = Oracle::new(&ctx, services, &[id]).await?;
            (oracle.seen(id, &[]).await? == Seen::Yes).then(|| entry.folder().as_str().to_owned())
        }
        None => None,
    };
    let now = common::now();
    let query = SilenceQuery {
        uid: uid.map(str::to_owned),
        uid_folder,
        folder: folder.map(str::to_owned),
        state,
        now,
        after: cursor.after.clone(),
        skip: i64::try_from(cursor.skip).unwrap_or(i64::MAX),
        limit: i64::try_from(MAX_ROWS_EXAMINED).unwrap_or(5_000),
    };
    let rows = common::state_result(&ctx, pool.alert_silence_rows(&query).await)?;
    // A silence of an alert shows when the alert shows; a silence of a folder shows when the display answer for
    // `alert.read` on F(F) is `true` (27.14 table).
    let folder_ids: Vec<String> = {
        let mut f: Vec<String> = rows.iter().filter_map(|r| r.folder.clone()).collect();
        f.sort();
        f.dedup();
        f
    };
    let folder_inputs: Vec<gate::FolderInput> =
        folder_ids.iter().map(|id| gate::FolderInput { id: id.clone(), read_only: false }).collect();
    let folder_seen = folder_display(&ctx, &folder_inputs).await?;
    let alert_rows: Vec<(usize, &SilenceRow)> = rows.iter().enumerate().filter(|(_, r)| r.uid.is_some()).collect();
    let (alert_picked, alert_examined, stopped) =
        pick_rows(&ctx, services, &alert_rows, usize::MAX, |(_, r)| r.uid.as_deref().unwrap_or("")).await?;
    let alert_visible: Vec<usize> = alert_picked.iter().map(|&k| alert_rows[k].0).collect();
    // At the bound of 200 questions, the page ends before the first row whose alert has no answer, with a `next`
    // value (27.14, 30.13).
    let stop_at = if stopped { alert_rows.get(alert_examined).map(|&(i, _)| i) } else { None };
    let mut picked = Vec::new();
    let mut examined = 0usize;
    for (i, r) in rows.iter().enumerate() {
        if picked.len() >= limit || stop_at == Some(i) {
            break;
        }
        let seen = match &r.folder {
            Some(f) => folder_ids.iter().position(|x| x == f).is_some_and(|p| folder_seen[p]),
            None => alert_visible.contains(&i),
        };
        if seen {
            picked.push(i);
        }
        examined = i + 1;
    }
    let ended = examined >= rows.len() && rows.len() < MAX_ROWS_EXAMINED;
    let next = if ended {
        None
    } else {
        Some(next_cursor(&cursor, picked.last().map(|&i| (&rows[i], i)), examined, |r: &SilenceRow| {
            (r.ends_at, r.id.clone())
        }))
    };
    let items = picked.iter().map(|&i| item(&rows[i], now)).collect();
    Ok(json_response(StatusCode::OK, &Page { items, next }))
}

/// The display answer of `alert.read` on F(F) for each folder (27.14 table: the silences of a folder).
async fn folder_display(ctx: &Ctx, folders: &[gate::FolderInput]) -> Result<Vec<bool>, ApiError> {
    if gate::open_mode(ctx) {
        return Ok(vec![true; folders.len()]);
    }
    let access = gate::folders(ctx, folders, gate::Step3::ReadOnly).await?;
    Ok(access.iter().map(Option::is_some).collect())
}

#[derive(Serialize)]
struct CancelAnswer {
    id: String,
    state: &'static str,
    cancelled_at: Option<String>,
    cancelled_by: Option<String>,
}

/// `DELETE /api/silences/{id}` (30.16): the row by key before the decision (27.13), then `alert.control` on the node
/// of its scope. A silence that ended already gives `200` with its state and changes nothing.
pub async fn cancel(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let id = ctx.params.get("id").unwrap_or("").to_owned();
    if !is_uuid_text(&id) {
        return Err(gate::unknown(&ctx, NO_SILENCE, Others::None).await);
    }
    let pool = common::state_pool(&ctx)?;
    let Some(row) = common::state_result(&ctx, pool.alert_silence(&id).await)? else {
        return Err(gate::unknown(&ctx, NO_SILENCE, Others::None).await);
    };
    let services = common::services(&ctx)?;
    match scope_of(services, &row) {
        Some(Scope::Alert { folder, uid }) => gate::control(&ctx, Target::Alert { folder: &folder, uid: &uid }).await?,
        Some(Scope::Folder(folder)) => gate::control(&ctx, Target::Folder(&folder)).await?,
        // The alert of the silence is not in the catalog: the node of the scope does not exist (27.13).
        None => return Err(gate::unknown(&ctx, NO_SILENCE, Others::None).await),
    }
    let now = common::now();
    let done = if state_of(&row, now) == "ended" {
        row
    } else {
        match common::state_result(&ctx, pool.alert_silence_cancel(&id, &ctx.subject, now).await)? {
            Some(cancelled) => {
                ctx.state
                    .logger
                    .event(LogLevel::Info, "silence.cancelled")
                    .request_id(&ctx.request_id)
                    .field("silence", cancelled.id.as_str())
                    .opt_str("uid", cancelled.uid.as_deref())
                    .opt_str("folder", cancelled.folder.as_deref())
                    .field("subject", ctx.subject.as_str())
                    .emit();
                cancelled
            }
            // It ended between the read and the cancel: read it again.
            None => common::state_result(&ctx, pool.alert_silence(&id).await)?.ok_or_else(ApiError::internal)?,
        }
    };
    let answer = CancelAnswer {
        id: done.id.clone(),
        state: "ended",
        cancelled_at: done.cancelled_at.map(rfc3339),
        cancelled_by: done.cancelled_by.clone(),
    };
    Ok(json_response(StatusCode::OK, &answer))
}

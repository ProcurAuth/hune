// SPDX-License-Identifier: MIT OR Apache-2.0
//! The incident routes (30.15): the list of the incidents with the display filter of 27.14 and the read of one
//! incident with the results of its sends for the readers of `channel.notify` (27.11).

use super::channels::channel_type;
use super::common::{self, rfc3339};
use super::gate::{self, Others};
use super::limits::{
    MAX_INCIDENT_MEMBERS, MAX_INCIDENT_MESSAGES, MAX_INCIDENT_TRANSITIONS, MAX_LISTED_MEMBERS, MAX_ROWS_EXAMINED,
};
use super::visibility::{Oracle, Seen};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::handlers::paging::{b64url_decode, b64url_encode, parse_limit};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::alert::message::{ChannelType, delivery_text};
use hune_core::alert::state::RowStatus;
use hune_core::document::TextEnum;
use hune_core::ids::{Uid, is_valid_id};
use hune_core::time::UtcMillis;
use hune_store::state::{IncidentOrder, IncidentQuery, IncidentRow};
use serde::Serialize;

/// The text of an unknown incident.
const NO_INCIDENT: &str = "No such incident.";

/// The cursor of a page of incidents or of silences (30.13): the sort time and the id of the last visible item, and
/// the count of the rows that the page examined and hid after it. A page with no visible item gives the time and the
/// id of its last examined row and the count 0, so the count stays below `MAX_ROWS_EXAMINED` (30.21). It never holds
/// a uid, a key or a note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RowCursor {
    pub after: Option<(UtcMillis, String)>,
    pub skip: usize,
}

impl RowCursor {
    /// The text form: base64url of `<ms>\n<id>\n<skip>`.
    pub fn encode(&self) -> String {
        let (t, id) = match &self.after {
            Some((t, id)) => (t.as_millis().to_string(), id.clone()),
            None => (String::new(), String::new()),
        };
        b64url_encode(format!("{t}\n{id}\n{}", self.skip).as_bytes())
    }

    /// Reads a cursor. A text that Hune did not make gives `400 bad_request`: also a count of `MAX_ROWS_EXAMINED` or
    /// more, which no page gives, so no page skips more rows than one page examines (30.21).
    pub fn parse(text: &str) -> Result<RowCursor, ApiError> {
        let bad = || ApiError::bad_request("The query parameter after is not a cursor of this server.");
        if text.is_empty() || text.len() > 256 {
            return Err(bad());
        }
        let bytes = b64url_decode(text).ok_or_else(bad)?;
        let s = String::from_utf8(bytes).map_err(|_| bad())?;
        let mut parts = s.split('\n');
        let (t, id, skip) =
            (parts.next().ok_or_else(bad)?, parts.next().ok_or_else(bad)?, parts.next().ok_or_else(bad)?);
        if parts.next().is_some() || skip.is_empty() || skip.len() > 9 || (skip.len() > 1 && skip.starts_with('0')) {
            return Err(bad());
        }
        let skip: usize = skip.parse().map_err(|_| bad())?;
        if skip >= MAX_ROWS_EXAMINED {
            return Err(bad());
        }
        let after = match (t, id) {
            ("", "") => None,
            (t, id) if is_uuid_text(id) => {
                let ms: i64 = t.parse().map_err(|_| bad())?;
                Some((UtcMillis::from_millis(ms), id.to_owned()))
            }
            _ => return Err(bad()),
        };
        Ok(RowCursor { after, skip })
    }
}

/// True for the text form of a UUID of 26.3 (`id::text`): 36 characters, lower-case hexadecimal and four dashes.
pub fn is_uuid_text(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// Reads the range of 7.3 of a route: both of `from_ms` and `to_ms`, or none. One alone gives `400`, and a range that
/// breaks 7.3 gives `422 invalid_time_range` (30.14, 30.15).
pub fn read_range(ctx: &Ctx, necessary: bool) -> Result<Option<(UtcMillis, UtcMillis)>, ApiError> {
    let (from, to) = (ctx.query.get("from_ms"), ctx.query.get("to_ms"));
    let (from, to) = match (from, to) {
        (None, None) if !necessary => return Ok(None),
        (Some(f), Some(t)) => (f, t),
        _ => return Err(ApiError::bad_request("The query parameters from_ms and to_ms come together.")),
    };
    let int = |s: &str| -> Result<i64, ApiError> {
        if s.is_empty() || s.len() > 16 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ApiError::new(Code::InvalidTimeRange, "The time range must be whole numbers of milliseconds."));
        }
        s.parse::<i64>().map_err(|_| ApiError::new(Code::InvalidTimeRange, "The time range is not valid."))
    };
    let (f, t) = (int(from)?, int(to)?);
    if !(0 <= f && f < t && t <= 4_294_967_295_999) {
        return Err(ApiError::new(
            Code::InvalidTimeRange,
            "The time range must have 0 <= from_ms < to_ms <= 4294967295999.",
        ));
    }
    Ok(Some((UtcMillis::from_millis(f), UtcMillis::from_millis(t))))
}

#[derive(Serialize)]
struct ListItem {
    id: String,
    uid: String,
    folder: Option<String>,
    kind: String,
    level: String,
    open: bool,
    opened_at: String,
    closed_at: Option<String>,
    reason: Option<String>,
    members_total: i64,
    members: Vec<String>,
}

#[derive(Serialize)]
struct ListPage {
    items: Vec<ListItem>,
    next: Option<String>,
}

/// The folder of an alert now, or `None` for an alert that the catalog does not hold.
fn folder_now(ctx: &Ctx, uid: &str) -> Option<String> {
    let services = common::services(ctx).ok()?;
    common::entry(services, &Uid::parse(uid).ok()?).map(|e| e.folder().as_str().to_owned())
}

/// `GET /api/incidents` (30.15).
pub async fn list(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let limit = parse_limit(ctx.query.get("limit"), 100)? as usize;
    let cursor = ctx.query.get("after").map(RowCursor::parse).transpose()?.unwrap_or_default();
    let id_param = |name: &str| -> Result<Option<String>, ApiError> {
        match ctx.query.get(name) {
            None => Ok(None),
            Some(v) if is_valid_id(v) => Ok(Some(v.to_owned())),
            Some(_) => Err(ApiError::bad_request(format!("The query parameter {name} must be an id."))),
        }
    };
    let uid = id_param("uid")?;
    let folder = id_param("folder")?;
    let kind = match ctx.query.get("kind") {
        None => None,
        Some(k @ ("firing" | "error")) => Some(k.to_owned()),
        Some(_) => return Err(ApiError::bad_request("The query parameter kind is firing or error.")),
    };
    let open = match ctx.query.get("open") {
        None => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => return Err(ApiError::bad_request("The query parameter open is true or false.")),
    };
    let order = match ctx.query.get("order") {
        None | Some("opened") => IncidentOrder::Opened,
        Some("closed") if open == Some(false) => IncidentOrder::Closed,
        Some("closed") => return Err(ApiError::bad_request("The order closed needs open=false.")),
        Some(_) => return Err(ApiError::bad_request("The query parameter order is opened or closed.")),
    };
    let range = read_range(&ctx, false)?;
    let services = common::services(&ctx)?;
    // `folder`: the incidents of the alerts that are in this folder now.
    let uids = folder.map(|f| {
        services
            .catalog
            .alerts()
            .iter()
            .filter(|e| e.folder().as_str() == f)
            .map(|e| e.uid().as_str().to_owned())
            .collect::<Vec<_>>()
    });
    let api = common::state_api(&ctx)?;
    let query = IncidentQuery {
        uid,
        uids,
        kind,
        open,
        order,
        range,
        after: cursor.after.clone(),
        skip: i64::try_from(cursor.skip).unwrap_or(i64::MAX),
        limit: i64::try_from(MAX_ROWS_EXAMINED).unwrap_or(5_000),
        now: common::now(),
    };
    let rows = common::state_result(&ctx, api.alert_incident_rows(&query).await)?;
    let (picked, examined, stopped) = pick_rows(&ctx, services, &rows, limit, |r| r.uid.as_str()).await?;
    let ended = !stopped && examined >= rows.len() && rows.len() < MAX_ROWS_EXAMINED;
    let next = if ended {
        None
    } else {
        Some(next_cursor(&cursor, &rows, picked.last().copied(), examined, |r: &IncidentRow| {
            (r.sort_time(order), r.id.clone())
        }))
    };
    let ids: Vec<String> = picked.iter().map(|&i| rows[i].id.clone()).collect();
    let max = i64::try_from(MAX_LISTED_MEMBERS).unwrap_or(5);
    let members = common::state_result(&ctx, api.alert_listed_members(&ids, max).await)?;
    let items = picked
        .iter()
        .map(|&i| {
            let r = &rows[i];
            let m = members.get(&r.id).cloned().unwrap_or_default();
            ListItem {
                id: r.id.clone(),
                uid: r.uid.clone(),
                folder: folder_now(&ctx, &r.uid),
                kind: r.kind.clone(),
                level: r.level.clone(),
                open: r.closed_at.is_none(),
                opened_at: rfc3339(r.opened_at),
                closed_at: r.closed_at.map(rfc3339),
                reason: if r.kind == "error" { m.run_reason.clone() } else { None },
                members_total: m.total,
                members: m.keys,
            }
        })
        .collect();
    Ok(json_response(StatusCode::OK, &ListPage { items, next }))
}

/// The display filter of one page of rows (27.14): the indexes of the visible rows, the count of the rows that the
/// page examined, and `true` when the page stopped at its bound of questions.
pub async fn pick_rows<T>(
    ctx: &Ctx,
    services: &crate::server::state::Services,
    rows: &[T],
    limit: usize,
    uid_of: impl Fn(&T) -> &str,
) -> Result<(Vec<usize>, usize, bool), ApiError> {
    let uids: Vec<&str> = rows.iter().map(&uid_of).collect();
    let mut oracle = Oracle::new(ctx, services, &uids).await?;
    let mut picked = Vec::new();
    let mut examined = 0usize;
    for (i, uid) in uids.iter().enumerate() {
        if picked.len() >= limit {
            break;
        }
        match oracle.seen(uid, &uids[i + 1..]).await? {
            Seen::Yes => picked.push(i),
            Seen::No => {}
            Seen::Stop => return Ok((picked, examined, true)),
        }
        examined = i + 1;
    }
    Ok((picked, examined, false))
}

/// The cursor of the next page (30.13): the key of the last visible row and the count of the hidden rows after it.
/// With no visible row on the page, the key of the last examined row and the count 0: a count that grows from page to
/// page would make the SQL skip more rows than one page examines (30.21).
pub fn next_cursor<T>(
    request: &RowCursor,
    rows: &[T],
    last: Option<usize>,
    examined: usize,
    key: impl Fn(&T) -> (UtcMillis, String),
) -> String {
    match (last, examined.checked_sub(1).and_then(|end| rows.get(end))) {
        (Some(i), _) => RowCursor { after: Some(key(&rows[i])), skip: examined - (i + 1) }.encode(),
        (None, Some(end)) => RowCursor { after: Some(key(end)), skip: 0 }.encode(),
        (None, None) => request.encode(),
    }
}

// ------------------------------------------------------------------ one incident

#[derive(Serialize)]
struct Member {
    key: String,
    level: String,
    value: Option<f64>,
    joined_at: String,
    left_at: Option<String>,
    leave_reason: Option<String>,
}

#[derive(Serialize)]
struct Transition {
    at: String,
    kind: String,
    key: Option<String>,
    level: Option<String>,
    detail: Option<String>,
}

#[derive(Serialize)]
struct Delivery {
    result: Option<&'static str>,
    attempts: u8,
    first_attempt_at: Option<String>,
    last_attempt_at: Option<String>,
    due_at: Option<String>,
    class: Option<String>,
    status: Option<u16>,
    remote_code: Option<String>,
    targets: Option<i64>,
    detail: Option<String>,
}

/// The destination that the pair of a message froze (30.15): `null` for a fixed channel.
#[derive(Serialize)]
struct MessageDestination {
    to: String,
    label: Option<String>,
}

#[derive(Serialize)]
struct Message {
    kind: String,
    seq: i64,
    step: i64,
    channel: String,
    destination: Option<MessageDestination>,
    level: String,
    state: &'static str,
    reason: Option<String>,
    created_at: String,
    text: Option<String>,
    delivery: Option<Delivery>,
}

#[derive(Serialize)]
struct NextStep {
    step: usize,
    due_at: String,
    channels: Vec<String>,
    stopped_by_silence: bool,
}

#[derive(Serialize)]
struct Detail {
    id: String,
    uid: String,
    folder: Option<String>,
    kind: String,
    level: String,
    open: bool,
    opened_at: String,
    closed_at: Option<String>,
    reason: Option<String>,
    members_total: i64,
    transitions_total: i64,
    messages_total: i64,
    members: Vec<Member>,
    transitions: Vec<Transition>,
    messages: Vec<Message>,
    next_step: Option<NextStep>,
}

/// `GET /api/incidents/{id}` (30.15, 27.11): the row by key before the decision, `alert.read` on the alert of the
/// incident, then `channel.notify` on each channel of its messages as display questions.
pub async fn get(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let id = ctx.params.get("id").unwrap_or("").to_owned();
    if !is_uuid_text(&id) {
        return Err(gate::unknown(&ctx, NO_INCIDENT, Others::None).await);
    }
    let api = common::state_api(&ctx)?;
    // 27.13: the one read by primary key before the decision.
    let Some(row) = common::state_result(&ctx, api.alert_incident(&id).await)? else {
        return Err(gate::unknown(&ctx, NO_INCIDENT, Others::None).await);
    };
    let services = common::services(&ctx)?;
    let entry = Uid::parse(&row.uid).ok().and_then(|u| common::entry(services, &u));
    match &entry {
        Some(e) => gate::read(&ctx, e.folder().as_str(), e.uid().as_str()).await?,
        None => gate::read_service(&ctx).await?,
    }
    let detail = common::state_result(
        &ctx,
        api.alert_incident_detail(
            &id,
            i64::try_from(MAX_INCIDENT_MEMBERS).unwrap_or(100),
            i64::try_from(MAX_INCIDENT_TRANSITIONS).unwrap_or(200),
            i64::try_from(MAX_INCIDENT_MESSAGES).unwrap_or(200),
        )
        .await,
    )?;
    let keys = common::keys(&ctx)?;
    // 27.11 step 3: `channel.notify` on each distinct channel of the messages. A channel that the configuration does
    // not hold counts as `false`, with no question.
    let mut names: Vec<String> = detail.messages.iter().map(|m| m.channel.clone()).collect();
    names.sort();
    names.dedup();
    let declared: Vec<String> = names.iter().filter(|n| channel_type(keys, n).is_some()).cloned().collect();
    let answers = gate::channels(&ctx, &declared).await?;
    let notify: Vec<&String> = declared.iter().zip(answers).filter(|(_, a)| *a).map(|(n, _)| n).collect();
    let messages = detail
        .messages
        .iter()
        .map(|m| {
            let state = match m.status {
                RowStatus::Pending => "pending",
                RowStatus::Sent | RowStatus::Failed => "done",
                RowStatus::Suppressed => "suppressed",
                RowStatus::Cancelled => "cancelled",
            };
            let delivery = notify.contains(&&m.channel).then(|| Delivery {
                result: matches!(m.status, RowStatus::Sent | RowStatus::Failed).then(|| m.status.as_str()),
                attempts: m.attempts,
                first_attempt_at: m.first_attempt_at.map(rfc3339),
                last_attempt_at: m.last_attempt_at.map(rfc3339),
                due_at: (m.status == RowStatus::Pending).then(|| rfc3339(m.due_at)),
                class: if m.status == RowStatus::Failed { m.detail.clone() } else { None },
                status: m.last_status,
                remote_code: m.remote_code.clone(),
                targets: m.targets,
                detail: delivery_text(&m.delivery(channel_type(keys, &m.channel) == Some(ChannelType::Email))),
            });
            Message {
                kind: m.kind.clone(),
                seq: m.seq,
                step: m.step,
                channel: m.channel.clone(),
                destination: (!m.dest.is_empty())
                    .then(|| MessageDestination { to: m.dest.clone(), label: m.dest_label.clone() }),
                level: m.level.clone(),
                state,
                reason: if matches!(state, "suppressed" | "cancelled") { m.detail.clone() } else { None },
                created_at: rfc3339(m.created_at),
                text: m.body.clone(),
                delivery,
            }
        })
        .collect();
    // 25.15: `level_rise` and `level_fall` hold the new level in their detail, and `leave` holds its reason.
    let transitions = detail
        .transitions
        .iter()
        .map(|t| {
            let level_kind = matches!(t.kind.as_str(), "level_rise" | "level_fall");
            Transition {
                at: rfc3339(t.at),
                kind: t.kind.clone(),
                key: t.key.clone(),
                level: if level_kind { t.detail.clone() } else { None },
                detail: if level_kind { None } else { t.detail.clone() },
            }
        })
        .collect();
    let members = detail
        .members
        .iter()
        .map(|m| Member {
            key: m.key.clone(),
            level: m.level.clone(),
            value: if m.key == "run" { None } else { m.value },
            joined_at: rfc3339(m.joined_at),
            left_at: m.left_at.map(rfc3339),
            leave_reason: m.leave_reason.clone(),
        })
        .collect();
    let next_step = if row.closed_at.is_none() { next_step(&ctx, services, &row).await } else { None };
    let answer = Detail {
        id: row.id.clone(),
        uid: row.uid.clone(),
        folder: entry.as_ref().map(|e| e.folder().as_str().to_owned()),
        kind: row.kind.clone(),
        level: row.level.clone(),
        open: row.closed_at.is_none(),
        opened_at: rfc3339(row.opened_at),
        closed_at: row.closed_at.map(rfc3339),
        reason: if row.kind == "error" { detail.run_reason.clone() } else { None },
        members_total: detail.members_total,
        transitions_total: detail.transitions_total,
        messages_total: detail.messages_total,
        members,
        transitions,
        messages,
        next_step,
    };
    Ok(json_response(StatusCode::OK, &answer))
}

/// The first step in the state `later` of an open incident (30.15, 30.4), from the escalation of the status.
async fn next_step(ctx: &Ctx, services: &crate::server::state::Services, row: &IncidentRow) -> Option<NextStep> {
    let uid = Uid::parse(&row.uid).ok()?;
    let entry = common::entry(services, &uid);
    let input = super::status::StatusInput {
        uid: row.uid.as_str(),
        folder: entry.as_ref().map_or("", |e| e.folder().as_str()),
        alert: entry.as_deref().and_then(common::valid_alert),
        read_only: common::alert_is_read_only(services, &uid),
    };
    let statuses = super::status::statuses(ctx, std::slice::from_ref(&input)).await?;
    let value = serde_json::to_value(statuses.get(row.uid.as_str())?).ok()?;
    let inc = value["incidents"].as_array()?.iter().find(|i| i["id"] == row.id.as_str())?;
    let esc = &inc["escalation"];
    let step = usize::try_from(esc["next_step"].as_u64()?).ok()?;
    // The channel names, each one time: a bot with two destinations is two items of the step (30.15).
    let mut channels: Vec<String> = Vec::new();
    for item in
        esc["steps"].as_array()?.iter().find(|s| s["step"].as_u64() == Some(step as u64))?["channels"].as_array()?
    {
        if let Some(name) = item["name"].as_str()
            && !channels.iter().any(|c| c == name)
        {
            channels.push(name.to_owned());
        }
    }
    Some(NextStep {
        step,
        due_at: esc["next_due_at"].as_str()?.to_owned(),
        channels,
        stopped_by_silence: esc["stopped_by_silence"].as_bool().unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_holds_a_time_an_id_and_a_count() {
        let c = RowCursor {
            after: Some((UtcMillis::from_millis(42), "01a23170-b640-7b0a-9a53-7d1a2f9a8e11".into())),
            skip: 3,
        };
        assert_eq!(RowCursor::parse(&c.encode()).unwrap(), c);
        let none = RowCursor { after: None, skip: 7 };
        assert_eq!(RowCursor::parse(&none.encode()).unwrap(), none);
        for bad in ["", "x", &b64url_encode(b"1\nnot-a-uuid\n0"), &b64url_encode(b"\n\n01")] {
            assert!(RowCursor::parse(bad).is_err(), "{bad}");
        }
        // SEC-A F8: no page gives a count of `MAX_ROWS_EXAMINED` or more (30.21).
        assert!(RowCursor::parse(&b64url_encode(b"\n\n4999")).is_ok());
        for bad in ["5000", "999999999"] {
            assert!(RowCursor::parse(&b64url_encode(format!("\n\n{bad}").as_bytes())).is_err(), "{bad}");
        }
    }

    /// SEC-A F8, 30.13: the next cursor names the last visible row and the hidden rows after it, or, on a page with no
    /// visible row, the last examined row with the count 0.
    #[test]
    fn the_next_cursor_keeps_its_count_below_the_bound() {
        let id = |n: u8| format!("01a23170-b640-7b0a-9a53-7d1a2f9a8e{n:02x}");
        let rows: Vec<(i64, String)> = (0..5).map(|n| (100 - i64::from(n), id(n))).collect();
        let key = |r: &(i64, String)| (UtcMillis::from_millis(r.0), r.1.clone());
        let request = RowCursor { after: Some((UtcMillis::from_millis(200), id(9))), skip: 4 };
        let parse = |text: String| RowCursor::parse(&text).unwrap();
        let visible = parse(next_cursor(&request, &rows, Some(1), 5, key));
        assert_eq!(visible, RowCursor { after: Some((UtcMillis::from_millis(99), id(1))), skip: 3 });
        let hidden = parse(next_cursor(&request, &rows, None, 5, key));
        assert_eq!(hidden, RowCursor { after: Some((UtcMillis::from_millis(96), id(4))), skip: 0 });
        assert_eq!(parse(next_cursor(&request, &rows, None, 0, key)), request);
    }

    #[test]
    fn the_text_form_of_an_id() {
        assert!(is_uuid_text("01a23170-b640-7b0a-9a53-7d1a2f9a8e11"));
        assert!(!is_uuid_text("01A23170-b640-7b0a-9a53-7d1a2f9a8e11"));
        assert!(!is_uuid_text("01a23170b6407b0a9a537d1a2f9a8e11"));
        assert!(!is_uuid_text("x"));
    }
}

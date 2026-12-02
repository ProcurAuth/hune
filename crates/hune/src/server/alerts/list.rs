// SPDX-License-Identifier: MIT OR Apache-2.0
//! `GET /api/alerts` (30.4): the list of the alerts with their state, the visible folders and the member `alerting`,
//! with the display filter of 27.14 and the pages of 30.13.

use super::common::{self, NotifyText, StepText};
use super::gate::{self, AlertFlags, FolderAccess, FolderFlags, FolderInput, Step3};
use super::limits::{MAX_Q_BYTES, MAX_ROWS_EXAMINED};
use super::status::{self, AlertingMember, Status, StatusInput};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::ApiError;
use crate::server::handlers::paging::{DashboardKey, PageCursor, parse_limit};
use crate::server::response::{Response, json_response};
use crate::server::state::Services;
use http::StatusCode;
use hune_core::ids::is_valid_id;
use hune_store::{AlertEntry, CatalogEntry, DocKey, Store};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

/// The most questions of step 5 of 27.14 on one page.
const PAGE_QUESTIONS: usize = 200;
/// The values of the filter `state` (30.4).
const STATES: [&str; 4] = ["ok", "firing", "error", "disabled"];

#[derive(Serialize)]
struct FolderItem {
    id: String,
    title: String,
    access: FolderFlags,
    read_only: bool,
    store: String,
}

#[derive(Serialize)]
struct Item {
    uid: String,
    folder: String,
    title: String,
    enabled: Option<bool>,
    unit: Option<String>,
    every: Option<String>,
    fire_after: Option<String>,
    keep_firing_for: Option<String>,
    if_no_data: Option<&'static str>,
    if_error: Option<&'static str>,
    unknown_channels: Vec<String>,
    version: u64,
    updated_at: Option<String>,
    steps: Option<Vec<StepText>>,
    notify: Option<Vec<NotifyText>>,
    etag: String,
    updated_by: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    errors: Option<Vec<hune_core::error::ValidationError>>,
    access: AlertFlags,
    read_only: bool,
    store: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    stale: Option<&'static str>,
    status: Option<Status>,
}

#[derive(Serialize)]
struct ListAnswer {
    alerting: AlertingMember,
    folders: Option<Vec<FolderItem>>,
    items: Vec<Item>,
    next: Option<String>,
}

/// The filters of 30.4.
struct Filters {
    folder: Option<String>,
    states: Option<Vec<&'static str>>,
    channel: Option<String>,
    q: Option<String>,
}

fn read_filters(ctx: &Ctx) -> Result<Filters, ApiError> {
    let folder = match ctx.query.get("folder") {
        None => None,
        Some(f) if is_valid_id(f) => Some(f.to_owned()),
        Some(_) => return Err(ApiError::bad_request("The query parameter folder must be a folder id.")),
    };
    let states = match ctx.query.get("state") {
        None => None,
        Some(text) => {
            let mut out: Vec<&'static str> = Vec::new();
            for part in text.split(',') {
                let Some(s) = STATES.iter().find(|s| **s == part) else {
                    return Err(ApiError::bad_request(
                        "The query parameter state names ok, firing, error or disabled.",
                    ));
                };
                if out.contains(s) {
                    return Err(ApiError::bad_request("The query parameter state names a value two times."));
                }
                out.push(s);
            }
            Some(out)
        }
    };
    let channel = match ctx.query.get("channel") {
        None => None,
        Some(c) if is_valid_id(c) => Some(c.to_owned()),
        Some(_) => return Err(ApiError::bad_request("The query parameter channel must be a channel name.")),
    };
    let q = match ctx.query.get("q") {
        None => None,
        Some(q) if (1..=MAX_Q_BYTES).contains(&q.len()) => Some(q.to_ascii_lowercase()),
        Some(_) => return Err(ApiError::bad_request("The query parameter q must have 1 to 100 bytes.")),
    };
    Ok(Filters { folder, states, channel, q })
}

fn title_of(entry: &AlertEntry) -> String {
    match entry {
        CatalogEntry::Valid { doc, .. } => doc.title().to_owned(),
        CatalogEntry::Invalid { uid, .. } => uid.as_str().to_owned(),
    }
}

struct Row {
    key: DashboardKey,
    entry: Arc<AlertEntry>,
}

/// The rows of the catalog that pass the filters `folder`, `channel` and `q`, in the order of 6.24.
fn rows(services: &Services, f: &Filters) -> Vec<Row> {
    let mut rows: Vec<Row> = services
        .catalog
        .alerts()
        .into_iter()
        .filter(|e| f.folder.as_deref().is_none_or(|x| e.folder().as_str() == x))
        .filter(|e| match (&f.channel, common::valid_alert(e)) {
            (None, _) => true,
            (Some(c), Some(a)) => a.channels().any(|n| n == c),
            (Some(_), None) => false,
        })
        .filter(|e| match &f.q {
            None => true,
            Some(q) => title_of(e).to_ascii_lowercase().contains(q) || e.uid().as_str().contains(q.as_str()),
        })
        .map(|entry| Row {
            key: DashboardKey::new(entry.folder().as_str(), &title_of(&entry), entry.uid().as_str()),
            entry,
        })
        .collect();
    rows.sort_by(|a, b| a.key.cmp(&b.key));
    rows
}

fn status_input<'a>(services: &Services, entry: &'a AlertEntry) -> StatusInput<'a> {
    StatusInput {
        uid: entry.uid().as_str(),
        folder: entry.folder().as_str(),
        alert: common::valid_alert(entry),
        read_only: common::alert_is_read_only(services, entry.uid()),
    }
}

/// The result of the display filter of one page (27.14).
struct Picked {
    /// The index of each visible row, with the flags of its folder.
    rows: Vec<(usize, FolderFlags)>,
    /// The rows that the filter examined, from the start of the rows.
    examined: usize,
}

/// Steps 4 and 5 of 27.14 on the rows of one page, with at most `PAGE_QUESTIONS` questions of step 5.
async fn pick(
    ctx: &Ctx,
    rows: &[Row],
    folder_access: &HashMap<String, Option<FolderAccess>>,
    limit: usize,
) -> Result<Picked, ApiError> {
    let mut picked: Vec<(usize, FolderFlags)> = Vec::new();
    let mut examined = 0usize;
    let mut used = 0usize;
    let mut i = 0usize;
    while i < rows.len() && picked.len() < limit {
        let folder = rows[i].entry.folder().as_str();
        match folder_access.get(folder).copied().flatten() {
            None => {
                examined = i + 1;
                i += 1;
            }
            Some(access) if access.covers => {
                picked.push((i, access.flags));
                examined = i + 1;
                i += 1;
            }
            Some(access) => {
                // A window of the rows of this folder that need their own question.
                let end =
                    rows[i..].iter().position(|r| r.entry.folder().as_str() != folder).map_or(rows.len(), |p| i + p);
                let take = (end - i).min(limit - picked.len()).min(PAGE_QUESTIONS.saturating_sub(used));
                if take == 0 {
                    break;
                }
                let list: Vec<(String, String)> =
                    rows[i..i + take].iter().map(|r| (folder.to_owned(), r.entry.uid().as_str().to_owned())).collect();
                let seen = gate::alerts(ctx, &list).await?;
                used += take;
                for (k, visible) in (i..i + take).zip(seen) {
                    if visible {
                        picked.push((k, access.flags));
                    }
                    examined = k + 1;
                }
                i += take;
            }
        }
    }
    Ok(Picked { rows: picked, examined })
}

/// `GET /api/alerts` (30.4).
pub async fn list(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let limit = parse_limit(ctx.query.get("limit"), 500)? as usize;
    let after = ctx.query.get("after").map(PageCursor::parse).transpose()?;
    let filters = read_filters(&ctx)?;
    let services = common::services(&ctx)?;
    let keys = common::keys(&ctx)?;
    // An unknown folder gives an empty list and no question (30.4, 11.21).
    if let Some(f) = &filters.folder
        && !hune_store::FolderId::parse(f).is_ok_and(|f| common::folder_exists(services, &f))
    {
        let alerting = status::alerting_member(&ctx).await;
        let folders = after.is_none().then(Vec::new);
        return Ok(json_response(StatusCode::OK, &ListAnswer { alerting, folders, items: Vec::new(), next: None }));
    }
    let mut all = rows(services, &filters);
    // The filter `state` reads the state tables before the pages and before the display filter (30.4).
    let mut statuses: Option<HashMap<String, Status>> = None;
    if let Some(states) = &filters.states {
        all.truncate(MAX_ROWS_EXAMINED);
        let inputs: Vec<StatusInput<'_>> = all.iter().map(|r| status_input(services, &r.entry)).collect();
        let found = status::statuses(&ctx, &inputs).await.ok_or_else(common::unavailable)?;
        all.retain(|r| found.get(r.entry.uid().as_str()).is_some_and(|s| states.contains(&s.state)));
        statuses = Some(found);
    }
    let start_key = after.as_ref().and_then(|a| a.key.clone());
    let skip = after.as_ref().map_or(0, |a| a.skip);
    let mut page: Vec<Row> =
        all.into_iter().filter(|r| start_key.as_ref().is_none_or(|k| r.key > *k)).collect::<Vec<_>>();
    page.drain(..skip.min(page.len()));
    // Steps 1 to 3 of 27.14: the folders of the catalog on the first page (the member `folders`), else the folders of
    // the rows of this page. With the parameter `folder`, the member `folders` holds that folder only, so a hidden
    // folder and an unknown folder give the same answer (11.21, 27.13 rule 3).
    let first_page = after.is_none();
    let catalog_folders = services.catalog.folders();
    let mut folder_ids: Vec<String> = if first_page {
        catalog_folders
            .iter()
            .filter(|f| !f.id.is_root() && filters.folder.as_deref().is_none_or(|x| f.id.as_str() == x))
            .map(|f| f.id.as_str().to_owned())
            .collect()
    } else {
        page.iter().map(|r| r.entry.folder().as_str().to_owned()).collect()
    };
    folder_ids.sort();
    folder_ids.dedup();
    let inputs: Vec<FolderInput> = folder_ids
        .iter()
        .map(|id| FolderInput {
            id: id.clone(),
            read_only: hune_store::FolderId::parse(id).is_ok_and(|f| common::folder_is_read_only(services, &f)),
        })
        .collect();
    let access = gate::folders(&ctx, &inputs, Step3::Flags).await?;
    let folder_access: HashMap<String, Option<FolderAccess>> = folder_ids.iter().cloned().zip(access).collect();
    let picked = pick(&ctx, &page, &folder_access, limit).await?;
    let next = if picked.examined < page.len() && picked.examined > 0 {
        let cursor = match picked.rows.last() {
            Some(&(last, _)) => PageCursor { key: Some(page[last].key.clone()), skip: picked.examined - (last + 1) },
            None => PageCursor { key: start_key.clone(), skip: skip + picked.examined },
        };
        Some(cursor.encode())
    } else {
        None
    };
    // The status of each visible alert, or `null` when this instance cannot read the state (30.1 rule 6).
    let statuses = match statuses {
        Some(s) => Some(s),
        None => {
            let inputs: Vec<StatusInput<'_>> =
                picked.rows.iter().map(|&(i, _)| status_input(services, &page[i].entry)).collect();
            status::statuses(&ctx, &inputs).await
        }
    };
    let mut items = Vec::with_capacity(picked.rows.len());
    for &(i, folder_flags) in &picked.rows {
        let entry = &page[i].entry;
        let uid = entry.uid();
        let (store, read_only) = common::store_facts(services, uid);
        let access = if gate::open_mode(&ctx) {
            gate::open_alert_flags(&ctx, read_only)
        } else {
            gate::list_flags(&ctx, &folder_flags, read_only)
        };
        let status = statuses.as_ref().and_then(|m| m.get(uid.as_str()).cloned());
        let stale = services.store.is_stale(&DocKey::alert(uid.clone())).then_some("file_invalid");
        items.push(match &**entry {
            CatalogEntry::Valid { current, doc } => {
                let a = doc.alert();
                Item {
                    uid: uid.as_str().to_owned(),
                    folder: current.folder.as_str().to_owned(),
                    title: a.title.clone(),
                    enabled: Some(a.enabled),
                    unit: Some(a.unit.clone()),
                    every: Some(a.every.text().to_owned()),
                    fire_after: a.fire_after.as_ref().map(|d| d.text().to_owned()),
                    keep_firing_for: a.keep_firing_for.as_ref().map(|d| d.text().to_owned()),
                    if_no_data: Some(hune_core::document::TextEnum::as_str(a.if_no_data)),
                    if_error: Some(hune_core::document::TextEnum::as_str(a.if_error)),
                    unknown_channels: common::unknown_channels(a, keys),
                    version: current.version,
                    updated_at: Some(common::rfc3339(current.saved_at)),
                    steps: Some(common::steps_text(a)),
                    notify: Some(common::notify_text(a)),
                    etag: current.etag.to_hex(),
                    updated_by: current.saved_by.as_str().to_owned(),
                    state: "valid",
                    errors: None,
                    access,
                    read_only,
                    store,
                    stale,
                    status,
                }
            }
            CatalogEntry::Invalid { uid, folder, etag, errors } => {
                let head = services
                    .store
                    .history(&DocKey::alert(uid.clone()), None, 1)
                    .await
                    .ok()
                    .and_then(|v| v.into_iter().next());
                Item {
                    uid: uid.as_str().to_owned(),
                    folder: folder.as_str().to_owned(),
                    title: uid.as_str().to_owned(),
                    enabled: None,
                    unit: None,
                    every: None,
                    fire_after: None,
                    keep_firing_for: None,
                    if_no_data: None,
                    if_error: None,
                    unknown_channels: Vec::new(),
                    version: head.as_ref().map_or(0, |h| h.version),
                    updated_at: head.as_ref().map(|h| common::rfc3339(h.saved_at)),
                    steps: None,
                    notify: None,
                    etag: etag.to_hex(),
                    updated_by: head.as_ref().map_or_else(|| "external".to_owned(), |h| h.saved_by.as_str().to_owned()),
                    state: "invalid",
                    errors: Some(errors.iter().take(20).cloned().collect()),
                    access,
                    read_only,
                    store,
                    stale: None,
                    status,
                }
            }
        });
    }
    // The member `folders`: the visible folders of the catalog, also with no alert, in byte order (first page only).
    let folders = first_page.then(|| {
        catalog_folders
            .iter()
            .filter(|f| !f.id.is_root())
            .filter_map(|f| {
                let access = folder_access.get(f.id.as_str()).copied().flatten()?;
                let info = services.store.store_of_folder(&f.id);
                Some(FolderItem {
                    id: f.id.as_str().to_owned(),
                    title: f.title.as_str().to_owned(),
                    access: access.flags,
                    read_only: info.is_none_or(|s| !s.primary),
                    store: info.map(|s| s.id.clone()).unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>()
    });
    let folders = folders.map(|mut l| {
        l.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
        l
    });
    let alerting = status::alerting_member(&ctx).await;
    Ok(json_response(StatusCode::OK, &ListAnswer { alerting, folders, items, next }))
}

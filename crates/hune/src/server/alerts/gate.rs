// SPDX-License-Identifier: MIT OR Apache-2.0
//! The questions of the alert routes in the mode `authzen` (27.7 to 27.18).
//!
//! Each function asks the PDP through `crate::access::Access` and gives the grant or the error of 11.28. In the mode
//! `open`, each function answers at once and asks nothing (27.17). A handler calls these functions at step 8 of 6.28,
//! before the first write to the store or to the state, before the first byte to a source and before the checks of a
//! draft (30.20). The write routes and the question of 27.13 never use a kept answer (27.8, 11.27).
//!
//! The rules that a security review checks are each in one place:
//! - The member `action` of each `403 forbidden` is the use of the route (27.19): [`route_action`], [`same_refusal`].
//! - A ceiling of `source.query` at a create, a save or a restore refuses the write (27.7): [`refuse_source_ceilings`].
//! - An unknown uid, folder, incident or silence asks `alert.read` on the service (27.13): [`unknown`].
//! - A write into a read-only store asks `alert.read` only (27.18): [`read_only_refusal`].

use crate::access::{Access, Who};
use crate::config::LogLevel;
use crate::server::ctx::Ctx;
use crate::server::error::{ApiError, Code};
use crate::server::route::RouteId;
use procurauth_pep::Allowed;
use procurauth_pep::ceilings::Ceilings;
use procurauth_pep::operation::{NodePath, Operation, Permission};
use std::collections::HashMap;
use std::sync::Arc;

/// `alert.read` (27.5).
pub const READ: &str = "alert.read";
/// `alert.write` (27.5).
pub const WRITE: &str = "alert.write";
/// `alert.control` (27.5).
pub const CONTROL: &str = "alert.control";
/// `channel.notify` (27.5).
pub const NOTIFY: &str = "channel.notify";
/// `alert.channel.write` (27.5).
pub const CHANNEL_WRITE: &str = "alert.channel.write";
/// `source.query` (11.18).
pub const QUERY: &str = "source.query";
/// `dashboard.write` (11.18): the flag `access.rename` of a folder (27.15a).
const DASHBOARD_WRITE: &str = "dashboard.write";

/// The most questions of one display call (11.10).
const DISPLAY_CHUNK: usize = 200;

/// The access layer and the subject of the request, or `None` in the mode `open`.
fn parts(ctx: &Ctx) -> Result<Option<(Arc<Access>, Who)>, ApiError> {
    let Some(access) = ctx.state.access.clone() else { return Ok(None) };
    let identity = ctx.identity.clone().ok_or_else(ApiError::internal)?;
    Ok(Some((access, Who { identity, request_id: ctx.request_id.clone(), trace: ctx.trace.clone() })))
}

/// True in the mode `open`: each check of section 27 is off (27.17).
pub fn open_mode(ctx: &Ctx) -> bool {
    ctx.state.access.is_none()
}

/// The action of the use of a route (27.19): the member `action` of each `403 forbidden` of the route. The question
/// that the PDP refused does not change it, and the unknown-item rule gives the same value.
pub fn route_action(id: RouteId) -> &'static str {
    match id {
        RouteId::AlertGet
        | RouteId::AlertHistory
        | RouteId::AlertVersion
        | RouteId::AlertValues
        | RouteId::AlertRuns
        | RouteId::IncidentGet => READ,
        RouteId::AlertCreate
        | RouteId::AlertSave
        | RouteId::AlertDelete
        | RouteId::AlertRestore
        | RouteId::AlertMove
        | RouteId::AlertValidate
        | RouteId::AlertDryRun
        | RouteId::AlertRunQuery => WRITE,
        RouteId::AlertControl | RouteId::SilenceCreate | RouteId::SilenceCancel => CONTROL,
        RouteId::ChannelSends | RouteId::ChannelTest => NOTIFY,
        RouteId::ChannelTargets | RouteId::ChannelTargetsFind => CHANNEL_WRITE,
        // The lists ask display questions only: a display question hides an item and never refuses the route.
        _ => "unknown",
    }
}

/// True for a route whose questions never use a kept answer (27.8): create, save, delete, restore, move, control,
/// validate, dry run, run query, silence create, silence cancel and test, and the two routes of the targets, which
/// read a remote service.
pub fn fresh_route(id: RouteId) -> bool {
    matches!(
        id,
        RouteId::AlertCreate
            | RouteId::AlertSave
            | RouteId::AlertDelete
            | RouteId::AlertRestore
            | RouteId::AlertMove
            | RouteId::AlertControl
            | RouteId::AlertValidate
            | RouteId::AlertDryRun
            | RouteId::AlertRunQuery
            | RouteId::SilenceCreate
            | RouteId::SilenceCancel
            | RouteId::ChannelTest
            | RouteId::ChannelTargets
            | RouteId::ChannelTargetsFind
    )
}

/// Gives each `403 forbidden` of a route one body: the member `action` is the use of the route (27.19). The refusal of
/// 17.7a (`approval_cannot_wait`) keeps its own fixed body.
fn same_refusal(ctx: &Ctx, e: ApiError) -> ApiError {
    if e.plain.is_some() || e.code != Code::Forbidden {
        return e;
    }
    crate::access::forbidden(route_action(ctx.route.id))
}

/// Asks for one operation of a route. A write route, and each call with `fresh`, asks with no kept answer (27.8,
/// 27.13 rule 2).
async fn decide(ctx: &Ctx, access: &Arc<Access>, who: &Who, op: Operation, fresh: bool) -> Result<Allowed, ApiError> {
    let answer = if fresh || fresh_route(ctx.route.id) {
        access.decide_fresh(who, op).await
    } else {
        access.decide(who, op).await
    };
    answer.map_err(|e| same_refusal(ctx, e))
}

/// The node of a question: an alert A(uid), or a folder F(f) (27.3, 27.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    /// A(uid): the alert `uid` in its folder of the catalog (27.4).
    Alert { folder: &'a str, uid: &'a str },
    /// F(f).
    Folder(&'a str),
}

fn node(access: &Access, target: Target<'_>) -> NodePath {
    match target {
        Target::Alert { folder, uid } => access.tree().alert(folder, uid),
        Target::Folder(f) => access.tree().folder(f),
    }
}

/// The ids that the pre-pass of 27.9 named: the sources, then the channels.
#[derive(Debug, Clone, Copy, Default)]
pub struct Named<'a> {
    /// `source.query` on S(s) for each.
    pub sources: &'a [String],
    /// `channel.notify` on C(c) for each.
    pub channels: &'a [String],
    /// `alert.channel.write` on C(c) for each: the channels that have a destination that is new or changed (27.7
    /// rule 4).
    pub writes: &'a [String],
}

fn with_named(mut op: Operation, access: &Access, named: Named<'_>) -> Operation {
    for s in named.sources {
        op = op.also(QUERY, access.tree().source(s));
    }
    for c in named.channels {
        op = op.also(NOTIFY, access.tree().channel(c));
    }
    for c in named.writes {
        op = op.also(CHANNEL_WRITE, access.tree().channel(c));
    }
    op
}

/// 27.7: the answer for `source.query` MUST carry no ceiling at a create, a save and a restore. A run has no viewer,
/// so no ceiling of a person can bound it. A ceiling gives `403 forbidden` with the `action` of the route and the log
/// line `access.ceiling_unenforceable` with `action = "source.query"`.
fn refuse_source_ceilings(ctx: &Ctx, allowed: &Allowed) -> Result<(), ApiError> {
    for granted in allowed.others() {
        if granted.permission.action != QUERY {
            continue;
        }
        if let Some((ceiling, _)) = granted.ceilings.iter().next() {
            ctx.state
                .logger
                .event(LogLevel::Warn, "access.ceiling_unenforceable")
                .request_id(&ctx.request_id)
                .field("action", QUERY)
                .field("ceiling", ceiling)
                .emit();
            return Err(crate::access::forbidden(route_action(ctx.route.id)));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the uses of the routes (27.8)

/// A create, a save and a restore (27.7, 27.8): `alert.write` on the node as the use, with `source.query` on each
/// source, `channel.notify` on each channel and `alert.channel.write` on each channel with a new destination of the
/// pre-pass as the others. A restore also has `alert.read` on
/// A(uid) as another permission (`with_read`). A ceiling of `source.query` refuses the write.
pub async fn write_document(ctx: &Ctx, target: Target<'_>, named: Named<'_>, with_read: bool) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    let use_node = node(&access, target);
    let mut op = Operation::new(WRITE, use_node.clone());
    if with_read {
        op = op.also(READ, use_node);
    }
    let op = with_named(op, &access, named);
    let allowed = decide(ctx, &access, &who, op, true).await?;
    refuse_source_ceilings(ctx, &allowed)
}

/// The use alone: `alert.write` on the node. The first question of a restore (27.8), a delete and the validate route.
pub async fn write_use(ctx: &Ctx, target: Target<'_>) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    decide(ctx, &access, &who, Operation::new(WRITE, node(&access, target)), true).await.map(|_| ())
}

/// A move (27.8): `alert.write` on A(uid) as the other permission, then `alert.write` on F(target) as the use.
pub async fn move_alert(ctx: &Ctx, folder: &str, uid: &str, target: &str) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    let op = Operation::new(WRITE, access.tree().folder(target)).also(WRITE, access.tree().alert(folder, uid));
    decide(ctx, &access, &who, op, true).await.map(|_| ())
}

/// The control route and the silences (27.10): `alert.control` on A(uid) or on F(f), with no other permission.
pub async fn control(ctx: &Ctx, target: Target<'_>) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    decide(ctx, &access, &who, Operation::new(CONTROL, node(&access, target)), true).await.map(|_| ())
}

/// A read route (27.8): `alert.read` on A(uid).
pub async fn read(ctx: &Ctx, folder: &str, uid: &str) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    decide(ctx, &access, &who, Operation::new(READ, access.tree().alert(folder, uid)), false).await.map(|_| ())
}

/// The read of an incident of an alert that the catalog does not hold (27.11 step 2): `alert.read` on the service,
/// with the match `node`.
pub async fn read_service(ctx: &Ctx) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    decide(ctx, &access, &who, Operation::new(READ, access.tree().service()), false).await.map(|_| ())
}

/// The routes of one channel (27.12): `channel.notify` on C(name).
pub async fn channel(ctx: &Ctx, name: &str) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    decide(ctx, &access, &who, Operation::new(NOTIFY, access.tree().channel(name)), false).await.map(|_| ())
}

/// The two routes of the target of a channel (27.12): `alert.channel.write` on C(name), with no other permission.
pub async fn channel_write(ctx: &Ctx, name: &str) -> Result<(), ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(()) };
    decide(ctx, &access, &who, Operation::new(CHANNEL_WRITE, access.tree().channel(name)), false).await.map(|_| ())
}

/// The ceilings of the answer for `source.query` on each source of a dry run (27.12). Empty for a source with no
/// ceiling, and for each source in the mode `open`.
pub type DryRunCeilings = HashMap<String, Ceilings>;

/// The dry run (27.12): `alert.write` on the node as the use, with `source.query` on each source of the pre-pass as
/// the others. It asks no `channel.notify` and no `alert.read` (27.8). The ceilings of each answer for `source.query`
/// apply to the queries of the dry run on that source.
pub async fn dry_run(ctx: &Ctx, target: Target<'_>, sources: &[String]) -> Result<DryRunCeilings, ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(DryRunCeilings::new()) };
    let op = with_named(
        Operation::new(WRITE, node(&access, target)),
        &access,
        Named { sources, channels: &[], writes: &[] },
    );
    let allowed = decide(ctx, &access, &who, op, true).await?;
    let mut out = DryRunCeilings::new();
    for s in sources {
        // The answer of each other permission is in `allowed`: a source with no answer fails closed.
        let ceilings = allowed.ceilings_for(QUERY, &access.tree().source(s)).ok_or_else(ApiError::internal)?;
        out.insert(s.clone(), ceilings.clone());
    }
    Ok(out)
}

// ------------------------------------------------------------------ unknown items and read-only stores

/// The other permissions of the question of 27.13 rule 5: those of the route that name only items that exist.
#[derive(Debug, Clone, Copy)]
pub enum Others<'a> {
    /// No other permission.
    None,
    /// The sources and the channels of the pre-pass: a create, a save, a dry run.
    Named(Named<'a>),
    /// `alert.write` on A(uid): a move to a folder that does not exist.
    Alert { folder: &'a str, uid: &'a str },
}

/// The error for an alert uid, a folder id, an incident id or a silence id that does not exist (27.13). In the mode
/// `open`, it is `404 not_found` with no question. In the mode `authzen`, one operation decides, with no kept answer:
/// the others first, then `alert.read` on the service with the match `node` as the use. `false` gives the `403` of
/// each other refusal of the route, `true` gives `404 not_found`, and a failure gives `503 pdp_unavailable`.
///
/// Hune never asks an action that the action document does not publish (27.2). A read-only deployment publishes no
/// `alert.write` and no `source.query`, so Hune removes these others there. A known item of such a deployment also
/// asks `alert.read` alone (27.18).
pub async fn unknown(ctx: &Ctx, message: &str, others: Others<'_>) -> ApiError {
    let found = ApiError::not_found(message.to_owned());
    let (access, who) = match parts(ctx) {
        Err(e) => return e,
        Ok(None) => return found,
        Ok(Some(p)) => p,
    };
    let mut op = Operation::new(READ, access.tree().service());
    match others {
        Others::None => {}
        Others::Named(named) => {
            let sources = if published(&access, QUERY) { named.sources } else { &[] };
            let channels = if published(&access, NOTIFY) { named.channels } else { &[] };
            let writes = if published(&access, CHANNEL_WRITE) { named.writes } else { &[] };
            op = with_named(op, &access, Named { sources, channels, writes });
        }
        Others::Alert { folder, uid } if published(&access, WRITE) => {
            op = op.also(WRITE, access.tree().alert(folder, uid));
        }
        Others::Alert { .. } => {}
    }
    match decide(ctx, &access, &who, op, true).await {
        Ok(_) => found,
        Err(e) => e,
    }
}

/// The refusal of a write or of a draft whose target is in a read-only store (27.18). Hune never asks `alert.write`
/// or `alert.control` for such a target. In the mode `authzen`, it asks `alert.read` on the target first, with no
/// kept answer: `false` gives the `403 forbidden` of each other refusal of the route, `true` gives
/// `403 read_only_store`. The mode `open` answers `403 read_only_store` at once.
pub async fn read_only_refusal(ctx: &Ctx, target: Target<'_>) -> ApiError {
    let refusal = ApiError::new(Code::ReadOnlyStore, "The store of this item is read-only.");
    let (access, who) = match parts(ctx) {
        Err(e) => return e,
        Ok(None) => return refusal,
        Ok(Some(p)) => p,
    };
    match decide(ctx, &access, &who, Operation::new(READ, node(&access, target)), true).await {
        Ok(_) => refusal,
        Err(e) => e,
    }
}

/// A create of a uid that a store holds, also a deleted alert (27.13 rule 6): after the use, `alert.read` on A(uid)
/// with the folder of the last version decides between `403` and `409 already_exists`.
pub async fn already_exists(ctx: &Ctx, folder: &str, uid: &str) -> ApiError {
    let exists = ApiError::new(Code::AlreadyExists, "This id exists already.");
    let (access, who) = match parts(ctx) {
        Err(e) => return e,
        Ok(None) => return exists,
        Ok(Some(p)) => p,
    };
    match decide(ctx, &access, &who, Operation::new(READ, access.tree().alert(folder, uid)), true).await {
        Ok(_) => exists,
        Err(e) => e,
    }
}

/// The two history routes (30.8): `alert.read` on A(uid), then `404 history_unavailable` for an alert of a read-only
/// store. The key `server.history` is checked before, with no question.
pub async fn history(ctx: &Ctx, folder: &str, uid: &str, read_only: bool) -> Result<(), ApiError> {
    read(ctx, folder, uid).await?;
    if read_only {
        return Err(ApiError::new(Code::HistoryUnavailable, "This alert has no history."));
    }
    Ok(())
}

// ------------------------------------------------------------------ the flags (27.15a)

/// The four flags of an alert (27.15a).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct AlertFlags {
    /// `alert.write`.
    pub write: bool,
    /// `alert.control`.
    pub control: bool,
    /// `alert.control`, also for a read-only store: a silence is a state row (27.10).
    pub silence: bool,
    /// No question: `server.history` for an alert of a writable store.
    pub history: bool,
}

/// The three flags of a visible folder (27.15a).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct FolderFlags {
    /// `alert.write` on F(F).
    pub write: bool,
    /// `alert.control` on F(F).
    pub silence: bool,
    /// `dashboard.write` on F(F).
    pub rename: bool,
}

/// The flags of the mode `open` (27.15a): they follow the store.
pub fn open_alert_flags(ctx: &Ctx, read_only: bool) -> AlertFlags {
    AlertFlags {
        write: !read_only,
        control: !read_only,
        silence: true,
        history: ctx.state.config.server.history && !read_only,
    }
}

/// The flags of the read of one alert (27.14 table, 27.15a): `alert.write` and `alert.control` on A(uid), one call of
/// `Pep::check` each, after the `true` answer for the use. No `alert.write` and no `alert.control` question decides a
/// flag of a read-only store: `alert.control` is asked only for the flag `silence` there.
pub async fn alert_flags(ctx: &Ctx, folder: &str, uid: &str, read_only: bool) -> Result<AlertFlags, ApiError> {
    let history = ctx.state.config.server.history && !read_only;
    let Some((access, who)) = parts(ctx)? else { return Ok(open_alert_flags(ctx, read_only)) };
    let node = access.tree().alert(folder, uid);
    let mut ops = Vec::new();
    if !read_only {
        ops.push(Operation::new(WRITE, node.clone()));
    }
    ops.push(Operation::new(CONTROL, node));
    let answers = access.check_many(&who, ops).await?;
    let (write, control) = if read_only {
        (false, answers.first().copied().unwrap_or(false))
    } else {
        (answers.first().copied().unwrap_or(false), answers.get(1).copied().unwrap_or(false))
    };
    Ok(AlertFlags { write, control: control && !read_only, silence: control, history })
}

// ------------------------------------------------------------------ the display filter (27.14)

/// One folder of the display filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInput {
    /// The folder id.
    pub id: String,
    /// True for a folder of a read-only store (27.18).
    pub read_only: bool,
}

/// The access to one visible folder (27.14 step 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FolderAccess {
    /// `alert.read` on F(F) with `check`: the grant covers each alert of the folder (step 4).
    pub covers: bool,
    /// The flags of the folder (27.15a).
    pub flags: FolderFlags,
}

/// Which questions step 3 asks for a visible folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step3 {
    /// `alert.read`, `alert.write`, `alert.control` and `dashboard.write`: the list of alerts (27.14).
    Flags,
    /// `alert.read` only: the incidents and the silences (27.14 table).
    ReadOnly,
}

/// True when the action document publishes the action (27.2): Hune never asks an action that it does not publish.
fn published(access: &Access, action: &str) -> bool {
    access.pep().document().actions.iter().any(|a| a.name == action)
}

/// Asks display questions in calls of at most 200 questions (11.10). The answers keep the order of the questions.
async fn display(access: &Arc<Access>, who: &Who, perms: Vec<Permission>) -> Result<Vec<bool>, ApiError> {
    let mut out = Vec::with_capacity(perms.len());
    for chunk in perms.chunks(DISPLAY_CHUNK) {
        out.extend(access.display(who, chunk.to_vec()).await?);
    }
    Ok(out)
}

/// Steps 1 to 3 of 27.14 for the folders: `None` for a hidden folder, else its access. In the mode `open`, each
/// folder shows with the flags of 27.15a and covers its alerts.
pub async fn folders(ctx: &Ctx, list: &[FolderInput], step3: Step3) -> Result<Vec<Option<FolderAccess>>, ApiError> {
    let Some((access, who)) = parts(ctx)? else {
        return Ok(list
            .iter()
            .map(|f| {
                let write = !f.read_only;
                Some(FolderAccess { covers: true, flags: FolderFlags { write, silence: true, rename: write } })
            })
            .collect());
    };
    // Step 1: `alert.read` on F(F) for each folder, as display questions.
    let perms = list.iter().map(|f| Permission::new(READ, access.tree().folder(&f.id))).collect();
    let seen = display(&access, &who, perms).await?;
    // Step 3: the checks of each visible folder. `alert.write` and `dashboard.write` are not asked for a folder of a
    // read-only store, nor when the action document does not publish them.
    let asks_write = |f: &FolderInput| step3 == Step3::Flags && !f.read_only && published(&access, WRITE);
    let asks_rename = |f: &FolderInput| step3 == Step3::Flags && !f.read_only && published(&access, DASHBOARD_WRITE);
    let asks_control = step3 == Step3::Flags;
    let mut ops = Vec::new();
    for (f, _) in list.iter().zip(&seen).filter(|(_, s)| **s) {
        let folder = access.tree().folder(&f.id);
        ops.push(Operation::new(READ, folder.clone()));
        if asks_write(f) {
            ops.push(Operation::new(WRITE, folder.clone()));
        }
        if asks_control {
            ops.push(Operation::new(CONTROL, folder.clone()));
        }
        if asks_rename(f) {
            ops.push(Operation::new(DASHBOARD_WRITE, folder));
        }
    }
    let mut answers = access.check_many(&who, ops).await?.into_iter();
    let mut out = Vec::with_capacity(list.len());
    for (f, visible) in list.iter().zip(seen) {
        if !visible {
            out.push(None);
            continue;
        }
        let covers = answers.next().unwrap_or(false);
        let write = asks_write(f) && answers.next().unwrap_or(false);
        let silence = asks_control && answers.next().unwrap_or(false);
        let rename = asks_rename(f) && answers.next().unwrap_or(false);
        out.push(Some(FolderAccess { covers, flags: FolderFlags { write, silence, rename } }));
    }
    Ok(out)
}

/// Step 5 of 27.14: `alert.read` on A(u) for each alert, as display questions. In the mode `open`, each shows.
pub async fn alerts(ctx: &Ctx, list: &[(String, String)]) -> Result<Vec<bool>, ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(vec![true; list.len()]) };
    let perms = list.iter().map(|(folder, uid)| Permission::new(READ, access.tree().alert(folder, uid))).collect();
    display(&access, &who, perms).await
}

/// The display question of an item of an alert that the catalog does not hold (27.14 table, 27.12): `alert.read` on
/// the service with the match `node`, with `Pep::check`. In the mode `open`, `true`.
pub async fn service_read(ctx: &Ctx) -> Result<bool, ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(true) };
    access.check(&who, Operation::new(READ, access.tree().service())).await
}

/// `channel.notify` on C(c) for each channel, as display questions (27.11 step 3, 27.14). In the mode `open`, each is
/// `true`.
pub async fn channels(ctx: &Ctx, names: &[String]) -> Result<Vec<bool>, ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(vec![true; names.len()]) };
    let perms = names.iter().map(|c| Permission::new(NOTIFY, access.tree().channel(c))).collect();
    display(&access, &who, perms).await
}

/// `alert.channel.write` on C(c) for each channel, as display questions (30.17, 27.14). In the mode `open`, each is
/// `true`.
pub async fn channels_write(ctx: &Ctx, names: &[String]) -> Result<Vec<bool>, ApiError> {
    let Some((access, who)) = parts(ctx)? else { return Ok(vec![true; names.len()]) };
    let perms = names.iter().map(|c| Permission::new(CHANNEL_WRITE, access.tree().channel(c))).collect();
    display(&access, &who, perms).await
}

/// The flags of an alert in a list (27.15a): the flags of its folder. `control` is `false` for a read-only store,
/// and `silence` keeps the answer of `alert.control`.
pub fn list_flags(ctx: &Ctx, folder: &FolderFlags, read_only: bool) -> AlertFlags {
    AlertFlags {
        write: folder.write && !read_only,
        control: folder.silence && !read_only,
        silence: folder.silence,
        history: ctx.state.config.server.history && !read_only,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::route::ROUTES;

    /// 27.19: each route of 30.3 that asks a use has the action of the table, and each write route never uses a
    /// kept answer (27.8).
    #[test]
    fn the_action_of_each_route_is_the_table_of_27_19() {
        let expected = [
            ("GET /api/alerts/{uid}", READ),
            ("GET /api/alerts/{uid}/history", READ),
            ("GET /api/alerts/{uid}/history/{n}", READ),
            ("GET /api/alerts/{uid}/values", READ),
            ("GET /api/alerts/{uid}/runs", READ),
            ("GET /api/incidents/{id}", READ),
            ("POST /api/alerts", WRITE),
            ("PUT /api/alerts/{uid}", WRITE),
            ("DELETE /api/alerts/{uid}", WRITE),
            ("POST /api/alerts/{uid}/restore", WRITE),
            ("POST /api/alerts/{uid}/move", WRITE),
            ("POST /api/alerts/validate", WRITE),
            ("POST /api/alerts/dry-run", WRITE),
            ("POST /api/alerts/run-query", WRITE),
            ("POST /api/alerts/{uid}/control", CONTROL),
            ("POST /api/silences", CONTROL),
            ("DELETE /api/silences/{id}", CONTROL),
            ("GET /api/channels/{name}/sends", NOTIFY),
            ("POST /api/channels/{name}/test", NOTIFY),
            ("GET /api/channels/{name}/targets", CHANNEL_WRITE),
            ("GET /api/channels/{name}/targets/find", CHANNEL_WRITE),
        ];
        for (label, action) in expected {
            let spec = ROUTES.iter().find(|r| r.label == label).unwrap();
            assert_eq!(route_action(spec.id), action, "{label}");
        }
        // The two routes of the targets are `GET` routes that read a remote service: they use no kept answer (27.8).
        for spec in ROUTES.iter().filter(|r| r.id.is_alert()) {
            let targets = matches!(spec.id, RouteId::ChannelTargets | RouteId::ChannelTargetsFind);
            assert_eq!(fresh_route(spec.id), spec.write || targets, "{}", spec.label);
        }
    }

    /// AL-A22, 27.1 rule 5: each route of the router of the module has a row in the table of 30.3 and in the table of
    /// 27.8, and each row of the table of 30.3 is a route of the router.
    #[test]
    fn each_route_of_30_3_has_a_row_in_27_8() {
        let spec = include_str!("../../../../../docs/09-alerting.md");
        let section = |from: &str, to: &str| -> &str {
            let start = spec.find(from).unwrap();
            let end = start + spec[start..].find(to).unwrap();
            &spec[start..end]
        };
        let table_27_8 = section("### 27.8 The questions of each route", "### 27.9");
        let table_30_3 = section("### 30.3 The route table", "### 30.4");
        let alert_routes: Vec<&str> = ROUTES.iter().filter(|r| r.id.is_alert()).map(|r| r.label).collect();
        assert_eq!(alert_routes.len(), 26);
        for label in &alert_routes {
            let (method, path) = label.split_once(' ').unwrap();
            // A row names the route, with its parameters in some rows: `GET /api/alert-values?folder=<f>`.
            let row = ['`', '?'].iter().any(|end| table_27_8.contains(&format!("| `{label}{end}")));
            assert!(row, "27.8 has no row for {label}");
            assert!(table_30_3.contains(&format!("| `{method}` | `{path}` |")), "30.3 has no row for {label}");
            assert!(crate::access::rule_of(ROUTES.iter().find(|r| r.label == *label).unwrap().id).is_some());
        }
        let rows = table_30_3.lines().filter(|l| l.starts_with("| `")).count();
        assert_eq!(rows, alert_routes.len(), "each row of 30.3 is a route");
    }
}

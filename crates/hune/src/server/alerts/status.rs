// SPDX-License-Identifier: MIT OR Apache-2.0
//! The member `status` of an alert (30.4) and the member `alerting` of the list (30.4, 30.17).
//!
//! Each member of `status` reads one column of 26.3 or one rule of 24.10, as the table of 30.4 says. The status is
//! `null` when this instance cannot read the state tables: the list and the read of one alert never fail for this
//! reason (30.1 rule 6).

use super::common::{self, rfc3339};
use super::limits::MAX_STATUS_SERIES;
use crate::config::AlertingEnabled;
use crate::server::ctx::Ctx;
use crate::server::error::ApiError;
use hune_core::alert::Alert;
use hune_core::alert::state::reason::CLASS_S_REASON;
use hune_core::time::UtcMillis;
use hune_store::state::{KeyValue, OpenIncidentRows, SilenceRow, StatusRows};
use serde::Serialize;
use std::collections::HashMap;

/// What the status of one alert needs from the catalog.
pub struct StatusInput<'a> {
    pub uid: &'a str,
    /// The folder of the alert now.
    pub folder: &'a str,
    /// The valid document, or `None` for an entry that fails a class S check.
    pub alert: Option<&'a Alert>,
    /// True for an alert of a read-only store.
    pub read_only: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct SeriesItem {
    key: String,
    value: Option<f64>,
    level: Option<String>,
}

impl From<&KeyValue> for SeriesItem {
    fn from(kv: &KeyValue) -> Self {
        SeriesItem { key: kv.key.clone(), value: kv.value, level: Some(kv.level.clone()) }
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct LastRun {
    at: String,
    class: String,
    code: Option<String>,
    #[serde(rename = "ref")]
    fault_ref: Option<String>,
    duration_ms: i64,
    failing_since: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct StepChannel {
    name: String,
    to: Option<String>,
    label: Option<String>,
    notified: bool,
}

/// One item of an escalation step: the channel, and the destination of an object item (22.2). A text item has none.
type PlanItem = (String, Option<(String, Option<String>)>);

#[derive(Debug, Serialize, Clone)]
pub struct EscalationStep {
    step: usize,
    due_at: String,
    state: &'static str,
    channels: Vec<StepChannel>,
}

#[derive(Debug, Serialize, Clone)]
pub struct Escalation {
    steps: Vec<EscalationStep>,
    next_step: Option<usize>,
    next_due_at: Option<String>,
    stopped_by_silence: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct IncidentSummary {
    id: String,
    kind: String,
    level: String,
    opened_at: String,
    reason: Option<String>,
    members_open: i64,
    members: Vec<SeriesItem>,
    escalation: Escalation,
}

#[derive(Debug, Serialize, Clone)]
pub struct Silenced {
    id: String,
    folder: Option<String>,
    series: Option<String>,
    end_ms: i64,
}

/// The member `status` of 30.4.
#[derive(Debug, Serialize, Clone)]
pub struct Status {
    pub state: &'static str,
    level: Option<String>,
    since: Option<String>,
    reason: Option<String>,
    scheduled: bool,
    series_total: i64,
    series_in_breach: i64,
    worst: Option<SeriesItem>,
    series: Vec<SeriesItem>,
    fire_in_ms: Option<i64>,
    clear_in_ms: Option<i64>,
    next_run_at: Option<String>,
    last_run: Option<LastRun>,
    incidents: Vec<IncidentSummary>,
    silenced: Vec<Silenced>,
}

/// The time left until `at`, at least 0 (30.4).
fn left(at: i64, now: UtcMillis) -> i64 {
    at.saturating_sub(now.as_millis()).max(0)
}

/// A silence that has no cancel and is active at `t` (25.13 rule 1).
fn active_at(s: &SilenceRow, t: UtcMillis) -> bool {
    s.cancelled_at.is_none() && s.starts_at <= t && t < s.ends_at
}

/// The escalation of one open incident (30.4): one step for each step of `notify`, from the `opened` rows of the
/// incident. A step with no `opened` row has the due time of 25.10: `opened_at` plus `after` plus
/// `alerting.group_window`.
fn escalation(inc: &OpenIncidentRows, alert: Option<&Alert>, keys: &AlertingEnabled, now: UtcMillis) -> Escalation {
    let group_window = i64::try_from(crate::alerting::millis(keys.group_window)).unwrap_or(i64::MAX);
    // The steps of the document, or the steps of the rows when the stored document is not valid.
    let plan: Vec<(i64, Vec<PlanItem>, Option<i64>)> = match alert {
        Some(a) => a
            .notify
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let after = i64::try_from(s.after.ms()).unwrap_or(i64::MAX);
                (
                    i64::try_from(i + 1).unwrap_or(i64::MAX),
                    s.channels
                        .iter()
                        .map(|c| {
                            let to = c.to().map(|to| (to.to_owned(), c.label().map(str::to_owned)));
                            (c.channel().to_owned(), to)
                        })
                        .collect(),
                    Some(after),
                )
            })
            .collect(),
        None => {
            let mut steps: Vec<i64> = inc.opened.iter().map(|r| r.step).collect();
            steps.sort_unstable();
            steps.dedup();
            steps
                .into_iter()
                .map(|n| {
                    let channels = inc
                        .opened
                        .iter()
                        .filter(|r| r.step == n)
                        .map(|r| {
                            let to = (!r.dest.is_empty()).then(|| (r.dest.clone(), r.dest_label.clone()));
                            (r.channel.clone(), to)
                        })
                        .collect();
                    (n, channels, None)
                })
                .collect()
        }
    };
    let mut steps = Vec::with_capacity(plan.len());
    for (n, channels, after) in plan {
        let rows: Vec<_> = inc.opened.iter().filter(|r| r.step == n).collect();
        let due = rows.iter().map(|r| r.due_at.as_millis()).min().unwrap_or_else(|| {
            inc.opened_at.as_millis().saturating_add(after.unwrap_or(0)).saturating_add(group_window)
        });
        let state = if due > now.as_millis() {
            "later"
        } else if !rows.is_empty()
            && rows.iter().all(|r| r.status == "suppressed" && r.detail.as_deref() == Some("silenced"))
        {
            "skipped"
        } else {
            "sent"
        };
        let channels = channels
            .into_iter()
            .map(|(name, destination)| {
                // The pair of an item is its channel and its destination (25.9). A fixed channel has `dest` = "".
                let dest = destination.as_ref().map_or("", |d| d.0.as_str());
                let row = inc.opened.iter().find(|r| r.channel == name && r.dest == dest && r.step == n);
                let notified = state != "later" && row.is_some_and(|r| r.status != "suppressed");
                let (to, label) = match destination {
                    Some((to, label)) => (Some(to), label),
                    None => (None, None),
                };
                StepChannel { name, to, label, notified }
            })
            .collect();
        steps.push(EscalationStep {
            step: usize::try_from(n).unwrap_or(0),
            due_at: rfc3339(UtcMillis::from_millis(due)),
            state,
            channels,
        });
    }
    let next = steps.iter().find(|s| s.state == "later");
    let (next_step, next_due_at) = match next {
        Some(s) => (Some(s.step), Some(s.due_at.clone())),
        None => (None, None),
    };
    Escalation { steps, next_step, next_due_at, stopped_by_silence: false }
}

/// The silences that cover the alert now (25.13): its own silences and the silences of its folder now, in the order of
/// `end_ms`, then `id`.
fn silenced(rows: &StatusRows, uid: &str, folder: &str, now: UtcMillis) -> Vec<Silenced> {
    rows.silences
        .iter()
        .filter(|s| active_at(s, now))
        .filter(|s| s.uid.as_deref() == Some(uid) || s.folder.as_deref() == Some(folder))
        .map(|s| Silenced {
            id: s.id.clone(),
            folder: s.folder.clone(),
            series: s.series.clone(),
            end_ms: s.ends_at.as_millis(),
        })
        .collect()
}

/// Builds the status of one alert from the state rows (30.4).
pub fn build(rows: &StatusRows, input: &StatusInput<'_>, keys: &AlertingEnabled, now: UtcMillis) -> Status {
    let uid = input.uid;
    let run = rows.runs.get(uid);
    let open = rows.incidents.get(uid).map(Vec::as_slice).unwrap_or(&[]);
    let error = open.iter().find(|i| i.kind == "error");
    let firing = open.iter().find(|i| i.kind == "firing");
    let enabled = input.alert.map(|a| a.enabled);
    let class_s_fault = input.alert.is_none();
    // 25.16 rule 1: the priority `disabled`, `error`, `firing`, `ok`. A class S fault gives `error`.
    let (state, named) = if enabled == Some(false) {
        ("disabled", None)
    } else if let Some(e) = error {
        ("error", Some(e))
    } else if class_s_fault {
        ("error", None)
    } else if let Some(f) = firing {
        ("firing", Some(f))
    } else {
        ("ok", None)
    };
    let level = named.map(|i| i.level.clone());
    let since = match state {
        "firing" | "error" => named.map(|i| rfc3339(i.opened_at)),
        "disabled" if input.read_only => None,
        "disabled" => rows.toggles.get(uid).and_then(|(d, _)| *d).map(rfc3339),
        "ok" => {
            let closed = rows.last_closed.get(uid).copied();
            let enabled_at = rows.toggles.get(uid).and_then(|(_, e)| *e);
            closed.max(enabled_at).map(rfc3339)
        }
        _ => None,
    };
    let since = if class_s_fault && error.is_none() { None } else { since };
    let reason = match (state, error) {
        ("error", Some(e)) => e.run_reason.clone(),
        ("error", None) => Some(CLASS_S_REASON.to_owned()),
        _ => None,
    };
    let not_run = run.is_some_and(|r| r.class == "not_run");
    let scheduled = enabled == Some(true) && !not_run && !class_s_fault;
    let series_total = run.and_then(|r| r.items).unwrap_or(0);
    let series_in_breach = run.map_or(0, |r| r.in_breach.saturating_add(r.firing));
    let worst = run.and_then(|r| {
        Some(SeriesItem { key: r.worst_key.clone()?, value: r.worst_value, level: r.worst_level.clone() })
    });
    let series = rows.series.get(uid).map(|l| l.iter().take(MAX_STATUS_SERIES).map(SeriesItem::from).collect());
    let counts = rows.counts.get(uid).cloned().unwrap_or_default();
    let fire_after = input.alert.and_then(|a| a.fire_after.as_ref()).map(|d| d.ms());
    let fire_in_ms = match (counts.breach_since, fire_after) {
        (Some(since), Some(ms)) => Some(left(since.as_millis().saturating_add_unsigned(ms), now)),
        _ => None,
    };
    let keep = input.alert.and_then(|a| a.keep_firing_for.as_ref()).map(|d| d.ms());
    let clear_in_ms = match (firing, counts.clear_since, keep) {
        (Some(_), Some(since), Some(ms)) if counts.firing == 0 && counts.clearing > 0 => {
            Some(left(since.as_millis().saturating_add_unsigned(ms), now))
        }
        _ => None,
    };
    let next_run_at = if scheduled { run.map(|r| rfc3339(r.next_run_at)) } else { None };
    let last_run = run.map(|r| LastRun {
        at: rfc3339(r.last_run_at),
        class: r.class.clone(),
        code: r.code.clone(),
        fault_ref: r.fault_ref.clone(),
        duration_ms: r.duration_ms,
        failing_since: r.failing_since.map(rfc3339),
    });
    // The open incidents, `firing` first.
    let mut ordered: Vec<&OpenIncidentRows> = open.iter().collect();
    ordered.sort_by_key(|i| if i.kind == "firing" { 0 } else { 1 });
    let incidents = ordered
        .into_iter()
        .map(|i| IncidentSummary {
            id: i.id.clone(),
            kind: i.kind.clone(),
            level: i.level.clone(),
            opened_at: rfc3339(i.opened_at),
            reason: if i.kind == "error" { i.run_reason.clone() } else { None },
            members_open: i.members_open,
            members: i
                .members
                .iter()
                .take(MAX_STATUS_SERIES)
                .map(|m| SeriesItem {
                    key: m.key.clone(),
                    value: if m.key == "run" { None } else { m.value },
                    level: Some(m.level.clone()),
                })
                .collect(),
            escalation: escalation(i, input.alert, keys, now),
        })
        .collect();
    Status {
        state,
        level,
        since,
        reason,
        scheduled,
        series_total,
        series_in_breach,
        worst,
        series: series.unwrap_or_default(),
        fire_in_ms,
        clear_in_ms,
        next_run_at,
        last_run,
        incidents,
        silenced: silenced(rows, uid, input.folder, now),
    }
}

/// Sets `stopped_by_silence` of each open incident (30.4): `true` when the silences that exist now with no cancel will
/// cover the incident at `next_due_at`. A `uid` or a `folder` silence covers it; for a `firing` incident, `series`
/// silences that cover each member that did not leave cover it too.
async fn stopped_by_silence(
    ctx: &Ctx,
    rows: &StatusRows,
    input: &StatusInput<'_>,
    status: &mut Status,
) -> Result<(), ApiError> {
    let api = common::state_api(ctx)?;
    for inc in &mut status.incidents {
        let Some(due) = inc.escalation.next_due_at.as_deref().and_then(UtcMillis::parse_rfc3339) else { continue };
        let covering: Vec<&SilenceRow> = rows
            .silences
            .iter()
            .filter(|s| active_at(s, due))
            .filter(|s| s.uid.as_deref() == Some(input.uid) || s.folder.as_deref() == Some(input.folder))
            .collect();
        let whole = covering.iter().any(|s| s.series.is_none());
        let stopped = if whole {
            true
        } else if inc.kind == "firing" {
            let keys: Vec<String> = covering.iter().filter_map(|s| s.series.clone()).collect();
            if keys.is_empty() {
                false
            } else {
                let outside = common::state_result(ctx, api.alert_members_outside(&inc.id, &keys).await)?;
                outside == 0
            }
        } else {
            false
        };
        inc.escalation.stopped_by_silence = stopped;
    }
    Ok(())
}

/// The status of each alert of `inputs`, by uid, or `None` when this instance cannot read the state tables (30.4).
pub async fn statuses(ctx: &Ctx, inputs: &[StatusInput<'_>]) -> Option<HashMap<String, Status>> {
    let keys = common::keys(ctx).ok()?;
    let api = ctx.state.alert_api()?;
    let now = common::now();
    let uids: Vec<String> = inputs.iter().map(|i| i.uid.to_owned()).collect();
    let mut folders: Vec<String> = inputs.iter().map(|i| i.folder.to_owned()).collect();
    folders.sort();
    folders.dedup();
    let max = i64::try_from(MAX_STATUS_SERIES).unwrap_or(5);
    let mut rows = common::state_result(ctx, api.alert_status_rows(&uids, &folders, now, max).await).ok()?;
    // The versions `enable` and `disable` of an alert of a volume are in the history of the store (3.4).
    let services = common::services(ctx).ok()?;
    common::state_result(ctx, services.store.complete_status_toggles(&mut rows, &uids).await).ok()?;
    let mut out = HashMap::with_capacity(inputs.len());
    for input in inputs {
        let mut status = build(&rows, input, keys, now);
        stopped_by_silence(ctx, &rows, input, &mut status).await.ok()?;
        out.insert(input.uid.to_owned(), status);
    }
    Some(out)
}

/// The member `alerting` of the list of alerts and of the list of channels (30.4).
#[derive(Debug, Serialize, Clone)]
pub struct AlertingMember {
    running: bool,
    reason: Option<&'static str>,
    since: Option<String>,
}

impl AlertingMember {
    /// True when this instance read the state tables for the member: `last_send` of 30.17 needs it.
    pub fn readable(&self) -> bool {
        self.reason != Some("state_unavailable")
    }
}

/// Reads the member `alerting` (30.4): the lock of the leader in `pg_locks`, one time for each request.
pub async fn alerting_member(ctx: &Ctx) -> AlertingMember {
    let unavailable = |ctx: &Ctx| AlertingMember {
        running: false,
        reason: Some("state_unavailable"),
        since: ctx.state.state_failed_since().map(rfc3339),
    };
    let Some(api) = ctx.state.alert_api() else {
        ctx.state.note_state_read(false, common::now());
        return unavailable(ctx);
    };
    match common::state_result(ctx, api.alert_leader().await) {
        Err(_) => unavailable(ctx),
        Ok(f) if f.locked => AlertingMember { running: true, reason: None, since: None },
        Ok(f) => AlertingMember { running: false, reason: Some("no_leader"), since: f.newest_run.map(rfc3339) },
    }
}

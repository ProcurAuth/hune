// SPDX-License-Identifier: MIT OR Apache-2.0
//! The transactions of the leader on the state of one alert: the write of one run (26.12), the second transaction of
//! 26.12 rule 5, a failed check (25.14 rule 2, 26.11 rules 11 and 12) and a removal (25.14). Each one reads the state
//! of the alert (26.12 step 1), applies the pure machine of `hune_core::alert::state`, sends the writes in their order
//! and commits. After the commit it writes the events of 26.19.

use super::{Lost, LostReason, SessionQueue, Shared, WRITE_RETRY, new_row_id};
use crate::config::LogLevel;
use hune_core::alert::Alert;
use hune_core::alert::expr::Outcome;
use hune_core::alert::state::{
    AlertState, Check, CheckFault, IncidentKind, LeaveReason, RowId, Run, RunClass, Write, apply_check_fault,
    apply_failed_write, apply_removal, apply_run,
};
use hune_core::document::TextEnum;
use hune_core::etag::Etag;
use hune_store::postgres::alert_state::{StateError, id_text};
use serde_json::Value;

/// A transaction that did not commit and did not end the leadership, or the end of the leadership.
pub(super) enum Fail {
    /// An error that the same input gives again: the SQLSTATE class `22` or `23`, or a row that is not as the leader
    /// expects (26.12 rule 4). Hune does not repeat the transaction, and the leadership stays.
    Data(StateError),
    /// The leadership ends (26.10 rule 10, 26.12 rules 1 and 2).
    Lost(Lost),
}

/// Where one attempt failed.
pub(super) enum Step {
    /// A statement before `COMMIT`: the transaction rolled back.
    Statement(StateError),
    /// `COMMIT`: the outcome is unknown (26.12 rule 2).
    Commit(StateError),
}

pub(super) fn is_data(e: &StateError) -> bool {
    e.is_integrity()
        || e.sqlstate().is_some_and(|s| s.starts_with("22"))
        || matches!(e, StateError::Corrupt(_) | StateError::Unsupported(_))
}

/// The writes of a transaction for the stored state of one alert.
type Make<'a> = dyn FnMut(&AlertState) -> Vec<Write> + Send + 'a;

/// One attempt: `BEGIN` with the fence, the reads of 26.12 step 1, the writes of `make`, `COMMIT`. A list with no
/// write rolls back and commits nothing.
async fn attempt(queue: &SessionQueue, uid: &str, make: &mut Make<'_>) -> Result<(AlertState, Vec<Write>), Step> {
    let mut session = queue.lock().await;
    let mut tx = session.begin().await.map_err(Step::Statement)?;
    let state = tx.read_alert(uid).await.map_err(Step::Statement)?;
    let writes = make(&state);
    if writes.is_empty() {
        return Ok((state, writes));
    }
    #[cfg(test)]
    let writes = tests_hook::with_fault(uid, writes);
    tx.apply(uid, &writes).await.map_err(Step::Statement)?;
    tx.commit().await.map_err(Step::Commit)?;
    Ok((state, writes))
}

/// Runs one transaction on the state of one alert. An error that leaves the session usable repeats it `WRITE_RETRY`
/// times (26.12 rule 1). A second failure, an error that ends the session, a failed fence and an error at `COMMIT` end
/// the leadership (26.10 rules 10 and 11, 26.12 rule 2).
async fn transact(queue: &SessionQueue, uid: &str, make: &mut Make<'_>) -> Result<(AlertState, Vec<Write>), Fail> {
    let mut repeats = 0;
    loop {
        match attempt(queue, uid, make).await {
            Ok(done) => return Ok(done),
            Err(Step::Commit(e)) => return Err(Fail::Lost(Lost::of(LostReason::WriteFailed, &e))),
            Err(Step::Statement(e)) if e.ends_session() => {
                return Err(Fail::Lost(Lost::of(LostReason::SessionLost, &e)));
            }
            Err(Step::Statement(e)) if is_data(&e) => return Err(Fail::Data(e)),
            Err(Step::Statement(_)) if repeats < WRITE_RETRY => repeats += 1,
            Err(Step::Statement(e)) => return Err(Fail::Lost(Lost::of(LostReason::WriteFailed, &e))),
        }
    }
}

/// Writes one run in one transaction (26.12). After an error of the class `22` or `23`, a second transaction records
/// the run with `internal_error` and gives the incident member `run` a breach (rule 5). When it fails too, Hune writes
/// nothing more for the run. `Err` ends the leadership.
pub async fn write_run(
    shared: &Shared,
    queue: &SessionQueue,
    uid: &str,
    run: &Run<'_>,
    outcome: &Outcome,
) -> Result<(), Lost> {
    let keys = shared.machine_keys();
    let mut ids = new_row_id;
    let mut make = |state: &AlertState| apply_run(state, run, outcome, &keys, &mut ids);
    let first = match transact(queue, uid, &mut make).await {
        Ok((state, writes)) => {
            events(shared, uid, &state, &writes, None);
            return Ok(());
        }
        Err(Fail::Lost(lost)) => return Err(lost),
        Err(Fail::Data(e)) => e,
    };
    shared.state.metrics.alert.state_write_failures.inc();
    let mut ids = new_row_id;
    let mut make = |state: &AlertState| apply_failed_write(state, run, &keys, &mut ids);
    match transact(queue, uid, &mut make).await {
        Ok((state, writes)) => {
            events(shared, uid, &state, &writes, Some(&first));
            Ok(())
        }
        Err(Fail::Lost(lost)) => Err(lost),
        Err(Fail::Data(_)) => {
            shared.state.metrics.alert.state_write_failures.inc();
            Ok(())
        }
    }
}

/// Writes a failed check of a stored alert (25.14 rule 2, 26.11 rules 11 and 12): the run record `not_run`, the
/// member `run` at once in the state `firing`, and the `error` incident. The time is `wall()` at the start of the
/// transaction. The same etag and the same code write nothing. The function gives `false` when the transaction failed
/// with an error of the class `22` or `23`: the record is not written, and the caller writes it again later.
pub async fn write_check_fault(
    shared: &Shared,
    queue: &SessionQueue,
    alert: &Alert,
    etag: &Etag,
    fault: &CheckFault,
) -> Result<bool, Lost> {
    let uid = alert.uid.as_str();
    let keys = shared.machine_keys();
    let mut ids = new_row_id;
    let mut make = |state: &AlertState| {
        let check = Check { alert, etag, t: shared.clock.wall(), fault, instance: shared.instance };
        apply_check_fault(state, &check, &keys, &mut ids)
    };
    written(shared, transact(queue, uid, &mut make).await, uid)
}

/// Applies a version `disable` or `delete` to the state of an alert (25.14): its series rows and its run record go,
/// and each member of each open incident leaves with the reason, so each open incident closes. The time is `wall()`
/// at the start of the transaction. The function gives `false` when the transaction failed with an error of the class
/// `22` or `23`, for example a close before the open after a step back of the clock (24.2 rule 8): the removal is not
/// applied, and the caller applies it again later.
pub async fn write_removal(
    shared: &Shared,
    queue: &SessionQueue,
    uid: &str,
    reason: LeaveReason,
) -> Result<bool, Lost> {
    let keys = shared.machine_keys();
    let mut ids = new_row_id;
    let mut make = |state: &AlertState| apply_removal(state, shared.clock.wall(), reason, &keys, &mut ids);
    written(shared, transact(queue, uid, &mut make).await, uid)
}

/// The end of a transaction of a check or of a removal: `true` after the commit, `false` after an error of the class
/// `22` or `23`, which `hune_alert_state_write_failures_total` counts (26.20).
fn written(shared: &Shared, done: Result<(AlertState, Vec<Write>), Fail>, uid: &str) -> Result<bool, Lost> {
    match done {
        Ok((state, writes)) => {
            events(shared, uid, &state, &writes, None);
            Ok(true)
        }
        Err(Fail::Lost(lost)) => Err(lost),
        Err(Fail::Data(_)) => {
            shared.state.metrics.alert.state_write_failures.inc();
            Ok(false)
        }
    }
}

/// The kind and the level of an incident before the transaction, or from its insert in the transaction.
fn incident_of(
    state: &AlertState,
    writes: &[Write],
    id: RowId,
) -> Option<(IncidentKind, hune_core::alert::Severity, hune_core::time::UtcMillis)> {
    if let Some(oi) = state.incidents.iter().find(|o| o.incident.id == id) {
        return Some((oi.incident.kind, oi.incident.level, oi.incident.opened_at));
    }
    writes.iter().find_map(|w| match w {
        Write::InsertIncident(i) if i.id == id => Some((i.kind, i.level, i.opened_at)),
        _ => None,
    })
}

/// The members of an incident after the transaction, and the leave reason of the last member that left in it.
fn members_of(state: &AlertState, writes: &[Write], id: RowId) -> (usize, Option<LeaveReason>) {
    let mut keys: Vec<&str> = state
        .incidents
        .iter()
        .filter(|o| o.incident.id == id)
        .flat_map(|o| o.members.iter().map(|m| m.key.as_str()))
        .collect();
    let mut last = None;
    for w in writes {
        if let Write::PutMember(m) = w
            && m.incident == id
        {
            if !keys.contains(&m.key.as_str()) {
                keys.push(&m.key);
            }
            if let Some(left) = m.left {
                last = Some(left.reason);
            }
        }
    }
    (keys.len(), last)
}

/// Writes the events of 26.19 after the commit of a transaction (26.12 step 10), and the metrics of the runs (26.20).
/// `failed` is the error of the first transaction of 26.12 rule 5. No event holds a series key or a value (31.4).
fn events(shared: &Shared, uid: &str, state: &AlertState, writes: &[Write], failed: Option<&StateError>) {
    let log = &shared.state.logger;
    let metrics = &shared.state.metrics.alert;
    for w in writes {
        match w {
            Write::InsertIncident(i) => {
                log.event(LogLevel::Info, "incident.opened")
                    .field("incident", id_text(i.id))
                    .field("uid", uid)
                    .field("kind", i.kind.as_str())
                    .field("level", i.level.as_str())
                    .emit();
            }
            Write::SetIncidentLevel { incident, level } => {
                let Some((kind, from, _)) = incident_of(state, writes, *incident) else { continue };
                if level.rank() > from.rank() {
                    log.event(LogLevel::Info, "incident.raised")
                        .field("incident", id_text(*incident))
                        .field("uid", uid)
                        .field("kind", kind.as_str())
                        .field("from_level", from.as_str())
                        .field("level", level.as_str())
                        .emit();
                }
            }
            Write::CloseIncident { incident, closed_at } => {
                let Some((kind, _, opened_at)) = incident_of(state, writes, *incident) else { continue };
                let (members, reason) = members_of(state, writes, *incident);
                let seconds = (closed_at.as_millis() - opened_at.as_millis()).max(0) / 1000;
                log.event(LogLevel::Info, "incident.closed")
                    .field("incident", id_text(*incident))
                    .field("uid", uid)
                    .field("kind", kind.as_str())
                    .opt_str("reason", reason.map(TextEnum::as_str))
                    .field("members", members)
                    .field("duration_seconds", seconds)
                    .emit();
            }
            Write::PutRunRecord(r) => {
                if r.class != RunClass::NotRun {
                    metrics.runs.inc(&[r.class.as_str()]);
                    metrics.run_duration.observe(&[r.class.as_str()], f64::from(r.duration_ms) / 1000.0);
                }
                if matches!(r.class, RunClass::Error | RunClass::NotRun) {
                    // The detail is the reason text of 24.12, which holds no data of a source, or the SQLSTATE of the
                    // failed write of 26.12 rule 5.
                    let detail = match failed {
                        Some(e) => e.sqlstate().map_or(Value::Null, |s| Value::from(format!("sqlstate {s}"))),
                        None => r.reason.as_deref().map_or(Value::Null, Value::from),
                    };
                    log.event(LogLevel::Warn, "alert.run.failed")
                        .field("uid", uid)
                        .field("etag", r.etag.to_hex())
                        .field("class", r.class.as_str())
                        .opt_str("code", r.code.as_deref())
                        .opt_str("ref", r.fault_ref.as_deref())
                        .field("detail", detail)
                        .field("duration_ms", r.duration_ms)
                        .emit();
                }
            }
            _ => {}
        }
    }
}

/// The fault hook of the tests (32.1 rule 3): a unique violation at the write of a run (AL-P18).
#[cfg(test)]
pub(crate) mod tests_hook {
    use hune_core::alert::state::Write;
    use std::sync::{Mutex, PoisonError};

    /// The uids whose next write of a run gets a unique violation, one time each. A uid keeps the hook of one test
    /// apart from the runs of the other tests of the binary.
    pub static UNIQUE_VIOLATION: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Sends the run log row of the list two times, so the key `(uid, run_at)` gives `23505`.
    pub fn with_fault(uid: &str, mut writes: Vec<Write>) -> Vec<Write> {
        let mut armed = UNIQUE_VIOLATION.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(at) = armed.iter().position(|u| u == uid) else { return writes };
        let Some(row) = writes.iter().find(|w| matches!(w, Write::InsertRunLog(_))).cloned() else { return writes };
        armed.remove(at);
        writes.push(row);
        writes
    }
}

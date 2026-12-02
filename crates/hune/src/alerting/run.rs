// SPDX-License-Identifier: MIT OR Apache-2.0
//! One run of an alert (24.1 to 24.5): the ranges and the intervals of the queries, the queries through the engine of
//! the sources with the admission of 8.8, `MAX_IN_FLIGHT`, the deadlines, and the class of the run.
//!
//! A run never sends a message and never writes: [`run_alert`] gives the outcome, and [`super::write`] writes it.

use super::{MAX_IN_FLIGHT, Shared};
use crate::server::error::Code;
use crate::server::handlers::query::{
    Expanded, Failure, Origin, RunInfo, effective_limits, expand_query_with, refuse_instant, run_query_from,
};
use crate::server::source_blocks;
use hune_core::alert::Alert;
use hune_core::alert::expr::{Budgets, Outcome, RunCode, RunFault, evaluate, range::query_range};
use hune_core::document::{QueryData, QueryFormat, parse_duration_ms};
use hune_core::frame::Frame;
use hune_core::prom::PromUse;
use hune_core::sql::{ResolvedValues, compute_interval};
use hune_core::time::UtcMillis;
use hune_source::{AnySource, EffectiveLimits, QueryKind, SourceState};
use procurauth_pep::ceilings::Ceilings;
use std::sync::Arc;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::Instant;

/// The value of `RunInfo::action` of a run. It names the action of a `ceiling_exceeded` error, which a run never
/// gets: a run asks no question, so no ceiling applies (24.3 rule 8).
const RUN_ACTION: &str = "alert.run";

/// One query of a run, ready to send: the steps 5, 6 and 8 to 12 of 7.2 (23.3 rule 3).
struct Ready {
    source: AnySource,
    expanded: Expanded,
    limits: EffectiveLimits,
    source_id: String,
    query_ref: String,
    time_series: bool,
}

/// The run code of the Hune code of a failed query (24.12): the column "Cause". `state` is the state of the source
/// when Hune sent the query (8.11). `None` for `503 server_stopping`: the stop drops the run (24.1 rule 3).
pub fn run_code(code: Code, state: SourceState) -> Option<RunCode> {
    let reachable = matches!(state, SourceState::Up | SourceState::Unknown);
    Some(match code {
        Code::QueryTimeout => RunCode::Timeout,
        Code::SourceBusy => RunCode::SourceBusy,
        Code::QueryLimit | Code::QueryMemoryLimit | Code::SqlTooLarge => RunCode::ResultTooLarge,
        Code::SourceAccessDenied => RunCode::Auth,
        Code::SourceMisconfigured if reachable => RunCode::Auth,
        Code::SourceUnavailable if reachable => RunCode::Connect,
        Code::SourceMisconfigured | Code::SourceUnavailable => RunCode::SourceDown,
        Code::SourceBadResponse => RunCode::BadResponse,
        Code::QueryError | Code::SqlInvalid | Code::VariableValueRefused => RunCode::QueryError,
        Code::InvalidTimeRange => RunCode::InvalidTimeRange,
        Code::ServerStopping => return None,
        _ => RunCode::InternalError,
    })
}

/// The steps 5, 6 and 8 to 12 of 7.2 for one query of a run at the time `t`: the range of 23.5, the interval of 23.6,
/// and the expansion. A fault gives its run code, and Hune sends nothing to the source (24.12).
fn prepare(shared: &Shared, query: &QueryData, t: UtcMillis) -> Result<Ready, RunCode> {
    let config = &shared.state.config;
    let id = query.source.as_str();
    // The class C checks of 22.5 found the source in the configuration, and the configuration does not change.
    let source = shared.state.source(id).cloned().ok_or(RunCode::InternalError)?;
    let cfg = source_blocks::find(config, id).ok_or(RunCode::InternalError)?;
    let time_from = query.time_from.as_deref().ok_or(RunCode::InternalError)?;
    let range = query_range(t.as_millis(), time_from, query.time_shift.as_deref())?;
    let points = query.max_data_points.ok_or(RunCode::InternalError)?;
    // `min_interval` = `null` means 1 ms (23.3).
    let min_interval_ms = match query.min_interval.as_deref() {
        Some(text) => Some(parse_duration_ms(text).ok_or(RunCode::InternalError)?),
        None => None,
    };
    let interval =
        compute_interval(&range, points, min_interval_ms.unwrap_or(1).max(1)).map_err(|_| RunCode::InternalError)?;
    let code = |e: crate::server::error::ApiError| run_code(e.code, source.state()).unwrap_or(RunCode::InternalError);
    refuse_instant(&cfg, query.instant).map_err(code)?;
    let usage = PromUse::Panel { instant: query.instant, max_data_points: points, min_interval_ms };
    let expanded =
        expand_query_with(&cfg, &query.sql, &ResolvedValues::default(), range, Some(interval), None, Some(usage), None)
            .map_err(code)?;
    Ok(Ready {
        limits: effective_limits(&cfg, false, &Ceilings::default()),
        source,
        expanded,
        source_id: id.to_owned(),
        query_ref: query.query_ref.clone(),
        time_series: query.format == QueryFormat::TimeSeries,
    })
}

/// The answer of one query: a frame, or the run code of its fault. `Err(None)`: the stop of the process ended the
/// query (14.13 step 5), so the run is dropped.
type Answer = Result<Frame, Option<RunCode>>;

/// Sends one query through the engine of the sources, as the service (24.4): no request, no subject, the kind `alert`.
/// The drop of the future closes the connection to the source and writes `query.run` with `cancelled` (24.3 rule 14).
async fn send(state: Arc<crate::server::state::AppState>, uid: String, q: Ready) -> Answer {
    let origin = Origin { state: &state, request: None, trace: None };
    let info = RunInfo {
        kind: QueryKind::Alert,
        uid: Some(&uid),
        folder: None,
        panel: None,
        query_ref: Some(&q.query_ref),
        variable: None,
        annotation: None,
        source: &q.source_id,
        time_series: q.time_series,
        action: RUN_ACTION,
        lookup: false,
    };
    let at_send = q.source.state();
    match run_query_from(&origin, &q.source, &info, q.expanded, q.limits, None).await {
        Ok(frame) => Ok(frame),
        // A run has no client, so no query of a run ends with "the client left" (24.12 rule 3).
        Err(Failure::ClientLeft) => Err(Some(RunCode::InternalError)),
        Err(Failure::Api(e)) => Err(run_code(e.code, at_send)),
    }
}

/// The result of one run.
pub enum RunResult {
    /// The run ended with a class (24.5).
    Done(Outcome),
    /// A stop of the process dropped the run (24.1 rule 3): it has no class and writes no row.
    Dropped,
}

/// The step 4 of 24.1 and rule 1 of 24.5: the queries in ref order, `MAX_IN_FLIGHT` at a time. At the first fault,
/// no other query starts, the queries in flight after the fault are dropped, and the queries before it end. The
/// answers are a prefix of the queries in ref order: the last one is the first fault, when there is one. `None`: the
/// stop of the process dropped the run.
async fn queries(shared: &Shared, uid: &str, alert: &Alert, t: UtcMillis) -> Option<Vec<Result<Frame, RunCode>>> {
    let n = alert.queries.len();
    let mut answers: Vec<Option<Result<Frame, RunCode>>> = (0..n).map(|_| None).collect();
    let mut handles: Vec<Option<AbortHandle>> = (0..n).map(|_| None).collect();
    let mut set: JoinSet<(usize, Answer)> = JoinSet::new();
    let mut first_fault: Option<usize> = None;
    let mut next = 0usize;
    loop {
        while set.len() < MAX_IN_FLIGHT && next < n && first_fault.is_none() {
            let i = next;
            next += 1;
            match prepare(shared, &alert.queries[i], t) {
                Ok(ready) => {
                    let state = shared.state.clone();
                    let uid = uid.to_owned();
                    handles[i] = Some(set.spawn(async move { (i, send(state, uid, ready).await) }));
                }
                Err(code) => {
                    answers[i] = Some(Err(code));
                    first_fault = Some(i);
                }
            }
        }
        let Some(joined) = set.join_next().await else { break };
        // A task that this function aborted gives an error: a dropped query is not a fault (24.12 rule 3).
        let Ok((i, answer)) = joined else { continue };
        let answer = match answer {
            Ok(frame) => Ok(frame),
            Err(Some(code)) => Err(code),
            Err(None) => return None,
        };
        if answer.is_err() && first_fault.is_none_or(|f| i < f) {
            first_fault = Some(i);
            for h in handles.iter().skip(i + 1).flatten() {
                h.abort();
            }
        }
        answers[i] = Some(answer);
    }
    let end = first_fault.map_or(n, |f| f + 1);
    Some(answers.into_iter().take(end).map(|a| a.unwrap_or(Err(RunCode::InternalError))).collect())
}

/// Runs the steps 3 to 8 of 24.1 for one version of an alert, at the start time `t` and with the start of the
/// deadline `started` (24.2). The run deadline is `started` plus `alerting.max_evaluation_time`: it covers the
/// admission waits, the queries, the frames and the expressions (24.3 rules 9 to 13).
pub async fn run_alert(
    shared: &Shared,
    alert: Arc<hune_core::alert::CanonicalAlert>,
    t: UtcMillis,
    started: Instant,
) -> RunResult {
    let deadline = started + shared.keys.max_evaluation_time;
    let uid = alert.uid().as_str().to_owned();
    let answers = match tokio::time::timeout_at(deadline, queries(shared, &uid, alert.alert(), t)).await {
        Ok(Some(a)) => a,
        Ok(None) => return RunResult::Dropped,
        // 24.3 rule 12: the drop of the future drops each query in flight.
        Err(_) => return RunResult::Done(Outcome::Error(RunFault { code: RunCode::EvaluationTimeout, at: None })),
    };
    let budgets = Budgets { max_series: u64::from(shared.keys.max_series), max_cells: shared.keys.max_cells };
    // The frames and the expressions are work of the CPU, bounded by the budgets of 23.23: they run off the async
    // workers (3.7). The test of the deadline reads the same instant on the clock of the standard library.
    let left = deadline.saturating_duration_since(Instant::now());
    let std_deadline = std::time::Instant::now() + left;
    let work = tokio::task::spawn_blocking(move || {
        let refs: Vec<Result<&Frame, RunCode>> = answers.iter().map(|a| a.as_ref().map_err(|c| *c)).collect();
        evaluate(alert.alert(), &refs, budgets, &mut || std::time::Instant::now() >= std_deadline).1
    });
    match work.await {
        Ok(outcome) => RunResult::Done(outcome),
        Err(_) => RunResult::Done(Outcome::Error(RunFault { code: RunCode::InternalError, at: None })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hune_code_of_a_query_gives_the_run_code_of_24_12() {
        use SourceState::{Down, Misconfigured, Unknown, Up};
        assert_eq!(run_code(Code::QueryTimeout, Up), Some(RunCode::Timeout));
        assert_eq!(run_code(Code::SourceBusy, Up), Some(RunCode::SourceBusy));
        for c in [Code::QueryLimit, Code::QueryMemoryLimit, Code::SqlTooLarge] {
            assert_eq!(run_code(c, Up), Some(RunCode::ResultTooLarge));
        }
        assert_eq!(run_code(Code::SourceAccessDenied, Down), Some(RunCode::Auth));
        assert_eq!(run_code(Code::SourceMisconfigured, Up), Some(RunCode::Auth));
        assert_eq!(run_code(Code::SourceMisconfigured, Unknown), Some(RunCode::Auth));
        assert_eq!(run_code(Code::SourceMisconfigured, Misconfigured), Some(RunCode::SourceDown));
        assert_eq!(run_code(Code::SourceUnavailable, Up), Some(RunCode::Connect));
        assert_eq!(run_code(Code::SourceUnavailable, Unknown), Some(RunCode::Connect));
        assert_eq!(run_code(Code::SourceUnavailable, Down), Some(RunCode::SourceDown));
        assert_eq!(run_code(Code::SourceBadResponse, Up), Some(RunCode::BadResponse));
        for c in [Code::QueryError, Code::SqlInvalid, Code::VariableValueRefused] {
            assert_eq!(run_code(c, Up), Some(RunCode::QueryError));
        }
        assert_eq!(run_code(Code::InvalidTimeRange, Up), Some(RunCode::InvalidTimeRange));
        assert_eq!(run_code(Code::InternalError, Up), Some(RunCode::InternalError));
        assert_eq!(run_code(Code::ServerStopping, Up), None);
    }
}

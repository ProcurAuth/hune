// SPDX-License-Identifier: MIT OR Apache-2.0
//! One run of an alert (24.1 to 24.5): the ranges and the intervals of the queries, the queries through the engine of
//! the sources with the admission of 8.8, `MAX_IN_FLIGHT`, the deadlines, and the class of the run.
//!
//! A run never sends a message and never writes: [`run_alert`] gives the outcome, and [`super::write`] writes it.

use super::{MAX_IN_FLIGHT, Shared};
use crate::server::error::{ApiError, Code};
use crate::server::handlers::query::{
    Expanded, Failure, Origin, RunInfo, effective_limits, expand_query_with, refuse_instant, run_query_from,
};
use crate::server::source_blocks;
use crate::server::state::AppState;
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
/// The value of `RunInfo::action` of a dry run: a ceiling of an answer for `source.query` gives its
/// `ceiling_exceeded` (27.12).
const DRY_RUN_ACTION: &str = "source.query";

/// One query of a run, ready to send: the steps 5, 6 and 8 to 12 of 7.2 (23.3 rule 3).
struct Ready {
    source: AnySource,
    expanded: Expanded,
    limits: EffectiveLimits,
    source_id: String,
    query_ref: String,
    time_series: bool,
}

/// Who sends the queries of a run (24.4): the leader as the service, with no request (rule 5), or the dry run of a
/// request, with its request id, its subject and the ceilings of its answers for `source.query` (24.11 rules 6, 7).
#[derive(Clone)]
pub struct Sender {
    /// The shared state.
    pub state: Arc<AppState>,
    /// `alert` or `alert_dry_run`.
    pub kind: QueryKind,
    /// The request id and the subject of a dry run.
    pub request: Option<(String, String)>,
    /// The tracing context of the request of a dry run.
    pub trace: Option<crate::telemetry::Tracing>,
    /// The uid of the alert, or `None` for the dry run of a new alert (8.10).
    pub uid: Option<String>,
    /// The folder of the dry run of a new alert (8.10).
    pub folder: Option<String>,
    /// The ceilings of each source: empty for a run (24.3 rule 8).
    pub ceilings: Arc<std::collections::HashMap<String, Ceilings>>,
}

/// The end of the queries of a run with no class: the stop of the process (24.1 rule 3), or the refusal of a query
/// of a dry run above an effective limit that a ceiling gave (24.11 rule 6), which is an HTTP answer.
pub enum QueriesEnd {
    /// The stop of the process dropped the run.
    Dropped,
    /// `403 ceiling_exceeded`.
    Ceiling(ApiError),
}

/// `from_ms` and `to_ms` of the range of a query (24.2).
type Span = (i64, i64);

/// The answer of one query of a run, with the range of 24.2 when the run computed it.
pub struct QueryAnswer {
    /// The frame, or the run code of the fault.
    pub result: Result<Frame, RunCode>,
    /// `from_ms` and `to_ms` of the range.
    pub range: Option<(i64, i64)>,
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
fn prepare(
    state: &AppState,
    query: &QueryData,
    t: UtcMillis,
    ceilings: &Ceilings,
) -> Result<(Ready, Span), (RunCode, Option<Span>)> {
    let config = &state.config;
    let id = query.source.as_str();
    let fail = |code: RunCode| (code, None);
    // The class C checks of 22.5 found the source in the configuration, and the configuration does not change.
    let source = state.source(id).cloned().ok_or(fail(RunCode::InternalError))?;
    let cfg = source_blocks::find(config, id).ok_or(fail(RunCode::InternalError))?;
    let time_from = query.time_from.as_deref().ok_or(fail(RunCode::InternalError))?;
    let range = query_range(t.as_millis(), time_from, query.time_shift.as_deref()).map_err(fail)?;
    let span = (range.from_ms(), range.to_ms());
    let at = |code: RunCode| (code, Some(span));
    let points = query.max_data_points.ok_or(at(RunCode::InternalError))?;
    // `min_interval` = `null` means 1 ms (23.3).
    let min_interval_ms = match query.min_interval.as_deref() {
        Some(text) => Some(parse_duration_ms(text).ok_or(at(RunCode::InternalError))?),
        None => None,
    };
    let interval = compute_interval(&range, points, min_interval_ms.unwrap_or(1).max(1))
        .map_err(|_| at(RunCode::InternalError))?;
    let code =
        |e: crate::server::error::ApiError| at(run_code(e.code, source.state()).unwrap_or(RunCode::InternalError));
    refuse_instant(&cfg, query.instant).map_err(code)?;
    let usage = PromUse::Panel { instant: query.instant, max_data_points: points, min_interval_ms };
    let expanded =
        expand_query_with(&cfg, &query.sql, &ResolvedValues::default(), range, Some(interval), None, Some(usage), None)
            .map_err(code)?;
    let ready = Ready {
        limits: effective_limits(&cfg, false, ceilings),
        source,
        expanded,
        source_id: id.to_owned(),
        query_ref: query.query_ref.clone(),
        time_series: query.format == QueryFormat::TimeSeries,
    };
    Ok((ready, span))
}

/// The fault of one query: the run code, the stop of the process (14.13 step 5), or the refusal of a ceiling of a
/// dry run.
enum Fault {
    Code(RunCode),
    Dropped,
    Ceiling(ApiError),
}

/// The answer of one query: a frame, or its fault.
type Answer = Result<Frame, Fault>;

/// Sends one query through the engine of the sources (24.4). A run sends it as the service: no request, no subject,
/// the kind `alert`. A dry run sends it with its request id and its subject, the kind `alert_dry_run`. The drop of the
/// future closes the connection to the source and writes `query.run` with `cancelled` (24.3 rule 14).
async fn send(sender: Sender, q: Ready) -> Answer {
    let (result, at_send) = send_raw(&sender, q).await;
    match result {
        Ok(frame) => Ok(frame),
        // A run has no client, so no query of a run ends with "the client left" (24.12 rule 3).
        Err(Failure::ClientLeft) => Err(Fault::Code(RunCode::InternalError)),
        // 24.11 rule 6: a query of a dry run above an effective limit that a ceiling gave stops the dry run.
        Err(Failure::Api(e)) if e.code == Code::CeilingExceeded && sender.request.is_some() => Err(Fault::Ceiling(e)),
        Err(Failure::Api(e)) => Err(run_code(e.code, at_send).map_or(Fault::Dropped, Fault::Code)),
    }
}

/// The step of [`send`] that talks to the source: the frame or the failure, with the state of the source when Hune
/// sent the query (8.11).
async fn send_raw(sender: &Sender, q: Ready) -> (Result<Frame, Failure>, SourceState) {
    let origin = Origin {
        state: &sender.state,
        request: sender.request.as_ref().map(|(id, subject)| (id.as_str(), subject.as_str())),
        trace: sender.trace.as_ref(),
    };
    let info = RunInfo {
        kind: sender.kind,
        uid: sender.uid.as_deref(),
        folder: sender.folder.as_deref(),
        panel: None,
        query_ref: Some(&q.query_ref),
        variable: None,
        annotation: None,
        source: &q.source_id,
        time_series: q.time_series,
        action: if sender.request.is_some() { DRY_RUN_ACTION } else { RUN_ACTION },
        lookup: false,
    };
    let at_send = q.source.state();
    (run_query_from(&origin, &q.source, &info, q.expanded, q.limits, None).await, at_send)
}

/// The fault of the one query of the route "run query" (30.12a): the run code of 24.12, and the text that the source
/// gave for its refusal.
pub struct OneFault {
    /// The run code of the fault (24.12).
    pub code: RunCode,
    /// The text of the refusal of the source: the first line of its message, at most 1,000 bytes, with no secret and no
    /// row of data (6.7, 8.5). It is `Some` for `query_error`, `query_memory_limit` and `source_access_denied`. 24.12
    /// rule 1 and the reasons of the alerts never hold it: only the route "run query" gives it (30.12a).
    pub source_message: Option<String>,
}

/// The answer of the one query of the route "run query" (30.12a).
pub struct OneAnswer {
    /// `from_ms` and `to_ms` of the range (23.5), when Hune computed it.
    pub range: Option<(i64, i64)>,
    /// The effective limits of the query: the rows and the time of the key of the source, lowered by the ceilings of
    /// the answer for `source.query`. `None` when the query did not get to the source.
    pub limits: Option<(u64, std::time::Duration)>,
    /// The frame, or the fault.
    pub result: Result<Frame, OneFault>,
}

/// Runs the one query of the route "run query" (30.12a) with the steps of a dry run: the range of 23.5 and the interval
/// of 23.6 at the time `t`, the expansion of 7.2, the engine of the sources with the admission of 8.8, and the ceilings
/// of `sender`. It runs no expression and writes nothing. The ends are those of [`queries`].
pub async fn one_query(sender: &Sender, query: &QueryData, t: UtcMillis) -> Result<OneAnswer, QueriesEnd> {
    let none = Ceilings::default();
    let ceilings = sender.ceilings.get(query.source.as_str()).unwrap_or(&none);
    let (ready, range) = match prepare(&sender.state, query, t, ceilings) {
        Ok(prepared) => prepared,
        Err((code, range)) => {
            let result = Err(OneFault { code, source_message: None });
            return Ok(OneAnswer { range, limits: None, result });
        }
    };
    let limits = Some((ready.limits.max_result_rows, ready.limits.max_execution_time));
    let (result, at_send) = send_raw(sender, ready).await;
    let result = match result {
        Ok(frame) => Ok(frame),
        Err(Failure::ClientLeft) => Err(OneFault { code: RunCode::InternalError, source_message: None }),
        Err(Failure::Api(e)) if e.code == Code::CeilingExceeded && sender.request.is_some() => {
            return Err(QueriesEnd::Ceiling(e));
        }
        Err(Failure::Api(e)) => {
            let Some(code) = run_code(e.code, at_send) else { return Err(QueriesEnd::Dropped) };
            let from_source = matches!(e.code, Code::QueryError | Code::QueryMemoryLimit | Code::SourceAccessDenied);
            Err(OneFault { code, source_message: from_source.then(|| hune_source::first_line(&e.message)) })
        }
    };
    Ok(OneAnswer { range: Some(range), limits, result })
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
/// answers are a prefix of the queries in ref order: the last one is the first fault, when there is one.
pub async fn queries(sender: &Sender, alert: &Alert, t: UtcMillis) -> Result<Vec<QueryAnswer>, QueriesEnd> {
    let n = alert.queries.len();
    let mut answers: Vec<Option<Result<Frame, RunCode>>> = (0..n).map(|_| None).collect();
    let mut ranges: Vec<Option<(i64, i64)>> = vec![None; n];
    let mut handles: Vec<Option<AbortHandle>> = (0..n).map(|_| None).collect();
    let mut set: JoinSet<(usize, Answer)> = JoinSet::new();
    let mut first_fault: Option<usize> = None;
    let mut next = 0usize;
    let none = Ceilings::default();
    loop {
        while set.len() < MAX_IN_FLIGHT && next < n && first_fault.is_none() {
            let i = next;
            next += 1;
            let query = &alert.queries[i];
            let ceilings = sender.ceilings.get(query.source.as_str()).unwrap_or(&none);
            match prepare(&sender.state, query, t, ceilings) {
                Ok((ready, range)) => {
                    ranges[i] = Some(range);
                    let sender = sender.clone();
                    handles[i] = Some(set.spawn(async move { (i, send(sender, ready).await) }));
                }
                Err((code, range)) => {
                    ranges[i] = range;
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
            Err(Fault::Code(code)) => Err(code),
            Err(Fault::Dropped) => return Err(QueriesEnd::Dropped),
            Err(Fault::Ceiling(e)) => return Err(QueriesEnd::Ceiling(e)),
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
    Ok(answers
        .into_iter()
        .zip(ranges)
        .take(end)
        .map(|(a, range)| QueryAnswer { result: a.unwrap_or(Err(RunCode::InternalError)), range })
        .collect())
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
    let sender = Sender {
        state: shared.state.clone(),
        kind: QueryKind::Alert,
        request: None,
        trace: None,
        uid: Some(alert.uid().as_str().to_owned()),
        folder: None,
        ceilings: Arc::new(std::collections::HashMap::new()),
    };
    let answers = match tokio::time::timeout_at(deadline, queries(&sender, alert.alert(), t)).await {
        Ok(Ok(a)) => a.into_iter().map(|a| a.result).collect::<Vec<_>>(),
        Ok(Err(_)) => return RunResult::Dropped,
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

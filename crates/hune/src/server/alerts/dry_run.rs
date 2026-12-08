// SPDX-License-Identifier: MIT OR Apache-2.0
//! `POST /api/alerts/dry-run` (30.12, 24.11): runs a draft once on the instance that gets the request.
//!
//! The order is the order of 30.20: the body, the pre-pass of the sources, the lookup, the questions (the use
//! `alert.write` with `source.query` on each source), the checks of the draft in `spawn_blocking`, the permits, then
//! the run. The dry run reads no state, writes nothing and sends no message (24.11 rule 4). Its queries pass the
//! admission with the subject of the request, and the ceilings of each answer for `source.query` apply to them.

use super::check;
use super::common::{self, rfc3339};
use super::docs::{DRAFT_SHAPE, DraftTarget, draft_faults, draft_target};
use super::gate::{self, Named, Others};
use super::limits::MAX_DRY_RUN_BYTES;
use crate::alerting::run::{QueriesEnd, QueryAnswer, Sender, queries};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::json::parse_and_check_with;
use crate::server::response::{Response, bytes_response};
use crate::server::state::SubjectSlot;
use bytes::Bytes;
use http::StatusCode;
use hune_core::alert::expr::types::{RefType, math_type, output_type, query_type};
use hune_core::alert::expr::{Budgets, ConditionItem, Outcome, RefValue, RunCode, RunFault, evaluate};
use hune_core::alert::state::{RefPlace, reason_text};
use hune_core::alert::{Alert, ExpressionBody};
use hune_core::document::TextEnum;
use hune_core::frame::{Frame, write_json_string};
use hune_source::QueryKind;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

/// The permits of one dry run (30.21): one of the instance and, in the mode `authzen`, the one of the subject.
pub(super) struct DryRunPermit {
    _instance: OwnedSemaphorePermit,
    _subject: Option<SubjectSlot>,
}

/// Takes the permits of a dry run, or gives `503 server_busy` with `Retry-After: 1` (30.21).
pub(super) fn permit(ctx: &Ctx) -> Result<DryRunPermit, ApiError> {
    let busy = || ApiError::new(Code::ServerBusy, "Too many dry runs are in flight.");
    let subject = if ctx.state.access.is_some() {
        Some(ctx.state.dry_run_subjects.try_take(&ctx.subject).ok_or_else(busy)?)
    } else {
        None
    };
    let instance = ctx.state.dry_runs.clone().try_acquire_owned().map_err(|_| busy())?;
    Ok(DryRunPermit { _instance: instance, _subject: subject })
}

/// A number of an answer (30.1 rule 5): a JSON number when it is finite, else `"nan"`, `"inf"` or `"-inf"`.
fn number(out: &mut String, v: f64) {
    if v.is_nan() {
        out.push_str("\"nan\"");
    } else if v == f64::INFINITY {
        out.push_str("\"inf\"");
    } else if v == f64::NEG_INFINITY {
        out.push_str("\"-inf\"");
    } else {
        out.push_str(&serde_json::Value::from(v).to_string());
    }
}

fn opt_number(out: &mut String, v: Option<f64>) {
    match v {
        Some(v) => number(out, v),
        None => out.push_str("null"),
    }
}

fn text(out: &mut String, s: &str) {
    write_json_string(out, s);
}

fn opt_text(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => text(out, s),
        None => out.push_str("null"),
    }
}

/// The labels of an item: an object of texts in byte order of the names (30.12).
fn labels(out: &mut String, pairs: &[(String, String)]) {
    out.push('{');
    for (i, (name, value)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        text(out, name);
        out.push(':');
        text(out, value);
    }
    out.push('}');
}

/// The member `items` of an expression ref (30.12). A Threshold item also has `level`, from the condition items by
/// their series key.
fn items(out: &mut String, value: &RefValue, levels: Option<&HashMap<String, Option<&'static str>>>) {
    out.push('[');
    match value {
        RefValue::Numbers(list) => {
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"labels\":");
                labels(out, item.labels.labels());
                out.push_str(",\"value\":");
                opt_number(out, item.value);
                if let Some(levels) = levels {
                    let key = hune_core::alert::expr::threshold::series_key(&item.labels);
                    out.push_str(",\"level\":");
                    opt_text(out, levels.get(&key).copied().flatten());
                }
                out.push('}');
            }
        }
        RefValue::Series(list) => {
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"labels\":");
                labels(out, item.labels.labels());
                out.push_str(",\"times\":[");
                for (j, p) in item.points.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    number(out, p.time_ms);
                }
                out.push_str("],\"values\":[");
                for (j, p) in item.points.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    number(out, p.value);
                }
                out.push_str("]}");
            }
        }
    }
    out.push(']');
}

/// The static type of each ref of an alert (23.21), for a ref that did not run.
fn static_types(alert: &Alert) -> HashMap<String, Option<RefType>> {
    let mut types: HashMap<String, Option<RefType>> = HashMap::new();
    for q in &alert.queries {
        types.insert(q.query_ref.clone(), query_type(q.format));
    }
    for e in &alert.expressions {
        let t = match &e.body {
            ExpressionBody::Math { tree, .. } => {
                math_type(tree.refs.iter().map(|r| types.get(&r.name).copied().flatten()))
            }
            other => output_type(other.kind()),
        };
        types.insert(e.expr_ref.clone(), t);
    }
    types
}

/// One ref of the answer before the size cap: its fixed head and its data.
struct RefPart {
    /// The members before the data: `ref`, `kind`, `type`, `result`, `code` and, for a query, `from_ms` and `to_ms`.
    head: String,
    /// The member `frame` or `items`, with its comma, or empty.
    data: String,
    /// True for an expression: the data of the expressions come first in the walk of the cap (30.12 rule 2).
    expression: bool,
}

/// The facts of the run for the answer.
struct RunFacts {
    at: String,
    duration_ms: u64,
    outcome: Outcome,
    refs: Vec<RefPart>,
    condition: Option<Vec<ConditionItem>>,
}

/// Builds the parts of the refs from the answers of the queries and the refs of the evaluation (30.12).
fn ref_parts(
    alert: &Alert,
    answers: &[QueryAnswer],
    computed: &[(String, RefValue)],
    fault: Option<&RunFault>,
    condition: Option<&[ConditionItem]>,
) -> Vec<RefPart> {
    let types = static_types(alert);
    let levels: HashMap<String, Option<&'static str>> =
        condition.unwrap_or(&[]).iter().map(|c| (c.key.clone(), c.level.map(TextEnum::as_str))).collect();
    let failed_ref = fault.and_then(|f| f.at.as_deref());
    let mut out = Vec::new();
    let head = |name: &str, kind: &str, t: Option<RefType>, result: &str, code: Option<&str>| {
        let mut h = String::from("{\"ref\":");
        text(&mut h, name);
        h.push_str(",\"kind\":");
        text(&mut h, kind);
        h.push_str(",\"type\":");
        opt_text(&mut h, t.map(RefType::name));
        h.push_str(",\"result\":");
        text(&mut h, result);
        h.push_str(",\"code\":");
        opt_text(&mut h, code);
        h
    };
    for (i, q) in alert.queries.iter().enumerate() {
        let name = q.query_ref.as_str();
        let answer = answers.get(i);
        let value = computed.iter().find(|(n, _)| n == name).map(|(_, v)| v);
        let (result, code) = match (answer.map(|a| &a.result), failed_ref == Some(name)) {
            (_, true) => ("failed", fault.map(|f| f.code.as_str())),
            (Some(Ok(_)), false) if value.is_some() => ("ok", None),
            (Some(Err(code)), false) => ("failed", Some(code.as_str())),
            _ => ("not_run", None),
        };
        let t = value.map(RefValue::ref_type).or_else(|| types.get(name).copied().flatten());
        let mut h = head(name, "query", t, result, code);
        if let Some((from, to)) = answer.and_then(|a| a.range) {
            h.push_str(&format!(",\"from_ms\":{from},\"to_ms\":{to}"));
        } else {
            h.push_str(",\"from_ms\":null,\"to_ms\":null");
        }
        let mut data = String::new();
        if let Some(Ok(frame)) = answer.map(|a| &a.result) {
            // The frame of 7.16 without `etag`, as for a preview (30.12).
            let mut f: Frame = frame.clone();
            f.etag = None;
            data.push_str(",\"frame\":");
            f.write_json(&mut data);
        }
        out.push(RefPart { head: h, data, expression: false });
    }
    for e in &alert.expressions {
        let name = e.expr_ref.as_str();
        let value = computed.iter().find(|(n, _)| n == name).map(|(_, v)| v);
        let (result, code) = match (value, failed_ref == Some(name)) {
            (_, true) => ("failed", fault.map(|f| f.code.as_str())),
            (Some(_), false) => ("ok", None),
            (None, false) => ("not_run", None),
        };
        let t = value.map(RefValue::ref_type).or_else(|| types.get(name).copied().flatten());
        let h = head(name, e.body.kind().as_str(), t, result, code);
        let mut data = String::new();
        if let Some(v) = value {
            data.push_str(",\"items\":");
            let threshold = matches!(e.body, ExpressionBody::Threshold { .. });
            items(&mut data, v, threshold.then_some(&levels));
        }
        out.push(RefPart { head: h, data, expression: true });
    }
    out
}

/// Writes the answer of 30.12 within `MAX_DRY_RUN_BYTES`: the condition rows in full, then the data of the
/// expressions in ref order, then the frames of the queries in ref order. The first data that would pass the cap gets
/// `omitted` = `answer_size`, and each data after it in this walk too. A frame or a list of items is never cut.
fn answer(alert: &Alert, facts: &RunFacts) -> String {
    let (class, code, fault_ref, option) = match &facts.outcome {
        Outcome::Decided(_) => ("decided", None, None, None),
        Outcome::NoData(r) => {
            ("no_data", Some(RunCode::NoData), Some(r.as_str()), Some(("if_no_data", alert.if_no_data)))
        }
        Outcome::Error(f) => ("error", Some(f.code), f.at.as_deref(), Some(("if_error", alert.if_error))),
    };
    let reason = code.map(|c| reason_text(c, RefPlace::of(alert, fault_ref), fault_ref));
    let mut head = String::from("{\"at\":");
    text(&mut head, &facts.at);
    head.push_str(&format!(",\"duration_ms\":{},\"class\":", facts.duration_ms));
    text(&mut head, class);
    head.push_str(",\"code\":");
    opt_text(&mut head, code.map(RunCode::as_str));
    head.push_str(",\"ref\":");
    opt_text(&mut head, fault_ref);
    head.push_str(",\"reason\":");
    opt_text(&mut head, reason.as_deref());
    head.push_str(",\"option\":");
    match option {
        Some((member, value)) => {
            head.push_str("{\"member\":");
            text(&mut head, member);
            head.push_str(",\"value\":");
            text(&mut head, value.as_str());
            head.push('}');
        }
        None => head.push_str("null"),
    }
    // 30.12: `condition` is `null` for the class `error` and when the condition did not run, `[]` with no item.
    let mut condition = String::new();
    match (&facts.outcome, &facts.condition) {
        (Outcome::Error(_), _) | (_, None) => condition.push_str("null"),
        (_, Some(rows)) => {
            let mut rows: Vec<&ConditionItem> = rows.iter().collect();
            rows.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
            condition.push('[');
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    condition.push(',');
                }
                condition.push_str("{\"key\":");
                text(&mut condition, &row.key);
                condition.push_str(",\"value\":");
                number(&mut condition, row.value);
                condition.push_str(",\"verdict\":");
                text(&mut condition, if row.breach { "breach" } else { "clear" });
                condition.push_str(",\"level\":");
                opt_text(&mut condition, row.level.map(TextEnum::as_str));
                condition.push('}');
            }
            condition.push(']');
        }
    }
    // The fixed size: the head, the condition, each head of a ref with `"omitted":"answer_size"` and the closing
    // bytes. The data of the refs then go in the walk of rule 2 while they fit.
    const OMITTED: &str = ",\"omitted\":\"answer_size\"}";
    let fixed = head.len()
        + ",\"truncated\":false,\"condition\":".len()
        + condition.len()
        + ",\"refs\":[]}".len()
        + facts.refs.iter().map(|r| r.head.len() + OMITTED.len() + 1).sum::<usize>();
    let mut size = fixed;
    let mut keep = vec![false; facts.refs.len()];
    let order = facts
        .refs
        .iter()
        .enumerate()
        .filter(|(_, r)| r.expression)
        .chain(facts.refs.iter().enumerate().filter(|(_, r)| !r.expression));
    let mut stopped = false;
    for (i, r) in order {
        if r.data.is_empty() {
            keep[i] = true;
            continue;
        }
        // `"omitted":null` is shorter than the text of `answer_size`, so a kept ref never grows the fixed size.
        if !stopped && size + r.data.len() <= MAX_DRY_RUN_BYTES {
            size += r.data.len();
            keep[i] = true;
        } else {
            stopped = true;
        }
    }
    let truncated = keep.iter().any(|k| !k);
    let mut out = head;
    out.push_str(&format!(",\"truncated\":{truncated},\"condition\":"));
    out.push_str(&condition);
    out.push_str(",\"refs\":[");
    for (i, r) in facts.refs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&r.head);
        if keep[i] {
            out.push_str(&r.data);
            out.push_str(",\"omitted\":null}");
        } else {
            out.push_str(OMITTED);
        }
    }
    out.push_str("]}");
    out
}

/// `POST /api/alerts/dry-run` (30.12).
pub async fn dry_run(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let body = parse_and_check_with(&req.body, &DRAFT_SHAPE, &["document"], draft_faults)?;
    let bytes = body.member_bytes(&req.body, "document").ok_or_else(ApiError::internal)?.to_vec();
    let services = common::services(&ctx)?;
    // The pre-pass: the dry run asks `source.query` on each source and no `channel.notify` (27.8, 27.9).
    let named = check::prepass(&ctx, &bytes, keys);
    let sources_only = super::prepass::Named { sources: named.sources.clone(), channels: Vec::new() };
    let others = Named { sources: &sources_only.sources, channels: &[] };
    let target = draft_target(&ctx, services, &body.value, Others::Named(others)).await?;
    let ceilings = gate::dry_run(&ctx, target.node(), &sources_only.sources).await?;
    // The deadline of a dry run starts after the decision (27.16).
    let started = tokio::time::Instant::now();
    let asked = check::asked(&ctx, &sources_only, false);
    let checked = check::check_write(&ctx, req.place.take(), bytes, target.expected_uid(), asked, false).await?;
    let valid = check::valid_or_error(&ctx, checked)?;
    let _permit = permit(&ctx)?;
    let alert = Arc::new(valid.alert);
    let t = common::now();
    let sender = Sender {
        state: ctx.state.clone(),
        kind: QueryKind::AlertDryRun,
        request: Some((ctx.request_id.clone(), ctx.subject.clone())),
        trace: Some(ctx.trace.clone()),
        uid: match &target {
            DraftTarget::Saved(e) => Some(e.uid().as_str().to_owned()),
            DraftTarget::New(_) => None,
        },
        folder: match &target {
            DraftTarget::Saved(_) => None,
            DraftTarget::New(f) => Some(f.as_str().to_owned()),
        },
        ceilings: Arc::new(ceilings),
    };
    let deadline = started + keys.max_evaluation_time;
    let answers = match tokio::time::timeout_at(deadline, queries(&sender, alert.alert(), t)).await {
        Ok(Ok(a)) => Some(a),
        // 24.11 rule 6: a query above an effective limit that a ceiling gave stops the dry run with the HTTP answer.
        Ok(Err(QueriesEnd::Ceiling(e))) => return Err(e),
        Ok(Err(QueriesEnd::Dropped)) => {
            return Err(ApiError::new(Code::ServerStopping, "The server is stopping."));
        }
        Err(_) => None,
    };
    let budgets = Budgets { max_series: u64::from(keys.max_series), max_cells: keys.max_cells };
    let left = deadline.saturating_duration_since(tokio::time::Instant::now());
    let std_deadline = std::time::Instant::now() + left;
    let at = rfc3339(t);
    let doc = Arc::clone(&alert);
    let body = tokio::task::spawn_blocking(move || {
        let alert = doc.alert();
        let (outcome, computed, condition, answers) = match answers {
            None => {
                // 24.3 rule 12: the deadline ended in the queries: `evaluation_timeout` with no ref.
                let fault = RunFault { code: RunCode::EvaluationTimeout, at: None };
                (Outcome::Error(fault), Vec::new(), None, Vec::new())
            }
            Some(answers) => {
                let refs: Vec<Result<&Frame, RunCode>> =
                    answers.iter().map(|a| a.result.as_ref().map_err(|c| *c)).collect();
                let (evaluation, outcome) =
                    evaluate(alert, &refs, budgets, &mut || std::time::Instant::now() >= std_deadline);
                let computed: Vec<(String, RefValue)> =
                    evaluation.refs().map(|(n, v)| (n.to_owned(), v.clone())).collect();
                let condition = match &outcome {
                    Outcome::Decided(items) => Some(items.clone()),
                    Outcome::NoData(r) if *r == alert.condition => Some(Vec::new()),
                    _ => None,
                };
                (outcome, computed, condition, answers)
            }
        };
        let fault = match &outcome {
            Outcome::Error(f) => Some(f.clone()),
            _ => None,
        };
        let refs = ref_parts(alert, &answers, &computed, fault.as_ref(), condition.as_deref());
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        answer(alert, &RunFacts { at, duration_ms, outcome, refs, condition })
    })
    .await
    .map_err(|_| ApiError::internal())?;
    Ok(bytes_response(StatusCode::OK, "application/json", Bytes::from(body)))
}

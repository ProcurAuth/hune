// SPDX-License-Identifier: MIT OR Apache-2.0
//! `POST /api/alerts/run-query` (30.12a): runs the one query of a draft and gives its raw result.
//!
//! The route is a dry run of one query. It takes the steps of 30.20 as the dry run does: the body, the pre-pass of the
//! source, the lookup, the questions (the use `alert.write` with `source.query` on the source), the checks of the query
//! in `spawn_blocking`, the permit of the dry runs, then the run. It evaluates no condition, writes no state and no run
//! record, and it sends no message. It needs no leader: it runs on the instance that gets the request (30.12 rule 3).
//!
//! It is the one place where the text of a refusal of a source goes to the client of an alert route: the member
//! `source_message` (30.12a, 33.18). The reasons of the alerts and the messages never hold it (24.12 rule 1).

use super::check;
use super::common::{self, rfc3339};
use super::docs::{DraftTarget, draft_faults, draft_target};
use super::dry_run::permit;
use super::gate::{self, Named, Others};
use super::limits::{MAX_DRY_RUN_BYTES, MAX_RUN_QUERY_ROWS};
use crate::alerting::run::{OneAnswer, OneFault, QueriesEnd, Sender, one_query};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::json::{Member, Shape, parse_and_check_with};
use crate::server::response::{Response, bytes_response};
use bytes::Bytes;
use http::StatusCode;
use hune_core::alert::expr::RunCode;
use hune_core::alert::state::{RefPlace, reason_text};
use hune_core::frame::{Frame, write_json_string};
use hune_source::QueryKind;
use std::sync::Arc;

static FOLDER_TEXT: Shape = Shape::Str { min_chars: 1, max_chars: 40 };
static QUERY_MEMBERS: [Member; 3] = [
    Member { name: "uid", shape: FOLDER_TEXT, required: false },
    Member { name: "folder", shape: FOLDER_TEXT, required: false },
    Member { name: "query", shape: Shape::Any, required: true },
];
/// The closed body of the route "run query" (30.12a): the body of 30.10 with the member `query` in place of `document`.
static QUERY_SHAPE: Shape = Shape::Object(&QUERY_MEMBERS);

/// The facts of the run for the answer.
struct Facts {
    query_ref: String,
    source: String,
    at: String,
    duration_ms: u64,
    answer: OneAnswer,
}

/// Writes a text or `null`.
fn opt_text(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => write_json_string(out, s),
        None => out.push_str("null"),
    }
}

/// The frame of the answer: the first rows within `MAX_RUN_QUERY_ROWS` and `MAX_DRY_RUN_BYTES`, with the JSON of the
/// frame (7.16, without `etag`). A frame that is too large in bytes loses its last rows by halves until it fits.
fn frame_part(frame: &Frame) -> (String, usize) {
    let mut rows = frame.rows.min(MAX_RUN_QUERY_ROWS);
    loop {
        let head = frame.head(rows);
        let mut json = String::new();
        head.write_json(&mut json);
        if json.len() <= MAX_DRY_RUN_BYTES || rows == 0 {
            return (json, rows);
        }
        rows /= 2;
    }
}

/// Writes the answer of 30.12a.
fn answer(facts: &Facts) -> String {
    let (result, code, source_message) = match &facts.answer.result {
        Ok(_) => ("ok", None, None),
        Err(OneFault { code, source_message }) => ("failed", Some(*code), source_message.as_deref()),
    };
    let reason = code.map(|c| reason_text(c, RefPlace::Query, Some(&facts.query_ref)));
    let mut out = String::from("{\"ref\":");
    write_json_string(&mut out, &facts.query_ref);
    out.push_str(",\"source\":");
    write_json_string(&mut out, &facts.source);
    out.push_str(",\"ran_at\":");
    write_json_string(&mut out, &facts.at);
    out.push_str(&format!(",\"duration_ms\":{},\"result\":\"{result}\",\"code\":", facts.duration_ms));
    opt_text(&mut out, code.map(RunCode::as_str));
    out.push_str(",\"reason\":");
    opt_text(&mut out, reason.as_deref());
    out.push_str(",\"source_message\":");
    opt_text(&mut out, source_message);
    match facts.answer.range {
        Some((from, to)) => out.push_str(&format!(",\"from_ms\":{from},\"to_ms\":{to}")),
        None => out.push_str(",\"from_ms\":null,\"to_ms\":null"),
    }
    match facts.answer.limits {
        Some((rows, time)) => {
            out.push_str(&format!(",\"limits\":{{\"max_rows\":{rows},\"max_duration_ms\":{}}}", time.as_millis()));
        }
        None => out.push_str(",\"limits\":null"),
    }
    match &facts.answer.result {
        Ok(frame) => {
            let (json, kept) = frame_part(frame);
            out.push_str(&format!(
                ",\"row_count\":{},\"truncated\":{},\"frame\":{json}}}",
                frame.rows,
                kept < frame.rows
            ));
        }
        Err(_) => out.push_str(",\"row_count\":null,\"truncated\":false,\"frame\":null}"),
    }
    out
}

/// `POST /api/alerts/run-query` (30.12a).
pub async fn run_query(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let keys = common::keys(&ctx)?;
    let body = parse_and_check_with(&req.body, &QUERY_SHAPE, &["query"], draft_faults)?;
    let bytes = body.member_bytes(&req.body, "query").ok_or_else(ApiError::internal)?.to_vec();
    let services = common::services(&ctx)?;
    // The pre-pass: the route asks `source.query` on the source of the query and no `channel.notify` (27.8, 27.9).
    let named = check::prepass_query(&ctx, &bytes);
    let others = Named { sources: &named.sources, channels: &[], writes: &[] };
    let target = draft_target(&ctx, services, &body.value, Others::Named(others)).await?;
    let ceilings = gate::dry_run(&ctx, target.node(), &named.sources).await?;
    // The deadline starts after the decision (27.16).
    let started = tokio::time::Instant::now();
    let asked = check::asked(&ctx, &named, false, &[]);
    let checked = check::check_query(&ctx, req.place.take(), bytes, asked).await?;
    let query = check::valid_query_or_error(&ctx, checked)?;
    let _permit = permit(&ctx)?;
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
    let answer_of = match tokio::time::timeout_at(deadline, one_query(&sender, &query, t)).await {
        Ok(Ok(a)) => a,
        // 24.11 rule 6: a query above an effective limit that a ceiling gave stops the route with the HTTP answer.
        Ok(Err(QueriesEnd::Ceiling(e))) => return Err(e),
        Ok(Err(QueriesEnd::Dropped)) => {
            return Err(ApiError::new(Code::ServerStopping, "The server is stopping."));
        }
        // 24.3 rule 12: the deadline ended in the query: the run code `evaluation_timeout`.
        Err(_) => OneAnswer {
            range: None,
            limits: None,
            result: Err(OneFault { code: RunCode::EvaluationTimeout, source_message: None }),
        },
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let facts = Facts {
        query_ref: query.query_ref.clone(),
        source: query.source.as_str().to_owned(),
        at: rfc3339(t),
        duration_ms,
        answer: answer_of,
    };
    // The frame and its JSON are work of the CPU for up to `MAX_RUN_QUERY_ROWS` rows: they run off the async workers.
    let body = tokio::task::spawn_blocking(move || answer(&facts)).await.map_err(|_| ApiError::internal())?;
    Ok(bytes_response(StatusCode::OK, "application/json", Bytes::from(body)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hune_core::frame::{FrameBuilder, FrameStats};
    use std::time::Duration;

    fn frame(rows: usize) -> Frame {
        let mut b = FrameBuilder::new(vec!["n".into()], vec!["UInt32".into()]).unwrap();
        for i in 0..rows {
            let cell = i.to_string();
            b.push_cells([Some(cell.as_str())]).unwrap();
        }
        b.finish("q".into(), FrameStats::default())
    }

    fn ok_answer(frame: Frame) -> OneAnswer {
        OneAnswer { range: Some((1, 2)), limits: Some((100_000, Duration::from_secs(60))), result: Ok(frame) }
    }

    fn facts(answer: OneAnswer) -> Facts {
        Facts {
            query_ref: "A".into(),
            source: "prod".into(),
            at: "2026-12-07T09:14:07.000Z".into(),
            duration_ms: 118,
            answer,
        }
    }

    #[test]
    fn a_result_within_the_bound_has_all_its_rows_and_is_not_truncated() {
        let v: serde_json::Value = serde_json::from_str(&answer(&facts(ok_answer(frame(42))))).unwrap();
        assert_eq!(v["result"], "ok");
        assert_eq!(v["row_count"], 42);
        assert_eq!(v["truncated"], false);
        assert_eq!(v["frame"]["rows"], 42);
        assert_eq!(v["limits"]["max_rows"], 100_000);
        assert_eq!(v["limits"]["max_duration_ms"], 60_000);
        assert_eq!((v["code"].is_null(), v["reason"].is_null(), v["source_message"].is_null()), (true, true, true));
    }

    #[test]
    fn a_result_above_the_bound_keeps_the_first_rows_and_the_count() {
        let v: serde_json::Value =
            serde_json::from_str(&answer(&facts(ok_answer(frame(MAX_RUN_QUERY_ROWS + 5))))).unwrap();
        assert_eq!(v["row_count"], MAX_RUN_QUERY_ROWS + 5);
        assert_eq!(v["truncated"], true);
        assert_eq!(v["frame"]["rows"], MAX_RUN_QUERY_ROWS);
        assert_eq!(v["frame"]["values"][0].as_array().unwrap().len(), MAX_RUN_QUERY_ROWS);
        assert_eq!(v["frame"]["values"][0][0], 0);
    }

    #[test]
    fn a_frame_above_the_bound_in_bytes_loses_its_last_rows_by_halves() {
        let mut b = FrameBuilder::new(vec!["s".into()], vec!["String".into()]).unwrap();
        let cell = "x".repeat(40_000);
        for _ in 0..1_000 {
            b.push_cells([Some(cell.as_str())]).unwrap();
        }
        let frame = b.finish("q".into(), FrameStats::default());
        let (json, kept) = frame_part(&frame);
        assert!(json.len() <= MAX_DRY_RUN_BYTES, "{} bytes", json.len());
        assert!(kept > 0 && kept < MAX_RUN_QUERY_ROWS, "{kept} rows");
        let v: serde_json::Value = serde_json::from_str(&answer(&facts(ok_answer(frame)))).unwrap();
        assert_eq!((v["row_count"].as_u64(), v["truncated"].as_bool()), (Some(1_000), Some(true)));
        assert_eq!(v["frame"]["rows"].as_u64(), Some(kept as u64));
    }

    #[test]
    fn a_fault_has_the_run_code_the_reason_and_the_text_of_the_source() {
        let fault = OneFault { code: RunCode::QueryError, source_message: Some("Unknown expression `x`".into()) };
        let a = OneAnswer { range: Some((1, 2)), limits: Some((10, Duration::from_secs(1))), result: Err(fault) };
        let v: serde_json::Value = serde_json::from_str(&answer(&facts(a))).unwrap();
        assert_eq!(v["result"], "failed");
        assert_eq!(v["code"], "query_error");
        assert_eq!(v["reason"], "Query A failed: query_error");
        assert_eq!(v["source_message"], "Unknown expression `x`");
        assert_eq!(
            (v["row_count"].is_null(), v["frame"].is_null(), v["truncated"].clone()),
            (true, true, false.into())
        );
    }
}

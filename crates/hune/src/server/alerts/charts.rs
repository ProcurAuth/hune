// SPDX-License-Identifier: MIT OR Apache-2.0
//! The chart reads (30.14): the stored values and the spans of one alert, its run log, and the merged chart of the
//! alerts of one folder. Each read takes a permit of `MAX_INFLIGHT_CHART_READS` and examines at most
//! `MAX_VALUE_ROWS_EXAMINED` rows.

use super::common::{self, condition_steps};
use super::gate;
use super::incidents::read_range;
use super::limits::{
    MAX_CHART_POINTS, MAX_GROUP_CHART_ALERTS, MAX_GROUP_CHART_POINTS, MAX_VALUE_ROWS_EXAMINED, MAX_VALUE_SERIES,
    MAX_VALUE_SPANS,
};
use super::visibility::{Oracle, Seen};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::response::{Response, json_response};
use crate::server::state::Services;
use http::StatusCode;
use hune_core::alert::Alert;
use hune_core::alert::state::distance;
use hune_core::document::TextEnum;
use hune_core::ids::is_valid_id;
use hune_core::time::UtcMillis;
use hune_store::AlertEntry;
use hune_store::state::{Buckets, Examined, FirstLevel, Point, SpanRows};
use serde::Serialize;
use serde::ser::SerializeTuple;
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

/// Takes a permit of `MAX_INFLIGHT_CHART_READS`, or gives `503 server_busy` with `Retry-After: 1` (30.21).
fn chart_permit(ctx: &Ctx) -> Result<OwnedSemaphorePermit, ApiError> {
    ctx.state
        .chart_reads
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::new(Code::ServerBusy, "Too many chart reads are in flight."))
}

/// Reads a whole number parameter from 1 to `max`, else `400 bad_request` (30.14).
fn bounded(ctx: &Ctx, name: &str, max: u64) -> Result<u64, ApiError> {
    let bad = || ApiError::bad_request(format!("The query parameter {name} must be a whole number from 1 to {max}."));
    let text = ctx.query.get(name).ok_or_else(bad)?;
    if text.is_empty() || text.starts_with('0') || !text.bytes().all(|b| b.is_ascii_digit()) || text.len() > 12 {
        return Err(bad());
    }
    let n: u64 = text.parse().map_err(|_| bad())?;
    if (1..=max).contains(&n) { Ok(n) } else { Err(bad()) }
}

/// The buckets of 30.14 rule 1: w is the quotient of the range and `max_points`, rounded up.
fn buckets(from: UtcMillis, to: UtcMillis, max_points: u64) -> Buckets {
    let span = to.as_millis() - from.as_millis();
    let points = i64::try_from(max_points).unwrap_or(i64::MAX);
    Buckets { from, to, width_ms: (span + points - 1) / points, max_rows: MAX_VALUE_ROWS_EXAMINED }
}

/// A point of a chart: `[at_ms, value, level]` (30.14).
struct PointOut<'a>(&'a Point);

impl Serialize for PointOut<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(3)?;
        t.serialize_element(&self.0.at.as_millis())?;
        t.serialize_element(&self.0.value)?;
        t.serialize_element(&self.0.level)?;
        t.end()
    }
}

#[derive(Serialize)]
struct Span {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<String>,
    from_ms: i64,
    to_ms: Option<i64>,
}

/// The first level of the Threshold of an alert, for the distance of 24.9 rule 8.
fn first_level(alert: Option<&Alert>) -> Option<FirstLevel> {
    let level = condition_steps(alert?)?.first()?;
    Some(FirstLevel {
        is: level.is.as_str().to_owned(),
        x0: level.values.first().copied().unwrap_or(0.0),
        x1: level.values.get(1).copied().unwrap_or(0.0),
    })
}

/// The spans of one alert in the range (30.14), the newest `from_ms` first, at most `max`, and `true` when more exist.
fn spans(
    rows: &SpanRows,
    from: UtcMillis,
    to: UtcMillis,
    now: UtcMillis,
    disabled_read_only: bool,
    max: usize,
) -> (Vec<Span>, bool) {
    let mut out: Vec<Span> = Vec::new();
    let mut more = rows.incidents.len() > max || rows.silences.len() > max;
    for inc in rows.incidents.iter().take(max) {
        out.push(Span {
            kind: if inc.kind == "error" { "error" } else { "firing" },
            level: Some(inc.level.clone()),
            from_ms: inc.opened_at.as_millis(),
            to_ms: inc.closed_at.map(|t| t.as_millis()),
        });
    }
    for s in rows.silences.iter().take(max) {
        let end = match s.cancelled_at {
            Some(c) if c < s.ends_at => c,
            _ => s.ends_at,
        };
        out.push(Span {
            kind: "silenced",
            level: None,
            from_ms: s.starts_at.as_millis(),
            to_ms: (s.cancelled_at.is_some() || end <= now).then_some(end.as_millis()),
        });
    }
    // `disabled`: from a version `disable` to the next version `enable` (22.15), or over the range for a disabled
    // alert of a read-only store, which has no version (22.11).
    if disabled_read_only {
        out.push(Span { kind: "disabled", level: None, from_ms: from.as_millis(), to_ms: None });
    } else {
        let mut open: Option<UtcMillis> = None;
        for (kind, at) in &rows.toggles {
            match (kind.as_str(), open) {
                ("disable", None) => open = Some(*at),
                ("enable", Some(start)) => {
                    if *at >= from && start < to {
                        out.push(Span {
                            kind: "disabled",
                            level: None,
                            from_ms: start.as_millis(),
                            to_ms: Some(at.as_millis()),
                        });
                    }
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(start) = open
            && start < to
        {
            out.push(Span { kind: "disabled", level: None, from_ms: start.as_millis(), to_ms: None });
        }
    }
    // `no_run`: from `from_ms` to the oldest row of the run log, when it is after `from_ms`; the range with no row.
    match rows.oldest_run {
        None => out.push(Span { kind: "no_run", level: None, from_ms: from.as_millis(), to_ms: None }),
        Some(oldest) if oldest > from => {
            out.push(Span {
                kind: "no_run",
                level: None,
                from_ms: from.as_millis(),
                to_ms: Some(oldest.as_millis().min(to.as_millis())),
            });
        }
        Some(_) => {}
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.from_ms));
    if out.len() > max {
        out.truncate(max);
        more = true;
    }
    (out, more)
}

/// The alert of the path for a read route, with `alert.read` on A(uid) (27.8).
async fn read_alert(ctx: &Ctx, services: &Services) -> Result<Arc<AlertEntry>, ApiError> {
    let entry = common::path_uid(ctx).and_then(|u| common::entry(services, &u));
    let Some(entry) = entry else {
        return Err(gate::unknown(ctx, super::docs::NO_ALERT, gate::Others::None).await);
    };
    gate::read(ctx, entry.folder().as_str(), entry.uid().as_str()).await?;
    Ok(entry)
}

/// True for a disabled alert of a read-only store: one span `disabled` covers the range.
fn disabled_read_only(services: &Services, entry: &AlertEntry) -> bool {
    common::alert_is_read_only(services, entry.uid()) && common::valid_alert(entry).is_some_and(|a| !a.enabled)
}

#[derive(Serialize)]
struct SeriesOut<'a> {
    key: &'a str,
    points: Vec<PointOut<'a>>,
}

#[derive(Serialize)]
struct ValuesAnswer<'a> {
    from_ms: i64,
    to_ms: i64,
    bucket_ms: i64,
    more: usize,
    truncated: bool,
    read_from_ms: Option<i64>,
    series: Vec<SeriesOut<'a>>,
    spans: Vec<Span>,
    spans_truncated: bool,
}

/// `GET /api/alerts/{uid}/values` (30.14).
pub async fn values(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let range = read_range(&ctx, true)?.ok_or_else(ApiError::internal)?;
    let max_points = bounded(&ctx, "max_points", MAX_CHART_POINTS)?;
    let max_series = usize::try_from(bounded(&ctx, "max_series", MAX_VALUE_SERIES)?).unwrap_or(1);
    let services = common::services(&ctx)?;
    let entry = read_alert(&ctx, services).await?;
    let _permit = chart_permit(&ctx)?;
    let api = common::state_api(&ctx)?;
    let b = buckets(range.0, range.1, max_points);
    let uid = entry.uid().as_str();
    let (mut ranks, examined) = common::state_result(&ctx, api.alert_value_ranks(uid, &b).await)?;
    // 30.14 rule 3: the highest level, then the distance of the newest point, the largest first, then the key.
    let first = common::valid_alert(&entry).and_then(condition_steps).and_then(|s| s.first()).cloned();
    let dist = |v: f64| first.as_ref().map_or(0.0, |l| distance(l, v));
    ranks.sort_by(|a, b| {
        b.top
            .cmp(&a.top)
            .then_with(|| dist(b.newest_value).total_cmp(&dist(a.newest_value)))
            .then_with(|| a.key.as_bytes().cmp(b.key.as_bytes()))
    });
    let more = ranks.len().saturating_sub(max_series);
    ranks.truncate(max_series);
    let keys: Vec<String> = ranks.iter().map(|r| r.key.clone()).collect();
    let points = common::state_result(&ctx, api.alert_value_points(uid, &b, &keys).await)?;
    let now = common::now();
    let mut span_rows = common::state_result(
        &ctx,
        api.alert_span_rows(uid, entry.folder().as_str(), range.0, range.1, now, MAX_VALUE_SPANS as i64).await,
    )?;
    common::state_result(&ctx, services.store.complete_span_toggles(&mut span_rows, uid).await)?;
    let (spans, spans_truncated) =
        spans(&span_rows, range.0, range.1, now, disabled_read_only(services, &entry), MAX_VALUE_SPANS);
    let series = keys
        .iter()
        .map(|k| SeriesOut {
            key: k,
            points: points.get(k).map(|p| p.iter().map(PointOut).collect()).unwrap_or_default(),
        })
        .collect();
    let answer = ValuesAnswer {
        from_ms: range.0.as_millis(),
        to_ms: range.1.as_millis(),
        bucket_ms: b.width_ms,
        more,
        truncated: examined.truncated,
        read_from_ms: examined.read_from.map(|t| t.as_millis()),
        series,
        spans,
        spans_truncated,
    };
    Ok(json_response(StatusCode::OK, &answer))
}

#[derive(Serialize)]
struct BucketOut {
    start_ms: i64,
    count: i64,
    first_ms: i64,
    last_ms: i64,
    max_ms: i64,
    median_ms: i64,
    failed: i64,
    failed_code: Option<String>,
    slow: i64,
}

#[derive(Serialize)]
struct RunsAnswer {
    from_ms: i64,
    to_ms: i64,
    bucket_ms: i64,
    slow_ms: i64,
    truncated: bool,
    read_from_ms: Option<i64>,
    buckets: Vec<BucketOut>,
}

/// `GET /api/alerts/{uid}/runs` (30.14).
pub async fn runs(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let range = read_range(&ctx, true)?.ok_or_else(ApiError::internal)?;
    let max_points = bounded(&ctx, "max_points", MAX_CHART_POINTS)?;
    let keys = common::keys(&ctx)?;
    let services = common::services(&ctx)?;
    let entry = read_alert(&ctx, services).await?;
    let _permit = chart_permit(&ctx)?;
    let api = common::state_api(&ctx)?;
    let b = buckets(range.0, range.1, max_points);
    // `slow_ms` is the half of `alerting.max_evaluation_time` (30.14).
    let slow_ms = i32::try_from(crate::alerting::millis(keys.max_evaluation_time) / 2).unwrap_or(i32::MAX);
    let (list, examined): (_, Examined) =
        common::state_result(&ctx, api.alert_run_buckets(entry.uid().as_str(), &b, slow_ms).await)?;
    let buckets = list
        .into_iter()
        .map(|r| BucketOut {
            start_ms: range.0.as_millis() + r.index * b.width_ms,
            count: r.count,
            first_ms: r.first.as_millis(),
            last_ms: r.last.as_millis(),
            max_ms: r.max_ms,
            median_ms: r.median_ms,
            failed: r.failed,
            failed_code: r.failed_code,
            slow: r.slow,
        })
        .collect();
    let answer = RunsAnswer {
        from_ms: range.0.as_millis(),
        to_ms: range.1.as_millis(),
        bucket_ms: b.width_ms,
        slow_ms: i64::from(slow_ms),
        truncated: examined.truncated,
        read_from_ms: examined.read_from.map(|t| t.as_millis()),
        buckets,
    };
    Ok(json_response(StatusCode::OK, &answer))
}

#[derive(Serialize)]
struct FolderAlert<'a> {
    uid: &'a str,
    points: Vec<PointOut<'a>>,
    spans: Vec<Span>,
    spans_truncated: bool,
}

#[derive(Serialize)]
struct FolderAnswer<'a> {
    folder: &'a str,
    from_ms: i64,
    to_ms: i64,
    bucket_ms: i64,
    more: usize,
    truncated: bool,
    read_from_ms: Option<i64>,
    alerts: Vec<FolderAlert<'a>>,
}

/// `GET /api/alert-values` (30.14): the merged chart of the visible alerts of one folder, in the order of 30.4. An
/// unknown folder gives `alerts: []` and no question.
pub async fn folder_values(ctx: Ctx, _req: Request) -> Result<Response, ApiError> {
    let folder = match ctx.query.get("folder") {
        Some(f) if is_valid_id(f) => f.to_owned(),
        _ => return Err(ApiError::bad_request("The query parameter folder must be a folder id.")),
    };
    let range = read_range(&ctx, true)?.ok_or_else(ApiError::internal)?;
    let max_points = bounded(&ctx, "max_points", MAX_GROUP_CHART_POINTS)?;
    let services = common::services(&ctx)?;
    let b = buckets(range.0, range.1, max_points);
    let empty = |more| FolderAnswer {
        folder: &folder,
        from_ms: range.0.as_millis(),
        to_ms: range.1.as_millis(),
        bucket_ms: b.width_ms,
        more,
        truncated: false,
        read_from_ms: None,
        alerts: Vec::new(),
    };
    let folder_id = hune_store::FolderId::parse(&folder).ok();
    if !folder_id.as_ref().is_some_and(|f| common::folder_exists(services, f)) {
        return Ok(json_response(StatusCode::OK, &empty(0)));
    }
    // The display questions of the list for this folder (27.14 table).
    let mut entries: Vec<Arc<AlertEntry>> =
        services.catalog.alerts().into_iter().filter(|e| e.folder().as_str() == folder).collect();
    entries.sort_by(|a, b| {
        let key = |e: &AlertEntry| {
            crate::server::handlers::paging::DashboardKey::new(
                e.folder().as_str(),
                &common::valid_alert(e).map_or_else(|| e.uid().as_str().to_owned(), |a| a.title.clone()),
                e.uid().as_str(),
            )
        };
        key(a).cmp(&key(b))
    });
    let uids: Vec<&str> = entries.iter().map(|e| e.uid().as_str()).collect();
    let mut oracle = Oracle::new(&ctx, services, &uids).await?;
    let mut visible: Vec<Arc<AlertEntry>> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if oracle.seen(uids[i], &uids[i + 1..]).await? == Seen::Yes {
            visible.push(Arc::clone(e));
        }
    }
    let _permit = chart_permit(&ctx)?;
    let more = visible.len().saturating_sub(MAX_GROUP_CHART_ALERTS);
    visible.truncate(MAX_GROUP_CHART_ALERTS);
    if visible.is_empty() {
        return Ok(json_response(StatusCode::OK, &empty(more)));
    }
    let api = common::state_api(&ctx)?;
    let inputs: Vec<(String, Option<FirstLevel>)> =
        visible.iter().map(|e| (e.uid().as_str().to_owned(), first_level(common::valid_alert(e)))).collect();
    let (points, examined) = common::state_result(&ctx, api.alert_folder_points(&inputs, &b).await)?;
    let now = common::now();
    let mut alerts = Vec::with_capacity(visible.len());
    for e in &visible {
        let mut rows = common::state_result(
            &ctx,
            api.alert_span_rows(e.uid().as_str(), &folder, range.0, range.1, now, MAX_GROUP_CHART_POINTS as i64).await,
        )?;
        common::state_result(&ctx, services.store.complete_span_toggles(&mut rows, e.uid().as_str()).await)?;
        let max = usize::try_from(MAX_GROUP_CHART_POINTS).unwrap_or(1_000);
        let (spans, spans_truncated) = spans(&rows, range.0, range.1, now, disabled_read_only(services, e), max);
        alerts.push((e.uid().as_str().to_owned(), spans, spans_truncated));
    }
    let answer = FolderAnswer {
        folder: &folder,
        from_ms: range.0.as_millis(),
        to_ms: range.1.as_millis(),
        bucket_ms: b.width_ms,
        more,
        truncated: examined.truncated,
        read_from_ms: examined.read_from.map(|t| t.as_millis()),
        alerts: alerts
            .iter()
            .map(|(uid, spans, spans_truncated)| FolderAlert {
                uid,
                points: points.get(uid).map(|p| p.iter().map(PointOut).collect()).unwrap_or_default(),
                spans: spans
                    .iter()
                    .map(|s| Span { kind: s.kind, level: s.level.clone(), from_ms: s.from_ms, to_ms: s.to_ms })
                    .collect(),
                spans_truncated: *spans_truncated,
            })
            .collect(),
    };
    Ok(json_response(StatusCode::OK, &answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_of_a_bucket_is_rounded_up() {
        let b = buckets(UtcMillis::from_millis(0), UtcMillis::from_millis(1_000), 3);
        assert_eq!(b.width_ms, 334);
        let b = buckets(UtcMillis::from_millis(1_796_040_000_000), UtcMillis::from_millis(1_796_126_400_000), 1_000);
        assert_eq!(b.width_ms, 86_400);
    }

    #[test]
    fn a_point_is_a_triple() {
        let p = Point { at: UtcMillis::from_millis(5), value: 9.8, level: Some("critical".into()) };
        assert_eq!(serde_json::to_string(&PointOut(&p)).unwrap(), "[5,9.8,\"critical\"]");
        let p = Point { at: UtcMillis::from_millis(5), value: 1.0, level: None };
        assert_eq!(serde_json::to_string(&PointOut(&p)).unwrap(), "[5,1.0,null]");
    }
}

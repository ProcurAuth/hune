// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks of a draft or of a written document in `spawn_blocking` (22.4, 30.7 steps 3 to 5, 30.20 rule 3), and the
//! check after the validation that each source and each channel of the valid document is in the questions (27.9).

use super::common;
use super::prepass::{Named, Pair, pairs_of, write_channels};
use crate::config::LogLevel;
use crate::server::ctx::{BodyPlace, Ctx};
use crate::server::error::ApiError;
use crate::server::handlers::support::{check_permit, run_check};
use hune_core::alert::{ValidatedAlert, class_c_query, class_s_query, class_s_write, finish_write};
use hune_core::document::QueryData;
use hune_core::error::ValidationError;
use hune_core::ids::Uid;
use serde_json::Value;
use std::sync::Arc;

/// The result of the checks of a written document.
pub enum Checked {
    /// The document passed the steps 2 to 9 of 22.4.
    Valid(Box<ValidatedAlert>),
    /// A fault of the steps 2 to 9: `422 invalid_document`.
    Invalid(Vec<ValidationError>),
    /// The valid document names a source, a channel or a new destination that the decision did not ask (27.9): a fault
    /// of Hune.
    Gap { uid: String, sources: Vec<String>, channels: Vec<String>, writes: Vec<String> },
}

/// What the check after the validation compares (27.9): the questions of the decision, or nothing in the mode `open`.
#[derive(Clone)]
pub enum Asked {
    /// The mode `open`: no pre-pass and no question, so no check.
    Open,
    /// The ids that the decision asked. `channels` is false for a dry run, which asks no `channel.notify` and no
    /// `alert.channel.write`. `writes` are the channels of the question 4 (27.7), and `stored` are the destinations
    /// of the stored version that the question 4 compared with (empty for a create).
    Named { named: Named, channels: bool, writes: Vec<String>, stored: Vec<Pair> },
}

/// The gap between the valid alert and the questions: the sources, the channels and the channels with a new
/// destination that the configuration declares and that the decision did not ask. An id that the configuration does not declare never goes to the PDP (27.9), and
/// it cannot run: the class C checks that follow refuse it with `bad_reference` (22.5). So it is no gap.
fn gap(
    alert: &hune_core::alert::Alert,
    asked: &Asked,
    declared_sources: &[&str],
    declared_channels: &[&str],
) -> Option<(Vec<String>, Vec<String>, Vec<String>)> {
    let Asked::Named { named, channels, writes, stored } = asked else { return None };
    let missing =
        |id: &str, declared: &[&str], asked: &[String]| declared.contains(&id) && !asked.iter().any(|n| n == id);
    let sources: Vec<String> = alert
        .sources()
        .into_iter()
        .filter(|s| missing(s, declared_sources, &named.sources))
        .map(str::to_owned)
        .collect();
    let missing_channels: Vec<String> = if *channels {
        alert.channels().filter(|c| missing(c, declared_channels, &named.channels)).map(str::to_owned).collect()
    } else {
        Vec::new()
    };
    // 27.9: each declared channel with a destination that the stored version does not hold has the question 4.
    let mut missing_writes: Vec<String> = Vec::new();
    if *channels {
        for (channel, _) in pairs_of(alert).iter().filter(|p| !stored.contains(p)) {
            if declared_channels.contains(&channel.as_str())
                && !writes.contains(channel)
                && !missing_writes.contains(channel)
            {
                missing_writes.push(channel.clone());
            }
        }
    }
    (!sources.is_empty() || !missing_channels.is_empty() || !missing_writes.is_empty()).then_some((
        sources,
        missing_channels,
        missing_writes,
    ))
}

/// Runs the steps 2 to 6 of 22.4, the check of the questions (22.4 rule 5), then the steps 7 to 9, in
/// `spawn_blocking` with a permit of `MAX_INFLIGHT_VALIDATIONS` (6.27, 30.20 rule 3). With `detach`, the work is a
/// task of its own that keeps the place of the body until it ends, as a create and a save of a dashboard do.
pub async fn check_write(
    ctx: &Ctx,
    place: Option<BodyPlace>,
    bytes: Vec<u8>,
    expected: Option<Uid>,
    asked: Asked,
    detach: bool,
) -> Result<Checked, ApiError> {
    let state = Arc::clone(&ctx.state);
    let subject = ctx.subject.clone();
    let job = async move {
        let permit = check_permit(&state, &subject).await?;
        let st = Arc::clone(&state);
        run_check(&state, permit, place, move || {
            let alert = match class_s_write(&bytes, expected.as_ref()) {
                Ok(a) => a,
                Err(errors) => return Checked::Invalid(errors),
            };
            let crate::config::AlertingConfig::Enabled(keys) = &st.config.alerting else {
                return Checked::Invalid(Vec::new());
            };
            let declared_sources: Vec<&str> =
                crate::server::source_blocks::blocks(&st.config).iter().map(|b| b.id).collect();
            if let Some((sources, channels, writes)) =
                gap(&alert, &asked, &declared_sources, &common::channel_names(keys))
            {
                return Checked::Gap { uid: alert.uid.as_str().to_owned(), sources, channels, writes };
            }
            let config = crate::alerting::ConfigChecks::new(&st.config, keys);
            match finish_write(alert, &config) {
                Ok(v) => Checked::Valid(Box::new(v)),
                Err(errors) => Checked::Invalid(errors),
            }
        })
        .await
    };
    if detach { tokio::spawn(job).await.map_err(|_| ApiError::internal())? } else { job.await }
}

/// The answer of a check: the valid alert, `422 invalid_document`, or `500 internal_error` with the log line
/// `access.prepass_mismatch` for a gap of 27.9. Hune then writes nothing and runs no query.
pub fn valid_or_error(ctx: &Ctx, checked: Checked) -> Result<ValidatedAlert, ApiError> {
    match checked {
        Checked::Valid(v) => Ok(*v),
        Checked::Invalid(errors) if errors.is_empty() => Err(ApiError::internal()),
        Checked::Invalid(errors) => Err(ApiError::invalid_document(&errors)),
        Checked::Gap { uid, sources, channels, writes } => {
            ctx.state
                .logger
                .event(LogLevel::Error, "access.prepass_mismatch")
                .request_id(&ctx.request_id)
                .field("route", ctx.route.label)
                .field("uid", uid.as_str())
                .field("missing", Value::from(sources))
                .field("channels", Value::from(channels))
                .field("writes", Value::from(writes))
                .emit();
            Err(ApiError::internal())
        }
    }
}

/// The result of the checks of the one query of the route "run query" (30.12a).
pub enum QueryChecked {
    /// The query passed the member checks of 23.3 and K1 to K3 of 23.22.
    Valid(Box<QueryData>),
    /// A fault of these checks: `422 invalid_document`.
    Invalid(Vec<ValidationError>),
    /// The valid query names a source that the decision did not ask (27.9): a fault of Hune.
    Gap { source: String },
}

/// Runs the class S checks of the query, the check of the questions (27.9), then K1 to K3, in `spawn_blocking` with a
/// permit of `MAX_INFLIGHT_VALIDATIONS` (6.27, 30.20 rule 3). It is [`check_write`] for one query: the same permit, the
/// same place of the body and the same order of the checks.
pub async fn check_query(
    ctx: &Ctx,
    place: Option<BodyPlace>,
    bytes: Vec<u8>,
    asked: Asked,
) -> Result<QueryChecked, ApiError> {
    let state = Arc::clone(&ctx.state);
    let permit = check_permit(&state, &ctx.subject).await?;
    let st = Arc::clone(&state);
    run_check(&state, permit, place, move || {
        let query = match class_s_query(&bytes) {
            Ok(q) => q,
            Err(errors) => return QueryChecked::Invalid(errors),
        };
        let crate::config::AlertingConfig::Enabled(keys) = &st.config.alerting else {
            return QueryChecked::Invalid(Vec::new());
        };
        if let Asked::Named { named, .. } = &asked {
            let id = query.source.as_str();
            let declared = crate::server::source_blocks::blocks(&st.config).iter().any(|b| b.id == id);
            if declared && !named.sources.iter().any(|n| n == id) {
                return QueryChecked::Gap { source: id.to_owned() };
            }
        }
        let config = crate::alerting::ConfigChecks::new(&st.config, keys);
        let errors = class_c_query(&query, &config);
        if errors.is_empty() { QueryChecked::Valid(Box::new(query)) } else { QueryChecked::Invalid(errors) }
    })
    .await
}

/// The answer of [`check_query`]: the valid query, `422 invalid_document`, or `500 internal_error` with the log line
/// `access.prepass_mismatch` for a gap of 27.9. Hune then runs no query.
pub fn valid_query_or_error(ctx: &Ctx, checked: QueryChecked) -> Result<QueryData, ApiError> {
    match checked {
        QueryChecked::Valid(q) => Ok(*q),
        QueryChecked::Invalid(errors) if errors.is_empty() => Err(ApiError::internal()),
        QueryChecked::Invalid(errors) => Err(ApiError::invalid_document(&errors)),
        QueryChecked::Gap { source } => {
            ctx.state
                .logger
                .event(LogLevel::Error, "access.prepass_mismatch")
                .request_id(&ctx.request_id)
                .field("route", ctx.route.label)
                .field("uid", "")
                .field("missing", Value::from(vec![source]))
                .field("channels", Value::from(Vec::<String>::new()))
                .emit();
            Err(ApiError::internal())
        }
    }
}

/// The pre-pass of 27.9 in the mode `authzen`, and nothing in the mode `open` (27.9: "In the mode `open`, Hune runs
/// no pre-pass and asks nothing").
pub fn prepass(ctx: &Ctx, document: &[u8], keys: &crate::config::AlertingEnabled) -> Named {
    if ctx.state.access.is_none() {
        return Named::default();
    }
    super::prepass::prepass(document, &common::source_ids(ctx), &common::channel_names(keys))
}

/// The pre-pass of the one query of the route "run query" (30.12a), in the mode `authzen`: the declared source that the
/// text of the query names. It gives nothing in the mode `open`.
pub fn prepass_query(ctx: &Ctx, query: &[u8]) -> Named {
    if ctx.state.access.is_none() {
        return Named::default();
    }
    Named {
        sources: super::prepass::prepass_query(query, &common::source_ids(ctx)),
        channels: Vec::new(),
        pairs: Vec::new(),
    }
}

/// The value of [`Asked`] for a create, a save (with channels) or a dry run (without). `stored` are the destinations of
/// the stored version of the alert, empty for a create and for a stored version that is not valid (27.7).
pub fn asked(ctx: &Ctx, named: &Named, channels: bool, stored: &[Pair]) -> Asked {
    if ctx.state.access.is_none() {
        return Asked::Open;
    }
    let writes = write_channels(&named.pairs, stored);
    Asked::Named { named: named.clone(), channels, writes, stored: stored.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(sources: &[&str], channels: &[&str]) -> hune_core::alert::Alert {
        let queries: Vec<String> = sources
            .iter()
            .enumerate()
            .map(|(i, s)| {
                format!(
                    r#"{{"ref": "{}", "source": "{s}", "format": "table", "sql": ["SELECT 1 AS v"], "time_from": "now-5m", "min_interval": null, "max_data_points": 1}}"#,
                    ["A", "B", "C"][i]
                )
            })
            .collect();
        let text = format!(
            r#"{{"format_version": 1, "uid": "t", "title": "T", "enabled": true, "unit": "none", "every": "1m",
 "queries": [{}], "expressions": [{{"ref": "M", "kind": "math", "expression": "{}"}}, {{"ref": "Z", "kind": "threshold", "input": "M",
   "steps": [{{"severity": "critical", "is": "above", "values": [1]}}]}}],
 "condition": "Z", "fire_after": null, "keep_firing_for": null, "if_no_data": "error", "if_error": "error",
 "notify": [{{"after": "0m", "channels": [{}]}}]}}"#,
            queries.join(","),
            ["$A", "$A + $B"][sources.len() - 1],
            channels.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(",")
        );
        class_s_write(text.as_bytes(), None).expect("valid")
    }

    const SOURCES: &[&str] = &["prod", "logs"];
    const CHANNELS: &[&str] = &["ops", "mail"];

    #[test]
    fn the_check_after_the_validation_finds_each_gap() {
        let a = alert(&["prod", "logs"], &["ops", "mail"]);
        let full = Named {
            sources: vec!["prod".into(), "logs".into()],
            channels: vec!["ops".into(), "mail".into()],
            pairs: Vec::new(),
        };
        let asked = |named: &Named, channels: bool| Asked::Named {
            named: named.clone(),
            channels,
            writes: Vec::new(),
            stored: Vec::new(),
        };
        assert!(gap(&a, &asked(&full, true), SOURCES, CHANNELS).is_none());
        assert!(gap(&a, &Asked::Open, SOURCES, CHANNELS).is_none());
        let short = Named { sources: vec!["prod".into()], channels: vec!["ops".into()], pairs: Vec::new() };
        let (s, c, w) = gap(&a, &asked(&short, true), SOURCES, CHANNELS).unwrap();
        assert_eq!((s, c, w), (vec!["logs".to_owned()], vec!["mail".to_owned()], Vec::new()));
        // A dry run asks no channel, so only the sources count (27.9).
        let (s, c, _) = gap(&a, &asked(&short, false), SOURCES, CHANNELS).unwrap();
        assert_eq!((s, c), (vec!["logs".to_owned()], Vec::<String>::new()));
        let no_channel = Named { sources: full.sources, channels: Vec::new(), pairs: Vec::new() };
        assert!(gap(&a, &asked(&no_channel, false), SOURCES, CHANNELS).is_none());
        // SEC-A F3: an id that the configuration does not declare is not asked (27.9) and is no gap: the class C
        // checks give `bad_reference` for it (22.5).
        assert!(gap(&a, &asked(&short, true), &["prod"], &["ops"]).is_none());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The parts that the alert routes share: the keys of the module, the services, the pool of the state database, the
//! store of an alert and the texts of the document members of a list item.

use crate::alerting::ConfigChecks;
use crate::config::{AlertingConfig, AlertingEnabled};
use crate::server::ctx::Ctx;
use crate::server::error::{ApiError, Code};
use crate::server::state::Services;
use hune_core::alert::{Alert, ExpressionBody, Level};
use hune_core::document::TextEnum;
use hune_core::ids::Uid;
use hune_core::time::UtcMillis;
use hune_store::{AlertEntry, CatalogEntry, DocKey, FolderId, PgStore, StoreError};
use serde::Serialize;

/// The keys of the block `alerting`. The pipeline answers `404 alerting_disabled` before each route of 30.3 with the
/// module off, so a handler always finds the keys.
pub fn keys(ctx: &Ctx) -> Result<&AlertingEnabled, ApiError> {
    match &ctx.state.config.alerting {
        AlertingConfig::Enabled(a) => Ok(a),
        AlertingConfig::Disabled => Err(ApiError::internal()),
    }
}

/// The services of the stores, or `503 storage_unavailable` before they exist.
pub fn services(ctx: &Ctx) -> Result<&Services, ApiError> {
    crate::server::handlers::support::services(ctx)
}

/// The time now, cut to the millisecond.
pub fn now() -> UtcMillis {
    crate::server::handlers::support::now()
}

/// `503 alerting_unavailable`: the state tables cannot do the read or the write now (30.19).
pub fn unavailable() -> ApiError {
    ApiError::new(Code::AlertingUnavailable, "The state of the alerts cannot be read or written now.")
}

/// The pool of the state database (30.1 rule 6), or `503 alerting_unavailable` while no pool is open.
pub fn state_pool(ctx: &Ctx) -> Result<&PgStore, ApiError> {
    ctx.state.state_pool().ok_or_else(unavailable)
}

/// Maps the result of a read or a write of the state: a failure is `503 alerting_unavailable`, and its cause goes to
/// the log only. Each result updates the member `since` of `state_unavailable` (30.4).
pub fn state_result<T>(ctx: &Ctx, result: Result<T, StoreError>) -> Result<T, ApiError> {
    ctx.state.note_state_read(result.is_ok(), now());
    result.map_err(|e| {
        ctx.state
            .logger
            .event(crate::config::LogLevel::Warn, "alerting.state_read_failed")
            .request_id(&ctx.request_id)
            .field("route", ctx.route.label)
            .field("error", e.to_string())
            .emit();
        unavailable()
    })
}

/// The view of the configuration for the class C checks (22.5).
pub fn config_checks<'a>(ctx: &'a Ctx, keys: &AlertingEnabled) -> ConfigChecks<'a> {
    ConfigChecks::new(&ctx.state.config, keys)
}

/// The ids of the source blocks of the configuration (27.9).
pub fn source_ids(ctx: &Ctx) -> Vec<&str> {
    crate::server::source_blocks::blocks(&ctx.state.config).iter().map(|b| b.id).collect()
}

/// The names of the `channel` blocks of the configuration (27.9).
pub fn channel_names(keys: &AlertingEnabled) -> Vec<&str> {
    keys.channels.iter().map(|c| c.name.as_str()).collect()
}

/// The store of an alert of the catalog (30.4): its id, and `true` when it is read-only (27.18).
pub fn store_facts(services: &Services, uid: &Uid) -> (String, bool) {
    match services.store.store_of_uid(&DocKey::alert(uid.clone())) {
        Some(info) => (info.id.clone(), !info.primary),
        None => (services.store.primary_id().unwrap_or_default().to_owned(), services.store.primary_id().is_none()),
    }
}

/// True when the alert is in a read-only store (27.18). With no primary store, each store is read-only.
pub fn alert_is_read_only(services: &Services, uid: &Uid) -> bool {
    services.store.uid_is_read_only(&DocKey::alert(uid.clone()))
}

/// True when a folder of the catalog is in a read-only store, or when no store is the primary store (27.18 rule 9).
pub fn folder_is_read_only(services: &Services, folder: &FolderId) -> bool {
    services.store.folder_is_read_only(folder)
}

/// True when the catalog holds the folder. The root is never a folder of an alert (22.17).
pub fn folder_exists(services: &Services, folder: &FolderId) -> bool {
    !folder.is_root() && services.catalog.folders().iter().any(|f| &f.id == folder)
}

/// The alert of a path parameter, or the text when it is not a uid: a text that is not a uid names no alert (27.13).
pub fn path_uid(ctx: &Ctx) -> Option<Uid> {
    Uid::parse(ctx.params.get("uid").unwrap_or("")).ok()
}

/// The alert entry of the catalog for a uid.
pub fn entry(services: &Services, uid: &Uid) -> Option<std::sync::Arc<AlertEntry>> {
    services.catalog.alert(uid)
}

/// The typed alert of a valid entry.
pub fn valid_alert(entry: &AlertEntry) -> Option<&Alert> {
    match entry {
        CatalogEntry::Valid { doc, .. } => Some(doc.alert()),
        CatalogEntry::Invalid { .. } => None,
    }
}

/// The levels of the Threshold that `condition` names (23.19).
pub fn condition_steps(alert: &Alert) -> Option<&[Level]> {
    match &alert.condition_expression()?.body {
        ExpressionBody::Threshold { steps, .. } => Some(steps),
        _ => None,
    }
}

/// One level of the member `steps` of a list item (30.4).
#[derive(Debug, Serialize)]
pub struct StepText {
    severity: &'static str,
    is: &'static str,
    values: Vec<f64>,
}

/// One escalation step of the member `notify` of a list item (30.4).
#[derive(Debug, Serialize)]
pub struct NotifyText {
    after: String,
    channels: Vec<String>,
}

/// The member `steps` of a list item: the levels of the condition (30.4).
pub fn steps_text(alert: &Alert) -> Vec<StepText> {
    condition_steps(alert)
        .unwrap_or(&[])
        .iter()
        .map(|l| StepText { severity: l.severity.as_str(), is: l.is.as_str(), values: l.values.clone() })
        .collect()
}

/// The member `notify` of a list item (30.4).
pub fn notify_text(alert: &Alert) -> Vec<NotifyText> {
    alert
        .notify
        .iter()
        .map(|s| NotifyText { after: s.after.text().to_owned(), channels: s.channels.clone() })
        .collect()
}

/// The names of `notify` that no `channel` block holds, in the order of `notify` (30.4).
pub fn unknown_channels(alert: &Alert, keys: &AlertingEnabled) -> Vec<String> {
    alert.channels().filter(|c| !keys.channels.iter().any(|k| k.name == *c)).map(str::to_owned).collect()
}

/// Cuts the final line end of canonical bytes, so that they embed in a JSON answer.
pub fn trim_end(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    &bytes[..end]
}

/// A JSON text of a string.
pub fn quoted(s: &str) -> String {
    serde_json::Value::String(s.to_owned()).to_string()
}

/// The RFC 3339 text of a time (30.1 rule 3).
pub fn rfc3339(t: UtcMillis) -> String {
    t.to_rfc3339()
}

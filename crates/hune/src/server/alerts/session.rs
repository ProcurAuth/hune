// SPDX-License-Identifier: MIT OR Apache-2.0
//! The member `alerting` of `GET /api/session` (30.18). The values are public: the page checks a draft and a silence
//! with them before it sends a request, and the server never trusts the page. The member names no channel, no source
//! and no `alerting.public_url`.

use crate::config::AlertingConfig;
use hune_core::limits::{
    MAX_ALERT_BYTES, MAX_ALERT_EXPRESSIONS, MAX_ALERT_LEVELS, MAX_ALERT_QUERIES, MAX_DEST_LABEL_CHARS, MAX_ERRORS,
    MAX_FOLDER_ID_CHARS, MAX_MATH_BYTES, MAX_MATH_DEPTH, MAX_MATH_TOKENS, MAX_NOTIFY_STEPS, MAX_SERIES_LINE_CHARS,
    MAX_SQL_BYTES, MAX_STEP_CHANNELS, MAX_TEMPLATE_CHARS, MAX_WARNINGS,
};
use serde::Serialize;

/// The longest note of a silence, in characters (30.16).
pub const MAX_NOTE_CHARS: usize = 500;

/// The parse limits of 23.23 and 22.22, and the other text limits of 30.18.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ParseLimits {
    queries: usize,
    expressions: usize,
    math_bytes: usize,
    math_tokens: usize,
    math_depth: usize,
    threshold_steps: usize,
    notify_steps: usize,
    step_channels: usize,
    alert_bytes: usize,
    sql_bytes: usize,
    title_chars: usize,
    message_chars: usize,
    series_line_chars: usize,
    label_chars: usize,
    folder_id_chars: usize,
    series_key_bytes: usize,
    note_chars: usize,
    errors: usize,
    warnings: usize,
}

/// The values of an enabled module (30.18), in the order of the member table.
#[derive(Debug, Serialize)]
pub struct EnabledMember {
    enabled: bool,
    min_interval_ms: u64,
    max_evaluation_time_ms: u64,
    group_window_ms: u64,
    repeat_interval_ms: u64,
    max_silence_ms: u64,
    quick_silence_ms: u64,
    max_series: u32,
    value_retention_ms: u64,
    incident_retention_ms: u64,
    transition_retention_ms: u64,
    parse_limits: ParseLimits,
}

/// The member: `{"enabled": false}` with no other member, or the values of an enabled module.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum SessionAlerting {
    /// `alerting.enabled = false`.
    Off {
        /// Always `false`.
        enabled: bool,
    },
    /// `alerting.enabled = true`.
    On(Box<EnabledMember>),
}

/// The parse limits of this binary.
pub fn parse_limits() -> ParseLimits {
    ParseLimits {
        queries: MAX_ALERT_QUERIES,
        expressions: MAX_ALERT_EXPRESSIONS,
        math_bytes: MAX_MATH_BYTES,
        math_tokens: MAX_MATH_TOKENS,
        math_depth: MAX_MATH_DEPTH,
        threshold_steps: MAX_ALERT_LEVELS,
        notify_steps: MAX_NOTIFY_STEPS,
        step_channels: MAX_STEP_CHANNELS,
        alert_bytes: MAX_ALERT_BYTES,
        sql_bytes: MAX_SQL_BYTES,
        title_chars: hune_core::alert::MAX_ALERT_TITLE_CHARS,
        message_chars: MAX_TEMPLATE_CHARS,
        series_line_chars: MAX_SERIES_LINE_CHARS,
        label_chars: MAX_DEST_LABEL_CHARS,
        folder_id_chars: MAX_FOLDER_ID_CHARS,
        series_key_bytes: hune_core::alert::expr::threshold::MAX_SERIES_KEY_BYTES,
        note_chars: MAX_NOTE_CHARS,
        errors: MAX_ERRORS,
        warnings: MAX_WARNINGS,
    }
}

/// The member `alerting` of the session for the configuration.
pub fn member(config: &AlertingConfig) -> SessionAlerting {
    let AlertingConfig::Enabled(a) = config else { return SessionAlerting::Off { enabled: false } };
    let ms = crate::alerting::millis;
    SessionAlerting::On(Box::new(EnabledMember {
        enabled: true,
        min_interval_ms: ms(a.min_interval),
        max_evaluation_time_ms: ms(a.max_evaluation_time),
        group_window_ms: ms(a.group_window),
        repeat_interval_ms: ms(a.repeat_interval),
        max_silence_ms: ms(a.max_silence),
        quick_silence_ms: ms(a.quick_silence),
        max_series: a.max_series,
        value_retention_ms: ms(a.value_retention),
        incident_retention_ms: ms(a.incident_retention),
        transition_retention_ms: ms(a.transition_retention),
        parse_limits: parse_limits(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AL-A19, AL-A33: `parse_limits` against the text of 30.18, 23.23 and 22.22.
    #[test]
    fn the_parse_limits_are_the_values_of_30_18() {
        let value = serde_json::to_value(parse_limits()).unwrap();
        let expected = serde_json::json!({ "queries": 8, "expressions": 16, "math_bytes": 1024, "math_tokens": 256,
            "math_depth": 32, "threshold_steps": 4, "notify_steps": 4, "step_channels": 8, "alert_bytes": 1048576,
            "sql_bytes": 262144, "title_chars": 128, "message_chars": 500, "series_line_chars": 200,
            "label_chars": 100, "folder_id_chars": 40, "series_key_bytes": 512, "note_chars": 500, "errors": 200,
            "warnings": 200 });
        assert_eq!(value, expected);
        // The member order is the order of the example of 30.18.
        let text = serde_json::to_string(&parse_limits()).unwrap();
        let spec = include_str!("../../../../../docs/09-alerting.md");
        let example = "\"parse_limits\": { \"queries\": 8, \"expressions\": 16, \"math_bytes\": 1024, \"math_tokens\": 256, \"math_depth\": 32, \"threshold_steps\": 4,";
        assert!(spec.contains(example));
        assert!(text.starts_with("{\"queries\":8,\"expressions\":16,\"math_bytes\":1024"));
    }

    #[test]
    fn the_member_with_the_module_off_has_one_member() {
        let v = serde_json::to_value(member(&AlertingConfig::Disabled)).unwrap();
        assert_eq!(v, serde_json::json!({"enabled": false}));
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alert module of Part 9: the alert document of the alert formats 1 and 2 (sections 22 and 23).
//!
//! - [`document`]: the typed alert, the canonical writer and the etag (22.1, 22.2, 22.7).
//! - [`template`]: the template of `message` and `series_line`, and the worst case of its length (22.2, 28.3).
//! - [`folder`]: the id of a folder from a name (22.17).
//! - [`validate`]: the checks at save of 22.4, the classes S and C (22.5) and the reader chain (22.8).
//! - [`math`]: the text of a Math expression: its limits, its lexer and its parser (23.16).
//! - [`expr`]: the evaluation of the expressions and the class of a run (23.13 to 23.23, 24.5).
//! - [`message`]: the message texts of the channels and the delivery text of a row (28.3 to 28.10).
//! - [`state`]: the state machine of the series, the incidents and the outbox (24.7 to 24.10, 25.2 to 25.16).

pub mod document;
pub mod expr;
pub mod folder;
pub mod frame;
pub mod math;
pub mod message;
pub mod state;
pub mod template;
pub mod validate;

pub use document::{
    ALERT_FORMAT_1, ALERT_FORMAT_VERSION, Alert, CanonicalAlert, Destination, DurationText, Expression, ExpressionBody,
    ExpressionKind, FailureOption, Level, LevelIs, NotifyItem, NotifyStep, ReduceFunction, ReduceMode, Severity,
    StoredAlert,
};
pub use validate::{
    AlertConfig, ChannelFacts, ChannelRole, MAX_ALERT_TITLE_CHARS, ROUTE_WORDS, SourceChecks, ValidatedAlert,
    check_class_c, class_c_query, class_s_query, class_s_write, create_uid_fault, finish_write, folder_gone,
    instant_faults, read_stored_alert, validate_alert, with_enabled,
};

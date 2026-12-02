// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save for a Redis source (7.89, items RQ1 to RQ8) and the warnings 1 to 3.
//!
//! The function [`save_checks`] gives data. The caller makes the items of `invalid_document` from it with
//! [`crate::sql::SaveFault::to_validation_error`]. The pointer of an item names the SQL line (7.81). The
//! message gives the JSON pointer inside the query text and the column in the line. The caller runs the
//! item 9 of 7.18 (an unknown source id) with `crate::sql::check_source`. The warning 3 of 7.89 (a
//! placeholder in a display text) is a check of the page texts, not of the query.
//!
//! A literal key gets RQ8 here, with the lists of the source of this moment. A key with a placeholder gets
//! RQ8 at run time only, when its value is known (7.89).

use crate::error::ErrorCode;
use crate::limits::{MAX_ERRORS, MAX_WARNINGS};
use crate::mongo::expand::join_lines;
use crate::mongo::grammar::{DefNames, WarnKind, Warning as GrammarWarning};
use crate::redis::grammar::{Check, Fault, Phase, check_top_limited};
use crate::redis::json::{JsonErrorKind, locate, parse_text, pointer};
use crate::redis::pattern::KeyLists;
use crate::report::{SaveReport, Warning};
use crate::sql::lexer::{Position, PositionCursor};
use crate::sql::values::VariableDef;
use crate::sql::{SaveFault, SqlUse};

/// The input of [`save_checks`]: the variables of the document, and the lists of the source.
#[derive(Debug, Clone, Copy)]
pub struct SaveContext<'a> {
    /// All variables of the document.
    pub variables: &'a [VariableDef],
    /// The lists `keys` and `redact` of the source, with the configuration of this moment (7.83).
    pub lists: &'a KeyLists,
    /// A panel, a `query` variable or an annotation. No check of 7.89 depends on it: the language has no
    /// interval macro. The field keeps the shape of the context of the other kinds.
    pub usage: SqlUse,
}

/// One warning of 7.89. A warning never stops a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisSaveWarning {
    /// The kind: warning 1, 2 or 3.
    pub kind: WarnKind,
    /// The index of the SQL line, from 0.
    pub line_index: usize,
    /// The column in the line, in characters, from 1.
    pub column: usize,
    /// The English message, without the column.
    pub message: String,
}

impl RedisSaveWarning {
    /// Gives the pointer and the message of the member `warnings` (6.13).
    pub fn to_pointer_message(&self, sql_pointer: &str) -> (String, String) {
        (format!("{sql_pointer}/{}", self.line_index), format!("column {}: {}", self.column, self.message))
    }
}

/// The result of [`save_checks`]. Each list holds at most `MAX_ERRORS` minus 1 or `MAX_WARNINGS` minus 1 items
/// (4.35).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RedisSaveResult {
    /// The faults, in the order of their position in the text.
    pub faults: Vec<SaveFault>,
    /// The warnings, in the order of their position in the text.
    pub warnings: Vec<RedisSaveWarning>,
    /// True when the text has more faults than the list holds.
    pub more_faults: bool,
    /// True when the text has more warnings than the list holds.
    pub more_warnings: bool,
}

/// Runs the checks RQ1 to RQ8 and the warnings 1 to 3 of 7.89 on the SQL lines of a panel or a variable.
///
/// A fault of the profile of 7.81 (RQ1) stops the text, so it is the only fault. Else the checks of the
/// grammar (RQ2 to RQ8) run together.
pub fn save_checks<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>) -> RedisSaveResult {
    save_checks_text(&join_lines(lines), ctx)
}

/// Runs [`save_checks`] on the joined text.
pub fn save_checks_text(text: &str, ctx: &SaveContext<'_>) -> RedisSaveResult {
    check_bounded(text, ctx, MAX_ERRORS - 1, MAX_WARNINGS - 1)
}

/// Runs [`save_checks`] and puts the items into the lists of `report` (6.13, 7.89). `sql_pointer` is the
/// pointer of the member `sql`.
///
/// The walk keeps only the items that the lists can take, the first ones of the walk. When the text has more
/// items than the room of a list, the list stops with its last item.
pub fn save_checks_into<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>, sql_pointer: &str, report: &mut SaveReport) {
    let result = check_bounded(&join_lines(lines), ctx, report.error_room(), report.warning_room());
    for f in &result.faults {
        report.push_error(f.to_validation_error(sql_pointer));
    }
    if result.more_faults {
        report.stop_errors();
    }
    for w in &result.warnings {
        let (pointer, message) = w.to_pointer_message(sql_pointer);
        report.push_warning(Warning { pointer, message });
    }
    if result.more_warnings {
        report.stop_warnings();
    }
}

/// Runs the checks and keeps at most `fault_room` faults and `warning_room` warnings.
fn check_bounded(text: &str, ctx: &SaveContext<'_>, fault_room: usize, warning_room: usize) -> RedisSaveResult {
    let parsed = match parse_text(text) {
        Ok(p) => p,
        Err(e) => {
            let code = match e.kind {
                JsonErrorKind::BadFormat => ErrorCode::BadFormat,
                JsonErrorKind::TooDeep => ErrorCode::TooDeep,
                JsonErrorKind::TooLarge => ErrorCode::TooLarge,
            };
            let p = Position::at(text, e.offset);
            let fault =
                SaveFault { code, line_index: p.line as usize - 1, column: p.column as usize, message: e.message };
            let (faults, more_faults) = if fault_room > 0 { (vec![fault], false) } else { (Vec::new(), true) };
            return RedisSaveResult { faults, warnings: Vec::new(), more_faults, more_warnings: false };
        }
    };
    let names = DefNames(ctx.variables);
    let check = Check { phase: Phase::Stored, vars: &names, lists: ctx.lists, usage: ctx.usage };
    let report = check_top_limited(&parsed.value, &check, fault_room, warning_room).report;
    let mut found: Vec<(usize, &Fault)> =
        report.faults.iter().map(|f| (locate(&parsed.span, &parsed.value, &f.path, f.at_key), f)).collect();
    found.sort_by_key(|(o, _)| *o);
    let mut cursor = PositionCursor::new(text);
    let faults = found
        .iter()
        .map(|(o, f)| {
            let p = cursor.at(*o);
            let pointer = f.pointer();
            let message = if pointer.is_empty() { f.message.clone() } else { format!("{pointer}: {}", f.message) };
            SaveFault { code: f.code, line_index: p.line as usize - 1, column: p.column as usize, message }
        })
        .collect();
    let mut located: Vec<(usize, &GrammarWarning)> =
        report.warnings.iter().map(|w| (locate(&parsed.span, &parsed.value, &w.path, false), w)).collect();
    located.sort_by_key(|(o, _)| *o);
    let mut cursor = PositionCursor::new(text);
    let warnings = located
        .into_iter()
        .map(|(offset, w)| {
            let p = cursor.at(offset);
            let message = format!("{}: {}", pointer(&w.path), w.message);
            RedisSaveWarning { kind: w.kind, line_index: p.line as usize - 1, column: p.column as usize, message }
        })
        .collect();
    RedisSaveResult { faults, warnings, more_faults: report.more_faults, more_warnings: report.more_warnings }
}

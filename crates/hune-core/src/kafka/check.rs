// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save for a Kafka source (7.47, items KQ1 to KQ8) and the warnings 1 to 3.
//!
//! The function [`save_checks`] gives data. The caller makes the items of `invalid_document` from it with
//! [`crate::sql::SaveFault::to_validation_error`]. The pointer of an item names the SQL line (7.39). The
//! message gives the JSON pointer inside the query text and the column in the line. The caller runs the
//! item 9 of 7.18 (an unknown source id) with `crate::sql::check_source`. The warning 4 of 7.47 (a
//! placeholder in a display text) is a check of the page texts, not of the query.

use crate::error::ErrorCode;
use crate::kafka::grammar::{Check, Fault, Phase, check_top_limited};
use crate::kafka::json::{JsonErrorKind, locate, parse_text, pointer};
use crate::limits::{MAX_ERRORS, MAX_WARNINGS};
use crate::mongo::expand::join_lines;
use crate::mongo::grammar::{DefNames, WarnKind, Warning as GrammarWarning};
use crate::report::{SaveReport, Warning};
use crate::sql::lexer::{Position, PositionCursor};
use crate::sql::values::VariableDef;
use crate::sql::{SaveFault, SqlUse};

/// The input of [`save_checks`]: the variables of the document, and the lists of the source.
#[derive(Debug, Clone, Copy)]
pub struct SaveContext<'a> {
    /// All variables of the document.
    pub variables: &'a [VariableDef],
    /// The key `topics` of the source, with the configuration of this moment (7.44).
    pub topics: &'a [String],
    /// The key `groups` of the source. `None` for a source with no key `groups`: a query `lag` is refused.
    pub groups: Option<&'a [String]>,
    /// A panel, a `query` variable, an annotation or a query that has a lookup. Only the use `Lookup` changes a check
    /// (4.25b: a kafka source is never a lookup). No other check of 7.47 depends on it: the language has no
    /// interval macro. The field keeps the shape of the context of the other kinds.
    pub usage: SqlUse,
}

/// One warning of 7.47. A warning never stops a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaSaveWarning {
    /// The kind: warning 1, 2 or 3.
    pub kind: WarnKind,
    /// The index of the SQL line, from 0.
    pub line_index: usize,
    /// The column in the line, in characters, from 1.
    pub column: usize,
    /// The English message, without the column.
    pub message: String,
}

impl KafkaSaveWarning {
    /// Gives the pointer and the message of the member `warnings` (6.13).
    pub fn to_pointer_message(&self, sql_pointer: &str) -> (String, String) {
        (format!("{sql_pointer}/{}", self.line_index), format!("column {}: {}", self.column, self.message))
    }
}

/// The result of [`save_checks`]. Each list holds at most `MAX_ERRORS` minus 1 or `MAX_WARNINGS` minus 1 items
/// (4.35).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KafkaSaveResult {
    /// The faults, in the order of their position in the text.
    pub faults: Vec<SaveFault>,
    /// The warnings, in the order of their position in the text.
    pub warnings: Vec<KafkaSaveWarning>,
    /// True when the text has more faults than the list holds.
    pub more_faults: bool,
    /// True when the text has more warnings than the list holds.
    pub more_warnings: bool,
}

/// Runs the checks KQ1 to KQ8 and the warnings 1 to 3 of 7.47 on the SQL lines of a panel or a variable.
///
/// A fault of the profile of 7.39 (KQ1) stops the text, so it is the only fault. Else the checks of the
/// grammar (KQ2 to KQ8) run together.
pub fn save_checks<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>) -> KafkaSaveResult {
    save_checks_text(&join_lines(lines), ctx)
}

/// Runs [`save_checks`] on the joined text.
pub fn save_checks_text(text: &str, ctx: &SaveContext<'_>) -> KafkaSaveResult {
    check_bounded(text, ctx, MAX_ERRORS - 1, MAX_WARNINGS - 1)
}

/// Runs [`save_checks`] and puts the items into the lists of `report` (6.13, 7.47). `sql_pointer` is the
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
fn check_bounded(text: &str, ctx: &SaveContext<'_>, fault_room: usize, warning_room: usize) -> KafkaSaveResult {
    // A kafka source is never the source of a lookup (4.25b, D169): the text is not read. The server refuses it too.
    match ctx.usage {
        SqlUse::Lookup => {
            let fault = SaveFault {
                code: ErrorCode::NotPermitted,
                line_index: 0,
                column: 1,
                message: "A kafka source cannot be the source of a lookup.".to_owned(),
            };
            let (faults, more_faults) = if fault_room > 0 { (vec![fault], false) } else { (Vec::new(), true) };
            return KafkaSaveResult { faults, warnings: Vec::new(), more_faults, more_warnings: false };
        }
        // A query that has a lookup reads as a panel: the language has no interval macro and no ad hoc macro.
        SqlUse::Panel | SqlUse::Variable | SqlUse::Annotation | SqlUse::LookupQuery | SqlUse::Alert => {}
    }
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
            return KafkaSaveResult { faults, warnings: Vec::new(), more_faults, more_warnings: false };
        }
    };
    let names = DefNames(ctx.variables);
    let check = Check { phase: Phase::Stored, vars: &names, topics: ctx.topics, groups: ctx.groups, usage: ctx.usage };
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
            KafkaSaveWarning { kind: w.kind, line_index: p.line as usize - 1, column: p.column as usize, message }
        })
        .collect();
    KafkaSaveResult { faults, warnings, more_faults: report.more_faults, more_warnings: report.more_warnings }
}

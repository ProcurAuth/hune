// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reason texts and the line texts of 24.12, and the faults of a check of 25.14 rule 2.
//!
//! The table of 24.12 is a function of the code and of the place of the ref. A reason never holds a text of a
//! source, a value, a label or a series key. A ref, a channel name, a source id and a folder id are names of the
//! document or of the configuration.

use crate::alert::document::Alert;
use crate::alert::expr::RunCode;
use crate::error::{ErrorCode, ValidationError};

/// The place of the ref of a fault (24.12, the column "Place of the ref").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefPlace {
    /// A query of the alert.
    Query,
    /// An expression that is not the condition.
    Expression,
    /// The condition.
    Condition,
    /// No ref.
    None,
}

impl RefPlace {
    /// The place of a ref in an alert. A ref that the alert does not hold is the place of an expression: a run never
    /// gives such a ref.
    pub fn of(alert: &Alert, fault_ref: Option<&str>) -> RefPlace {
        match fault_ref {
            None => RefPlace::None,
            Some(r) if alert.queries.iter().any(|q| q.query_ref == r) => RefPlace::Query,
            Some(r) if r == alert.condition => RefPlace::Condition,
            Some(_) => RefPlace::Expression,
        }
    }
}

/// The two texts of one row of the table: the reason text and the line text.
fn texts(code: RunCode, place: RefPlace, r: &str) -> (String, String) {
    use RunCode as C;
    let c = code.as_str();
    match (code, place) {
        (C::NoData, RefPlace::Query) => (format!("No data from query {r}"), format!("no data from query {r}")),
        (C::NoData, RefPlace::Condition) => {
            (format!("No data from the condition {r}"), format!("no data from the condition {r}"))
        }
        (C::Timeout, RefPlace::Query) => (format!("Query {r} failed: timeout"), format!("query {r} timed out")),
        (
            C::SourceBusy
            | C::ResultTooLarge
            | C::Auth
            | C::Connect
            | C::SourceDown
            | C::BadResponse
            | C::QueryError
            | C::InvalidTimeRange
            | C::BadFrame
            | C::TooManySeries
            | C::TooManyCells,
            RefPlace::Query,
        ) => (format!("Query {r} failed: {c}"), format!("query {r} failed: {c}")),
        (C::LabelJoinAmbiguous | C::TooManySeries | C::TooManyCells, RefPlace::Expression) => {
            (format!("Expression {r} failed: {c}"), format!("expression {r} failed: {c}"))
        }
        (C::NotFinite, RefPlace::Condition) => (
            format!("Condition {r}: a value is not a finite number"),
            format!("condition {r}: a value is not a finite number"),
        ),
        (
            C::BadSeriesKey | C::SeriesKeyTooLong | C::DuplicateSeries | C::TooManySeries | C::TooManyCells,
            RefPlace::Condition,
        ) => (format!("Condition {r} failed: {c}"), format!("condition {r} failed: {c}")),
        (C::EvaluationTimeout, RefPlace::None) => {
            ("The run passed alerting.max_evaluation_time".to_owned(), "the run passed its time limit".to_owned())
        }
        // The last row of the table: `internal_error`, and each code and place that the table does not hold.
        (_, RefPlace::None) => {
            ("The run failed: internal_error".to_owned(), "the run failed: internal_error".to_owned())
        }
        (_, _) => (format!("Ref {r} failed: internal_error"), format!("ref {r} failed: internal_error")),
    }
}

/// The reason text of a run that is not decided (24.12): for the run record, the messages and the card in the state
/// `Error`.
pub fn reason_text(code: RunCode, place: RefPlace, fault_ref: Option<&str>) -> String {
    texts(code, place, fault_ref.unwrap_or("")).0
}

/// The line text of a run that is not decided (24.12): for the card line `Last run failed` (25.16).
pub fn line_text(code: RunCode, place: RefPlace, fault_ref: Option<&str>) -> String {
    texts(code, place, fault_ref.unwrap_or("")).1
}

/// The first fault of a check of 25.14 rule 2, with the names that its reason text holds (24.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckFault {
    /// `bad_reference`: a channel of `notify` is not a block of `hune.hcl`.
    Channel {
        /// The channel name.
        name: String,
    },
    /// `bad_reference`: the source of a query is not a source of `hune.hcl` (K1).
    Source {
        /// The ref of the query.
        query: String,
        /// The source id.
        source: String,
    },
    /// `bad_reference`: the folder of the alert does not exist.
    Folder {
        /// The folder id.
        folder: String,
    },
    /// `out_of_range`: `every` is below `alerting.min_interval`.
    Every,
    /// A code of K2 or K3 (23.22) on the text or on `instant` of a query.
    Query {
        /// The ref of the query.
        query: String,
        /// The code.
        code: ErrorCode,
    },
    /// A class C fault of a destination, of a text item that names a bot, or of a template (22.5): `not_permitted`
    /// or `bad_format` at an item of `notify`, or `out_of_range` at `/message` or `/series_line` (28.3 rule 28). 24.12
    /// gives these faults no row of their own, so they take the row of the codes of K2 and K3. Without this fault, a
    /// stored alert that breaks one of these rules would run.
    Rule {
        /// The code.
        code: ErrorCode,
    },
}

impl CheckFault {
    /// The fault of a class C error of [`crate::alert::check_class_c`], or of [`crate::alert::folder_gone`] (the
    /// pointer `""`), on the alert that the check read. `None` for a pointer that these checks never give.
    pub fn of(alert: &Alert, folder: &str, error: &ValidationError) -> Option<CheckFault> {
        let parts: Vec<&str> = error.pointer.split('/').collect();
        match parts.as_slice() {
            [""] => Some(CheckFault::Folder { folder: folder.to_owned() }),
            ["", "every"] => Some(CheckFault::Every),
            // A text item has the pointer of the item. A destination has the pointer of its `channel` or of its `to`.
            // An unknown channel has its own row in 24.12. The other faults of an item take the generic row.
            ["", "notify", i, "channels", j, rest @ ..] if error.code == ErrorCode::BadReference => {
                if !rest.is_empty() && rest != ["channel"] {
                    return None;
                }
                let step = alert.notify.get(i.parse::<usize>().ok()?)?;
                let item = step.channels.get(j.parse::<usize>().ok()?)?;
                Some(CheckFault::Channel { name: item.channel().to_owned() })
            }
            ["", "notify", _, "channels", _, ..] | ["", "message" | "series_line"] => {
                Some(CheckFault::Rule { code: error.code })
            }
            ["", "queries", i, rest @ ..] => {
                let query = alert.queries.get(i.parse::<usize>().ok()?)?;
                if rest == ["source"] && error.code == ErrorCode::BadReference {
                    Some(CheckFault::Source {
                        query: query.query_ref.clone(),
                        source: query.source.as_str().to_owned(),
                    })
                } else {
                    Some(CheckFault::Query { query: query.query_ref.clone(), code: error.code })
                }
            }
            _ => None,
        }
    }

    /// The code of the run record (24.10): the validation code of the fault.
    pub fn code(&self) -> &'static str {
        match self {
            CheckFault::Channel { .. } | CheckFault::Source { .. } | CheckFault::Folder { .. } => {
                ErrorCode::BadReference.as_str()
            }
            CheckFault::Every => ErrorCode::OutOfRange.as_str(),
            CheckFault::Query { code, .. } | CheckFault::Rule { code } => code.as_str(),
        }
    }

    /// The ref of the run record: the ref of the query, else `None`.
    pub fn fault_ref(&self) -> Option<&str> {
        match self {
            CheckFault::Source { query, .. } | CheckFault::Query { query, .. } => Some(query),
            CheckFault::Channel { .. } | CheckFault::Folder { .. } | CheckFault::Every | CheckFault::Rule { .. } => {
                None
            }
        }
    }

    /// The reason text of 24.12. A check has no line text.
    pub fn reason(&self) -> String {
        match self {
            CheckFault::Channel { name } => format!("Not run: notify names {name}, which is not in hune.hcl"),
            CheckFault::Source { query, source } => {
                format!("Not run: query {query} names the source {source}, which is not in hune.hcl")
            }
            CheckFault::Folder { folder } => format!("Not run: the folder {folder} does not exist"),
            CheckFault::Every => "Not run: every is below alerting.min_interval".to_owned(),
            CheckFault::Query { code, .. } | CheckFault::Rule { code } => {
                format!("Not run: the stored alert fails the check {}", code.as_str())
            }
        }
    }
}

/// The fixed reason of a stored document that fails a class S check (24.12, 26.11 rule 13). No record and no
/// message holds it: the API and the page show it (25.16 rule 5).
pub const CLASS_S_REASON: &str = "The stored document is not valid";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_row_of_the_table_of_24_12() {
        use RefPlace::{Condition, Expression, None as NoRef, Query};
        use RunCode as C;
        let a = Some("A");
        assert_eq!(reason_text(C::NoData, Query, a), "No data from query A");
        assert_eq!(line_text(C::NoData, Condition, Some("B")), "no data from the condition B");
        assert_eq!(reason_text(C::Timeout, Query, a), "Query A failed: timeout");
        assert_eq!(line_text(C::Timeout, Query, a), "query A timed out");
        assert_eq!(reason_text(C::Connect, Query, a), "Query A failed: connect");
        assert_eq!(reason_text(C::BadFrame, Query, a), "Query A failed: bad_frame");
        assert_eq!(reason_text(C::TooManyCells, Expression, Some("C")), "Expression C failed: too_many_cells");
        assert_eq!(
            line_text(C::LabelJoinAmbiguous, Expression, Some("C")),
            "expression C failed: label_join_ambiguous"
        );
        assert_eq!(reason_text(C::NotFinite, Condition, Some("B")), "Condition B: a value is not a finite number");
        assert_eq!(reason_text(C::DuplicateSeries, Condition, Some("B")), "Condition B failed: duplicate_series");
        assert_eq!(reason_text(C::EvaluationTimeout, NoRef, None), "The run passed alerting.max_evaluation_time");
        assert_eq!(line_text(C::EvaluationTimeout, NoRef, None), "the run passed its time limit");
        assert_eq!(reason_text(C::InternalError, Query, a), "Ref A failed: internal_error");
        assert_eq!(reason_text(C::InternalError, NoRef, None), "The run failed: internal_error");
        assert_eq!(line_text(C::InternalError, NoRef, None), "the run failed: internal_error");
        // A code and a place that the table does not hold give the last row.
        assert_eq!(reason_text(C::NotFinite, Query, a), "Ref A failed: internal_error");
    }

    #[test]
    fn the_longest_reason_text_is_below_the_bound() {
        // 24.12: the longest text of the table has 115 characters, with names of 40 characters.
        let name = "a".repeat(40);
        let text = CheckFault::Source { query: "ABCDEFGHIJKLMNOP".to_owned(), source: name }.reason();
        assert!(text.len() <= 115, "{}", text.len());
        assert!(text.len() <= super::super::MAX_REASON_CHARS);
    }
}

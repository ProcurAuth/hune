// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expressions of an alert and the evaluation of one run after its queries (23.5, 23.8, 23.13 to 23.23,
//! 24.5, 24.6).
//!
//! - [`types`]: the static types of the refs (23.21). The checks at save (X3 of 23.22) read the same table.
//! - [`reduce`]: Reduce (23.14). [`resample`]: Resample (23.18).
//! - [`math_eval`]: the evaluator of a Math tree of [`super::math`], with the join of the labels (23.15, 23.17).
//! - [`threshold`]: the levels of the Threshold (23.19), the condition (23.20) and the series key (24.6).
//! - [`run`]: the refs of one run in ref order, the run budgets (23.23), no data and the class of a run (24.5).
//! - [`range`]: the range of an alert query from the start time of the run (23.5).
//!
//! This module does no I/O. It reads no clock and no configuration (decision D5). The caller gives the start time of
//! the run, the frames, the budgets `alerting.max_series` and `alerting.max_cells`, and a test of the run deadline.

pub mod math_eval;
pub mod range;
pub mod reduce;
pub mod resample;
pub mod run;
pub mod threshold;
pub mod types;

pub use run::{Budgets, Evaluation, Outcome, evaluate};
pub use threshold::ConditionItem;
pub use types::RefType;

use super::frame::{NumbersItem, SeriesItem};
use std::fmt;

/// A run code of 24.12 and 23.26. The list is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunCode {
    /// `timeout`: the query passed its deadline of 8.9.
    Timeout,
    /// `source_busy`: the admission refused the query (24.3 rule 6).
    SourceBusy,
    /// `result_too_large`: the result passed a limit of the source.
    ResultTooLarge,
    /// `auth`: the account of the source has no grant, or its login failed.
    Auth,
    /// `connect`: Hune cannot reach the source.
    Connect,
    /// `source_down`: the source is `misconfigured` or `down`.
    SourceDown,
    /// `bad_response`: the answer of the source broke its protocol.
    BadResponse,
    /// `query_error`: the source or the checks of 7.2 refused the query.
    QueryError,
    /// `invalid_time_range`: an end of the range of 23.5 is outside 0 to 4294967295999 (7.3).
    InvalidTimeRange,
    /// `bad_frame`: the frame breaks a rule of 23.9 or 23.10.
    BadFrame,
    /// `label_join_ambiguous`: an operand of a join has items with different label names (23.15, J4).
    LabelJoinAmbiguous,
    /// `too_many_series`: the ref has more items than `alerting.max_series` (23.23, B1).
    TooManySeries,
    /// `too_many_cells`: the run holds more cells than `alerting.max_cells` (23.23, B4).
    TooManyCells,
    /// `not_finite`: a value of the condition is `null`, NaN, +Inf or -Inf (23.20).
    NotFinite,
    /// `bad_series_key`: a series key holds a character that 24.6 rule 4 refuses.
    BadSeriesKey,
    /// `series_key_too_long`: a series key has more than 512 bytes (24.6 rule 3).
    SeriesKeyTooLong,
    /// `duplicate_series`: two items of the condition have one series key (24.6 rule 5).
    DuplicateSeries,
    /// `evaluation_timeout`: the run passed `alerting.max_evaluation_time` (24.3 rule 12).
    EvaluationTimeout,
    /// `internal_error`: a fault of Hune.
    InternalError,
    /// `no_data`: 24.5 rules 4 and 6.
    NoData,
}

impl RunCode {
    /// Each run code, in the order of the table of 24.12 and of 23.26.
    pub const ALL: [RunCode; 20] = [
        RunCode::Timeout,
        RunCode::SourceBusy,
        RunCode::ResultTooLarge,
        RunCode::Auth,
        RunCode::Connect,
        RunCode::SourceDown,
        RunCode::BadResponse,
        RunCode::QueryError,
        RunCode::InvalidTimeRange,
        RunCode::BadFrame,
        RunCode::LabelJoinAmbiguous,
        RunCode::TooManySeries,
        RunCode::TooManyCells,
        RunCode::NotFinite,
        RunCode::BadSeriesKey,
        RunCode::SeriesKeyTooLong,
        RunCode::DuplicateSeries,
        RunCode::EvaluationTimeout,
        RunCode::InternalError,
        RunCode::NoData,
    ];

    /// Gives the text of the code.
    pub fn as_str(self) -> &'static str {
        match self {
            RunCode::Timeout => "timeout",
            RunCode::SourceBusy => "source_busy",
            RunCode::ResultTooLarge => "result_too_large",
            RunCode::Auth => "auth",
            RunCode::Connect => "connect",
            RunCode::SourceDown => "source_down",
            RunCode::BadResponse => "bad_response",
            RunCode::QueryError => "query_error",
            RunCode::InvalidTimeRange => "invalid_time_range",
            RunCode::BadFrame => "bad_frame",
            RunCode::LabelJoinAmbiguous => "label_join_ambiguous",
            RunCode::TooManySeries => "too_many_series",
            RunCode::TooManyCells => "too_many_cells",
            RunCode::NotFinite => "not_finite",
            RunCode::BadSeriesKey => "bad_series_key",
            RunCode::SeriesKeyTooLong => "series_key_too_long",
            RunCode::DuplicateSeries => "duplicate_series",
            RunCode::EvaluationTimeout => "evaluation_timeout",
            RunCode::InternalError => "internal_error",
            RunCode::NoData => "no_data",
        }
    }
}

impl fmt::Display for RunCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A fault that stops a run (24.5): a run code and the ref of the fault. The ref is `None` for
/// `evaluation_timeout`, and for an `internal_error` with no ref.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFault {
    /// The run code.
    pub code: RunCode,
    /// The ref of the fault (24.5, the column "Ref").
    pub at: Option<String>,
}

impl RunFault {
    /// A fault at a ref.
    pub fn at(code: RunCode, at: &str) -> RunFault {
        RunFault { code, at: Some(at.to_owned()) }
    }
}

/// The value of a ref (23.8): the items of the type `series` or of the type `numbers`.
#[derive(Debug, Clone, PartialEq)]
pub enum RefValue {
    /// Items with a label set and points.
    Series(Vec<SeriesItem>),
    /// Items with a label set and one value, which can be `null`.
    Numbers(Vec<NumbersItem>),
}

impl RefValue {
    /// The type of the value (23.8).
    pub fn ref_type(&self) -> RefType {
        match self {
            RefValue::Series(_) => RefType::Series,
            RefValue::Numbers(_) => RefType::Numbers,
        }
    }

    /// The number of items: the count of B1 (23.23).
    pub fn items(&self) -> usize {
        match self {
            RefValue::Series(items) => items.len(),
            RefValue::Numbers(items) => items.len(),
        }
    }

    /// The cells that the value holds (23.23, B3): 1 cell for each item, and 1 more cell for each point of a series.
    pub fn cells(&self) -> u64 {
        let items = count(self.items());
        match self {
            RefValue::Series(items_of) => {
                items_of.iter().fold(items, |sum, item| sum.saturating_add(count(item.points.len())))
            }
            RefValue::Numbers(_) => items,
        }
    }
}

/// A count of items or of points as a `u64`. A count never passes `u64::MAX` on a platform of Hune.
pub(crate) fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

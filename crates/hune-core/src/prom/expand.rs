// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expansion of a PromQL text and the property PP (7.51 to 7.56). Pure: no I/O, no clock.
//!
//! CONTRACT (lot A implements the bodies; the signatures and the types are fixed for the other lots).

use std::fmt;

use crate::prom::plan::PromPlan;
use crate::sql::values::{ResolvedValues, ValueRefused};
use crate::sql::{Stage, TimeRange};

/// What the text is: the query of a panel (with its type), of a `query` variable, or of an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromUse {
    /// A panel query or an extra query, or the preview of a panel (7.51). `instant` is the member of 4.15.
    Panel {
        /// The member `instant` of the query.
        instant: bool,
        /// `max_data_points` of the request (7.4), 1 to 10,000.
        max_data_points: u32,
        /// The panel member `min_interval` in milliseconds, or `None` when it is `null` (7.51: then `L` is the
        /// key `scrape_interval`).
        min_interval_ms: Option<u64>,
    },
    /// The query of a `query` variable (7.56).
    Variable,
    /// The query of an annotation (7.58).
    Annotation,
}

/// The input of [`prepare`].
#[derive(Debug, Clone)]
pub struct PromExpandRequest<'a> {
    /// The variables of the document and the checked values of the request (7.7).
    pub values: &'a ResolvedValues,
    /// The checked time range (7.3).
    pub range: TimeRange,
    /// The use of the text.
    pub usage: PromUse,
    /// The key `scrape_interval` of the source, in milliseconds (7.51, 7.54).
    pub scrape_interval_ms: u64,
    /// The key `max_query_size` of the source (7.55, step 6).
    pub max_query_size: u64,
}

/// The error `422 sql_invalid` of the language (7.52 to 7.56).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromInvalid {
    /// The English message. It holds no value of a variable.
    pub message: String,
    /// In the stored text, or in the final text.
    pub stage: Stage,
    /// The index of the SQL line, from 1. The member `line` of the API error.
    pub line: Option<u32>,
    /// The column in the line, in characters, from 1.
    pub column: Option<u32>,
}

impl fmt::Display for PromInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The error of [`prepare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromExpandError {
    /// `422 sql_invalid`.
    Invalid(PromInvalid),
    /// `400 bad_request`: the text names a variable of the document, and the request has no member for it.
    MissingVariable(String),
    /// `422 variable_value_refused`.
    ValueRefused(ValueRefused),
    /// `422 sql_too_large`: the final text is above the key `max_query_size` (7.55, step 6), or the escaped
    /// selector of a `label_values` request is above `MAX_PROM_URL_QUERY_BYTES` (8d.5).
    TooLarge {
        /// The size in bytes.
        size: u64,
        /// The limit in bytes.
        limit: u64,
    },
}

impl PromExpandError {
    /// Gives the API error code of 6.8.
    pub fn api_code(&self) -> &'static str {
        match self {
            PromExpandError::Invalid(_) => "sql_invalid",
            PromExpandError::MissingVariable(_) => "bad_request",
            PromExpandError::ValueRefused(_) => "variable_value_refused",
            PromExpandError::TooLarge { .. } => "sql_too_large",
        }
    }
}

impl fmt::Display for PromExpandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PromExpandError::Invalid(e) => e.fmt(f),
            PromExpandError::MissingVariable(n) => write!(f, "the request has no value for the variable {n}"),
            PromExpandError::ValueRefused(r) => r.fmt(f),
            PromExpandError::TooLarge { size, limit } => {
                write!(f, "the final query has {size} bytes; the limit is {limit}")
            }
        }
    }
}

impl std::error::Error for PromExpandError {}

/// The bytes of the value of `match[]` of a `label_values` request at most, after the percent escapes of 8d.5.
pub const MAX_PROM_URL_QUERY_BYTES: usize = 16_384;

/// Runs the steps of 7.55 (or 7.56 for a variable, 7.58 for an annotation) on the SQL lines and gives the plan.
pub fn prepare<S: AsRef<str>>(lines: &[S], req: &PromExpandRequest<'_>) -> Result<PromPlan, PromExpandError> {
    let _ = (lines, req);
    Err(PromExpandError::Invalid(PromInvalid {
        message: "The PromQL engine is not built yet.".to_string(),
        stage: Stage::Stored,
        line: None,
        column: None,
    }))
}

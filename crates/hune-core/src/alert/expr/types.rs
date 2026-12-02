// SPDX-License-Identifier: MIT OR Apache-2.0
//! The static types of the refs of an alert (23.21).
//!
//! The rule X3 of the checks at save (23.22) and the evaluation of a run read this one table. A valid alert never
//! gives a value of another type at run time: the run treats such a value as `internal_error`.

use crate::alert::document::ExpressionKind;
use crate::document::QueryFormat;

/// The type of a ref (23.8, 23.21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefType {
    /// `series`: items with points.
    Series,
    /// `numbers`: items with one value.
    Numbers,
}

impl RefType {
    /// Gives the name of the type.
    pub fn name(self) -> &'static str {
        match self {
            RefType::Series => "series",
            RefType::Numbers => "numbers",
        }
    }
}

/// The type of a query (23.21): `series` for `time_series` and `numbers` for `table`. The format `logs` has no type,
/// because an alert refuses it (23.4).
pub fn query_type(format: QueryFormat) -> Option<RefType> {
    match format {
        QueryFormat::TimeSeries => Some(RefType::Series),
        QueryFormat::Table => Some(RefType::Numbers),
        QueryFormat::Logs => None,
    }
}

/// The type that the member `input` of an expression must name (23.21, rule 4). A Math reads refs of each type
/// (rule 5), so it gives `None`.
pub fn input_type(kind: ExpressionKind) -> Option<RefType> {
    match kind {
        ExpressionKind::Reduce | ExpressionKind::Resample => Some(RefType::Series),
        ExpressionKind::Threshold => Some(RefType::Numbers),
        ExpressionKind::Math => None,
    }
}

/// The type of an expression of a kind other than Math (23.21). The type of a Math depends on its refs: see
/// [`math_type`].
pub fn output_type(kind: ExpressionKind) -> Option<RefType> {
    match kind {
        ExpressionKind::Reduce | ExpressionKind::Threshold => Some(RefType::Numbers),
        ExpressionKind::Resample => Some(RefType::Series),
        ExpressionKind::Math => None,
    }
}

/// The type of a Math from the types of its `$REF` (23.21): `series` when one of them is a `series`, whatever the
/// others. Else `numbers` when each type is known. Else no known type (rule 2).
pub fn math_type(refs: impl IntoIterator<Item = Option<RefType>>) -> Option<RefType> {
    let mut all_known = true;
    for t in refs {
        match t {
            Some(RefType::Series) => return Some(RefType::Series),
            Some(RefType::Numbers) => {}
            None => all_known = false,
        }
    }
    all_known.then_some(RefType::Numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_of_23_21() {
        assert_eq!(query_type(QueryFormat::TimeSeries), Some(RefType::Series));
        assert_eq!(query_type(QueryFormat::Table), Some(RefType::Numbers));
        assert_eq!(query_type(QueryFormat::Logs), None);
        assert_eq!(output_type(ExpressionKind::Reduce), Some(RefType::Numbers));
        assert_eq!(output_type(ExpressionKind::Resample), Some(RefType::Series));
        assert_eq!(output_type(ExpressionKind::Threshold), Some(RefType::Numbers));
        assert_eq!(output_type(ExpressionKind::Math), None);
        assert_eq!(input_type(ExpressionKind::Reduce), Some(RefType::Series));
        assert_eq!(input_type(ExpressionKind::Resample), Some(RefType::Series));
        assert_eq!(input_type(ExpressionKind::Threshold), Some(RefType::Numbers));
        assert_eq!(input_type(ExpressionKind::Math), None);
    }

    #[test]
    fn a_math_is_a_series_with_one_series_ref_whatever_the_others() {
        use RefType::{Numbers, Series};
        assert_eq!(math_type([Some(Numbers), None, Some(Series)]), Some(Series));
        assert_eq!(math_type([Some(Numbers), Some(Numbers)]), Some(Numbers));
        assert_eq!(math_type([Some(Numbers), None]), None);
        assert_eq!(RefType::Series.name(), "series");
        assert_eq!(RefType::Numbers.name(), "numbers");
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save of a PromQL text (7.59). Pure.
//!
//! CONTRACT (lot A implements the bodies; the signatures and the types are fixed for the other lots).

use crate::report::SaveReport;
use crate::sql::SqlUse;
use crate::sql::values::VariableDef;

/// The input of [`save_checks_into`]: the variables of the document and the use of the text.
#[derive(Debug, Clone, Copy)]
pub struct SaveContext<'a> {
    /// All variables of the document.
    pub variables: &'a [VariableDef],
    /// A panel, a `query` variable or an annotation (7.56 for a variable).
    pub usage: SqlUse,
}

/// Runs the items PR1 to PR6 and the warnings 1 to 3 of 7.59 on the SQL lines, and puts them into the lists of
/// `report`. `sql_pointer` is the pointer of the member `sql`, for example `/sections/0/panels/2/data/query/sql`.
pub fn save_checks_into<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>, sql_pointer: &str, report: &mut SaveReport) {
    let _ = (lines, ctx, sql_pointer, report);
}

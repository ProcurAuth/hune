// SPDX-License-Identifier: MIT OR Apache-2.0
//! The refs of one run in ref order, the run budgets of 23.23 and the class of a run (24.5, rules 2 to 6 and 8).
//!
//! An [`Evaluation`] holds the refs that the run made, in ref order (23.2), and the cells that they hold (B3). Before
//! it keeps a ref, it checks the budgets: the items of the ref against `alerting.max_series` (B1), then the cells of
//! the run with this ref against `alerting.max_cells` (B4).
//!
//! - A query with `format` = `time_series` checks `L × T + L` cells before its build (B5). After the build, the run
//!   holds the cells of the ref: 1 for each item and 1 for each point (B3). A `null` cell gives no point, so the ref
//!   holds this count or fewer.
//! - A Reduce and a Threshold have the count of their input. A Resample counts its windows with a sample before
//!   its build. A Math counts each value that it holds while it works, before the build of the value: the room is
//!   the budget less the cells of the refs. The run keeps the value of the Math only after the check.
//!
//! [`evaluate`] gives the class of a run from the answers of its queries (24.5). The leader and the dry run use the
//! same function. The rule 7 of 24.5 (the bound of the series rows) reads the state, so the caller applies it after.

use super::math_eval::{self, EvalFault};
use super::reduce::reduce_ref;
use super::resample::{resample_ref, window_count};
use super::threshold::{ConditionItem, condition};
use super::{RefValue, RunCode, RunFault, count};
use crate::alert::document::{Alert, Expression, ExpressionBody};
use crate::alert::frame::{Budget, FrameFault, NumbersItem, SeriesItem, numbers_ref, series_ref};
use crate::document::QueryFormat;
use crate::frame::{Frame, FrameValue, Kind};

/// The run budgets of 23.23: the keys `alerting.max_series` and `alerting.max_cells` (29.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    /// `alerting.max_series`: the most items of one ref (B1).
    pub max_series: u64,
    /// `alerting.max_cells`: the most cells that one run holds (B3).
    pub max_cells: u64,
}

/// The class of a run (24.5) without the rule 7, which reads the state.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The class `error`: the first fault (rules 3, 5, 6 and 9).
    Error(RunFault),
    /// The class `no_data`: the first query with no data in ref order, or the condition with no item (rules 4 and
    /// 6).
    NoData(String),
    /// The class `decided`: the items of the condition (rule 8). The list is not empty.
    Decided(Vec<ConditionItem>),
}

/// The refs of one run, in ref order, and the cells that they hold.
#[derive(Debug, Clone)]
pub struct Evaluation {
    budgets: Budgets,
    refs: Vec<(String, RefValue)>,
    cells: u64,
    no_data: Option<String>,
    condition: Option<Vec<ConditionItem>>,
}

/// The run code of a fault of a frame rule (23.26).
fn frame_code(fault: FrameFault) -> RunCode {
    match fault {
        FrameFault::BadFrame(_) => RunCode::BadFrame,
        FrameFault::TooManySeries => RunCode::TooManySeries,
        FrameFault::TooManyCells => RunCode::TooManyCells,
    }
}

/// Tells if a frame that passed the rule of 23.9 or 23.10 has no data (24.5): it has no row, or its value column
/// holds only `null` cells. The rule leaves one column of the kind `number` or `number_text` in a frame with a row.
fn frame_has_no_data(frame: &Frame) -> bool {
    frame
        .columns
        .iter()
        .filter(|c| matches!(c.kind, Kind::Number | Kind::NumberText))
        .all(|c| (0..frame.rows).all(|row| matches!(c.value(row), Some(FrameValue::Null))))
}

impl Evaluation {
    /// An evaluation with no ref.
    pub fn new(budgets: Budgets) -> Evaluation {
        Evaluation { budgets, refs: Vec::new(), cells: 0, no_data: None, condition: None }
    }

    /// The cells that the run holds (B3).
    pub fn cells(&self) -> u64 {
        self.cells
    }

    /// The refs of the run, in ref order. The dry run shows them (24.11).
    pub fn refs(&self) -> impl Iterator<Item = (&str, &RefValue)> {
        self.refs.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// The value of a ref: the first ref with this name in ref order (23.2, rule 6).
    pub fn get(&self, name: &str) -> Option<&RefValue> {
        self.refs.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// The first query with no data, in ref order (24.5, rule 4).
    pub fn no_data(&self) -> Option<&str> {
        self.no_data.as_deref()
    }

    /// The items of the condition, after the Threshold ran (23.20, rule 5). [`evaluate`] moves them into
    /// [`Outcome::Decided`].
    pub fn condition(&self) -> Option<&[ConditionItem]> {
        self.condition.as_deref()
    }

    fn series(&self, name: &str) -> Option<&[SeriesItem]> {
        match self.get(name)? {
            RefValue::Series(items) => Some(items),
            RefValue::Numbers(_) => None,
        }
    }

    fn numbers(&self, name: &str) -> Option<&[NumbersItem]> {
        match self.get(name)? {
            RefValue::Numbers(items) => Some(items),
            RefValue::Series(_) => None,
        }
    }

    /// B1, then B4, for a ref with `items` items and `cells` cells.
    fn check(&self, at: &str, items: u64, cells: u64) -> Result<(), RunFault> {
        let budget =
            Budget { max_series: self.budgets.max_series, max_cells: self.budgets.max_cells, cells_before: self.cells };
        budget.check(items, cells).map_err(|f| RunFault::at(frame_code(f), at))
    }

    /// Keeps a ref, with the cells that it holds (B3).
    fn keep(&mut self, name: &str, value: RefValue) {
        self.cells = self.cells.saturating_add(value.cells());
        self.refs.push((name.to_owned(), value));
    }

    /// Makes the ref of the next query in ref order from its frame (24.5, rule 2): the rule of 23.9 for
    /// `time_series`, the rule of 23.10 for `table`. The check of B4 uses `L × T + L` cells for `time_series` (B5).
    /// The run then holds the cells of the ref (B3).
    ///
    /// # Errors
    /// `bad_frame`, `too_many_series` or `too_many_cells` at the ref of the query. `internal_error` for the format
    /// `logs`, which an alert refuses (23.4).
    pub fn add_query(&mut self, query_ref: &str, format: QueryFormat, frame: &Frame) -> Result<(), RunFault> {
        let budget =
            Budget { max_series: self.budgets.max_series, max_cells: self.budgets.max_cells, cells_before: self.cells };
        let value = match format {
            QueryFormat::TimeSeries => series_ref(frame, &budget).map(RefValue::Series),
            QueryFormat::Table => numbers_ref(frame, &budget).map(RefValue::Numbers),
            QueryFormat::Logs => return Err(RunFault::at(RunCode::InternalError, query_ref)),
        }
        .map_err(|f| RunFault::at(frame_code(f), query_ref))?;
        if self.no_data.is_none() && frame_has_no_data(frame) {
            self.no_data = Some(query_ref.to_owned());
        }
        self.keep(query_ref, value);
        Ok(())
    }

    /// Keeps a ref that the caller gives as items, as the vectors AL-G give an input ref (23.28). The budgets apply
    /// with the cells of the value. The rule of no data (24.5, rule 4) reads a frame, so it does not apply here.
    ///
    /// # Errors
    /// `too_many_series` or `too_many_cells` at `name`.
    pub fn add_ref(&mut self, name: &str, value: RefValue) -> Result<(), RunFault> {
        self.check(name, count(value.items()), value.cells())?;
        self.keep(name, value);
        Ok(())
    }

    /// Runs the next expression in ref order (24.5, rule 5). The Threshold is the condition: it also checks the
    /// series keys and the values of 23.20 and 24.6.
    ///
    /// # Errors
    /// The run code of 23.26 at the ref of the expression: `too_many_series`, `too_many_cells`,
    /// `label_join_ambiguous`, and for the Threshold `bad_series_key`, `series_key_too_long`, `duplicate_series` or
    /// `not_finite`. `internal_error` for an input that the run does not hold with its static type (23.21): a valid
    /// alert never gives it.
    pub fn add_expression(&mut self, expression: &Expression) -> Result<(), RunFault> {
        let at = expression.expr_ref.as_str();
        let internal = || RunFault::at(RunCode::InternalError, at);
        let value = match &expression.body {
            ExpressionBody::Reduce { input, function, mode } => {
                let items = self.series(input).ok_or_else(internal)?;
                let n = count(items.len());
                self.check(at, n, n)?;
                RefValue::Numbers(reduce_ref(items, *function, *mode))
            }
            ExpressionBody::Resample { input, window, function } => {
                let items = self.series(input).ok_or_else(internal)?;
                let n = count(items.len());
                let points =
                    items.iter().fold(0_u64, |sum, i| sum.saturating_add(count(window_count(&i.points, window.ms()))));
                self.check(at, n, n.saturating_add(points))?;
                RefValue::Series(resample_ref(items, window.ms(), *function))
            }
            ExpressionBody::Math { tree, .. } => {
                let room = self.budgets.max_cells.saturating_sub(self.cells);
                let value = math_eval::evaluate(&tree.root, &|name| self.get(name), room).map_err(|f| match f {
                    EvalFault::LabelJoinAmbiguous => RunFault::at(RunCode::LabelJoinAmbiguous, at),
                    EvalFault::TooManyCells => RunFault::at(RunCode::TooManyCells, at),
                    EvalFault::Internal => internal(),
                })?;
                self.check(at, count(value.items()), value.cells())?;
                value
            }
            ExpressionBody::Threshold { input, steps } => {
                let items = self.numbers(input).ok_or_else(internal)?;
                let n = count(items.len());
                self.check(at, n, n)?;
                let rows = condition(items, steps).map_err(|code| RunFault::at(code, at))?;
                // The output of the Threshold: 1 for an item that breaches the first level, else 0 (23.19).
                let out = items
                    .iter()
                    .zip(&rows)
                    .map(|(item, row)| NumbersItem {
                        labels: item.labels.clone(),
                        value: Some(if row.breach { 1.0 } else { 0.0 }),
                    })
                    .collect();
                self.condition = Some(rows);
                RefValue::Numbers(out)
            }
        };
        self.keep(at, value);
        Ok(())
    }
}

/// Gives the class of a run from the answers of its queries (24.5, rules 2 to 6, 8 and 9).
///
/// `answers` has one item for each query in ref order: the frame of the query, or the run code of its query fault
/// (24.12). The items after the first query fault can be absent, because the run drops these queries (rule 1).
/// `deadline_passed` tells if the run passed its deadline: the function asks it before each frame and before each
/// expression (24.3, rule 13). The function gives the refs that the run made, for the dry run (24.11).
pub fn evaluate(
    alert: &Alert,
    answers: &[Result<&Frame, RunCode>],
    budgets: Budgets,
    deadline_passed: &mut dyn FnMut() -> bool,
) -> (Evaluation, Outcome) {
    let mut run = Evaluation::new(budgets);
    let outcome = steps(alert, answers, &mut run, deadline_passed);
    (run, outcome)
}

fn steps(
    alert: &Alert,
    answers: &[Result<&Frame, RunCode>],
    run: &mut Evaluation,
    deadline_passed: &mut dyn FnMut() -> bool,
) -> Outcome {
    let timeout = || Outcome::Error(RunFault { code: RunCode::EvaluationTimeout, at: None });
    // Rules 2 and 3: the frames in ref order. The first fault in ref order gives the class.
    for (i, query) in alert.queries.iter().enumerate() {
        if deadline_passed() {
            return timeout();
        }
        match answers.get(i) {
            Some(Ok(frame)) => {
                if let Err(fault) = run.add_query(&query.query_ref, query.format, frame) {
                    return Outcome::Error(fault);
                }
            }
            Some(Err(code)) => return Outcome::Error(RunFault::at(*code, &query.query_ref)),
            // An answer is absent with no fault before it: a fault of Hune.
            None => return Outcome::Error(RunFault { code: RunCode::InternalError, at: None }),
        }
    }
    if answers.len() != alert.queries.len() {
        return Outcome::Error(RunFault { code: RunCode::InternalError, at: None });
    }
    // Rule 4: no data in a query. No expression runs.
    if let Some(query) = run.no_data() {
        return Outcome::NoData(query.to_owned());
    }
    // Rule 5: the expressions in ref order, with the deadline before each one.
    for expression in &alert.expressions {
        if deadline_passed() {
            return timeout();
        }
        if let Err(fault) = run.add_expression(expression) {
            return Outcome::Error(fault);
        }
    }
    // Rule 6: the condition. A valid alert has its Threshold as the condition.
    match run.condition.take() {
        None => Outcome::Error(RunFault::at(RunCode::InternalError, &alert.condition)),
        Some(items) if items.is_empty() => Outcome::NoData(alert.condition.clone()),
        Some(items) => Outcome::Decided(items),
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! From the frame of an alert query to a ref (23.8 to 23.11).
//!
//! [`LongToWide`] is the Rust copy of the long-to-wide of 9.22, rules 2 to 7. The page keeps its JavaScript copy: the
//! function `longToWide` of `web/js/transform.js`. The two copies read the same vector files `FE-14-long-to-wide.json`
//! and `FE-200-alert-frames.json` (23.12), so the two copies cannot differ in silence (T164).
//!
//! [`series_ref`] applies the rule of 23.9 to a query with `format` = `time_series`, and [`numbers_ref`] applies the
//! rule of 23.10 to a query with `format` = `table`. Each one checks the run budgets of 23.23 before it builds a ref.
//! Each one converts the cells with the table of 23.11. A fault gives one run code of 23.26 and no item.
//!
//! The memory of [`LongToWide`] is linear in the rows of the frame. It builds one wide field at a time, so a
//! caller checks a budget before it builds the fields.
//!
//! This module does no I/O. It does not read a clock.

use crate::frame::{Column, Frame, FrameValue, Kind};
use crate::sql::values::is_number_text;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The rule of 23.9 or 23.10 that a frame breaks. Each one gives the run code `bad_frame`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameRule {
    /// T2: the frame has no column of the kind `time`.
    NoTimeColumn,
    /// T3, B2: two label columns have one name.
    DuplicateLabelName,
    /// T4, B3: the value columns are not exactly one column of the kind `number` or `number_text`.
    ValueColumns,
    /// B6: two rows of a table have one label set.
    DuplicateLabelSet,
    /// A cell does not have the form of its kind (7.16). The frame builders of Hune never make such a cell.
    BadCell,
}

/// The fault of a frame rule: one run code of 23.26 at the ref of the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameFault {
    /// `bad_frame`: the frame breaks a rule of 23.9 or 23.10.
    BadFrame(FrameRule),
    /// `too_many_series`: the ref has more items than `alerting.max_series` (23.23, B1).
    TooManySeries,
    /// `too_many_cells`: the run holds more cells than `alerting.max_cells` (23.23, B4).
    TooManyCells,
}

impl FrameFault {
    /// Gives the run code of 23.26.
    pub fn code(self) -> &'static str {
        match self {
            FrameFault::BadFrame(_) => "bad_frame",
            FrameFault::TooManySeries => "too_many_series",
            FrameFault::TooManyCells => "too_many_cells",
        }
    }
}

/// The run budgets of 23.23 for one ref.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// `alerting.max_series`: the most items of one ref (B1).
    pub max_series: u64,
    /// `alerting.max_cells`: the most cells that one run holds (B3).
    pub max_cells: u64,
    /// The cells of the refs that the run made before this ref (B4).
    pub cells_before: u64,
}

impl Budget {
    /// Checks B1, then B4, for a ref with `items` items and `cells` cells.
    pub(crate) fn check(&self, items: u64, cells: u64) -> Result<(), FrameFault> {
        if items > self.max_series {
            return Err(FrameFault::TooManySeries);
        }
        if self.cells_before.saturating_add(cells) > self.max_cells {
            return Err(FrameFault::TooManyCells);
        }
        Ok(())
    }
}

/// A label set (23.8): the labels of one item, in byte order of the names.
///
/// A name occurs one time in a set. A value is never the empty text: a label with the empty text as its value is not
/// in the set (23.8, rule 2).
///
/// The labels never change after the build, so a copy shares them: a clone costs one pointer. An expression copies
/// the label set of each item of its input, and a Math can hold many copies of a ref at one time (23.23, B3). Thus
/// the label bytes of a run are the label bytes of its queries only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct LabelSet {
    labels: Arc<[(String, String)]>,
}

impl LabelSet {
    /// Makes a label set from a list of names and values. The function leaves out each label with the empty value.
    /// It gives `None` when a name occurs two times.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, String)>) -> Option<LabelSet> {
        let mut labels: Vec<(String, String)> = pairs.into_iter().filter(|(_, value)| !value.is_empty()).collect();
        labels.sort_by(|a, b| a.0.cmp(&b.0));
        if labels.windows(2).any(|w| w[0].0 == w[1].0) {
            return None;
        }
        Some(LabelSet { labels: labels.into() })
    }

    /// Gives the labels, in byte order of the names.
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }

    /// Tells if the set has no label.
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// Gives the value of the label `name`, or `None` when the set has no such label.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.labels.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// A point of a series: a time in epoch milliseconds and a value (23.8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// The time in epoch milliseconds (9.12). It can have a fraction.
    pub time_ms: f64,
    /// The value: a finite number, NaN, +Inf or -Inf (23.8, rule 3).
    pub value: f64,
}

/// An item of a ref of the type `series` (23.8): a label set and its points, with times that increase strictly.
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesItem {
    /// The label set.
    pub labels: LabelSet,
    /// The points, in time order. An item can have no point.
    pub points: Vec<Point>,
}

/// An item of a ref of the type `numbers` (23.8): a label set and one value.
#[derive(Debug, Clone, PartialEq)]
pub struct NumbersItem {
    /// The label set.
    pub labels: LabelSet,
    /// The value. `None` is the value `null`.
    pub value: Option<f64>,
}

/// The value of a cell of a wide field: the Grafana value of 9.12.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WideValue {
    /// No value: no row, a `null` cell, or a column of the kind `null`.
    Null,
    /// A number: the value of a `number` or `number_text` cell (23.11), or a time in epoch milliseconds.
    Number(f64),
    /// The value of a `bool` cell.
    Bool(bool),
}

/// One field of the long-to-wide that is not the time field (9.22, rule 6).
#[derive(Debug, Clone, PartialEq)]
pub struct WideField {
    /// The name of the value field.
    pub name: String,
    /// The name of each label field and the value of the label set, in column order. A `null` value is the empty text.
    pub labels: Vec<(String, String)>,
    /// One value for each time of [`LongToWide::times`].
    pub values: Vec<WideValue>,
}

/// The long-to-wide of 9.22, rules 2 to 7, on one frame.
///
/// The value holds the distinct times, the label sets in their order and the last row of each time and label set. Its
/// memory is linear in the rows of the frame. [`LongToWide::fields`] builds the wide fields one at a time.
#[derive(Debug)]
pub struct LongToWide<'f> {
    frame: &'f Frame,
    time: usize,
    labels: Vec<usize>,
    values: Vec<usize>,
    times: Vec<f64>,
    /// The label values of each label set, in the order of 9.22, rule 6.
    sets: Vec<Vec<&'f str>>,
    /// For each label set of `sets`: the index of each time of the set in `times`, and the last row of this time.
    cells: Vec<Vec<(usize, usize)>>,
}

impl<'f> LongToWide<'f> {
    /// Applies the rules 2 to 7 of 9.22 to a frame.
    ///
    /// The time field is the first column of the kind `time`. The label fields are the columns of the kind `text`.
    /// The value fields are the other columns, except the time field. The function gives `None` when the frame has no
    /// value field: the fields then do not change (9.22, rule 2).
    ///
    /// # Errors
    /// `bad_frame` with [`FrameRule::NoTimeColumn`] when the frame has no column of the kind `time`. `bad_frame` with
    /// [`FrameRule::BadCell`] when a time or a label cell does not have the form of 7.16.
    pub fn new(frame: &'f Frame) -> Result<Option<LongToWide<'f>>, FrameFault> {
        let time = time_column(frame)?;
        let labels = label_columns(frame);
        let values: Vec<usize> = (0..frame.columns.len()).filter(|&i| i != time && !labels.contains(&i)).collect();
        if values.is_empty() {
            return Ok(None);
        }
        // Rule 3: leave out each row with a null time, then sort by time with a stable sort.
        let time_col = &frame.columns[time];
        let mut rows: Vec<(f64, usize)> = Vec::new();
        for row in 0..frame.rows {
            if let Some(t) = time_cell(time_col, row)? {
                rows.push((t, row));
            }
        }
        // No time is NaN (`time_cell`), so the order is total. Two times are one time when they are equal numbers.
        rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
        let mut times: Vec<f64> = Vec::new();
        let mut ids: HashMap<Vec<&'f str>, usize> = HashMap::new();
        let mut sets: Vec<Vec<&'f str>> = Vec::new();
        let mut cells: Vec<Vec<(usize, usize)>> = Vec::new();
        for &(t, row) in &rows {
            // Rule 4: the distinct times, in order.
            if times.last() != Some(&t) {
                times.push(t);
            }
            let at = times.len() - 1;
            // Rule 5: the label set of a row is the values of its label fields. A null value is the empty text.
            let key = labels.iter().map(|&c| label_cell(&frame.columns[c], row)).collect::<Result<Vec<_>, _>>()?;
            let id = match ids.get(&key) {
                Some(&id) => id,
                None => {
                    ids.insert(key.clone(), sets.len());
                    sets.push(key);
                    cells.push(Vec::new());
                    sets.len() - 1
                }
            };
            // Rule 7: the last row of a time and a label set wins. The rows of one time are next to each other.
            let list = &mut cells[id];
            match list.last_mut() {
                Some(last) if last.0 == at => last.1 = row,
                _ => list.push((at, row)),
            }
        }
        // Rule 6: the label sets in the order of their label values, compared by UTF-16 code units, one label field
        // after the other. The order of the rows does not matter.
        let mut order: Vec<usize> = (0..sets.len()).collect();
        order.sort_by(|&a, &b| compare_label_values(&sets[a], &sets[b]));
        let sets = order.iter().map(|&i| std::mem::take(&mut sets[i])).collect();
        let cells = order.iter().map(|&i| std::mem::take(&mut cells[i])).collect();
        Ok(Some(LongToWide { frame, time, labels, values, times, sets, cells }))
    }

    /// Gives the name of the time field.
    pub fn time_name(&self) -> &str {
        &self.frame.columns[self.time].name
    }

    /// Gives the distinct times in epoch milliseconds, in order (9.22, rule 4).
    pub fn times(&self) -> &[f64] {
        &self.times
    }

    /// Gives the number of label sets.
    pub fn label_sets(&self) -> usize {
        self.sets.len()
    }

    /// Gives the number of wide fields: one for each label set and each value field.
    pub fn field_count(&self) -> usize {
        self.sets.len().saturating_mul(self.values.len())
    }

    /// Builds the wide fields one at a time, in the order of 9.22, rule 6: for each label set, one field for each
    /// value field in column order.
    ///
    /// # Errors
    /// An item is `bad_frame` with [`FrameRule::BadCell`] when a value cell does not have the form of 7.16.
    pub fn fields(&self) -> impl Iterator<Item = Result<WideField, FrameFault>> + '_ {
        self.sets.iter().zip(&self.cells).flat_map(move |(set, cells)| {
            self.values.iter().map(move |&value| {
                let column = &self.frame.columns[value];
                let mut values = vec![WideValue::Null; self.times.len()];
                for &(at, row) in cells {
                    values[at] = wide_cell(column, row)?;
                }
                let labels = self
                    .labels
                    .iter()
                    .zip(set)
                    .map(|(&c, v)| (self.frame.columns[c].name.clone(), (*v).to_owned()))
                    .collect();
                Ok(WideField { name: column.name.clone(), labels, values })
            })
        })
    }
}

/// Makes the ref of a query with `format` = `time_series` (23.9).
///
/// # Errors
/// `bad_frame` for a frame that breaks T2, T3 or T4. `too_many_series` or `too_many_cells` when the ref passes a
/// budget (T5, 23.23): the cells of the check are `L x T + L`, with `L` label sets and `T` distinct times.
pub fn series_ref(frame: &Frame, budget: &Budget) -> Result<Vec<SeriesItem>, FrameFault> {
    // T1: a frame with no row gives no item, and Hune does not check its columns.
    if frame.rows == 0 {
        return Ok(Vec::new());
    }
    // T2.
    let time = time_column(frame)?;
    // T3.
    let labels = label_columns(frame);
    distinct_names(frame, &labels)?;
    // T4: exactly one value column, of the kind `number` or `number_text`.
    let values: Vec<usize> = (0..frame.columns.len()).filter(|&i| i != time && !labels.contains(&i)).collect();
    if values.len() != 1 || !is_number_kind(frame.columns[values[0]].kind) {
        return Err(FrameFault::BadFrame(FrameRule::ValueColumns));
    }
    let wide = LongToWide::new(frame)?.ok_or(FrameFault::BadFrame(FrameRule::ValueColumns))?;
    // T5: count the label sets and the distinct times, and check the budgets before the build.
    let l = u64::try_from(wide.label_sets()).unwrap_or(u64::MAX);
    let t = u64::try_from(wide.times().len()).unwrap_or(u64::MAX);
    budget.check(l, l.saturating_mul(t).saturating_add(l))?;
    // T6, T7: each wide field becomes one item. Its points are the cells that are not null.
    let mut items = Vec::with_capacity(wide.label_sets());
    for field in wide.fields() {
        let field = field?;
        let points = wide
            .times()
            .iter()
            .zip(&field.values)
            .filter_map(|(&time_ms, value)| match value {
                WideValue::Number(v) => Some(Point { time_ms, value: *v }),
                WideValue::Null | WideValue::Bool(_) => None,
            })
            .collect();
        items.push(SeriesItem { labels: label_set(field.labels), points });
    }
    Ok(items)
}

/// Makes the ref of a query with `format` = `table` (23.10).
///
/// # Errors
/// `bad_frame` for a frame that breaks B2, B3 or B6. `too_many_series` or `too_many_cells` when the ref passes a
/// budget (B4, 23.23): the rows are the items, and each item is one cell.
pub fn numbers_ref(frame: &Frame, budget: &Budget) -> Result<Vec<NumbersItem>, FrameFault> {
    // B1.
    if frame.rows == 0 {
        return Ok(Vec::new());
    }
    // B2.
    let labels = label_columns(frame);
    distinct_names(frame, &labels)?;
    // B3: one value column of the kind `number` or `number_text`. A `time` column is ignored. A `bool` or a `null`
    // column is a fault.
    let mut value = None;
    for (i, column) in frame.columns.iter().enumerate() {
        match column.kind {
            Kind::Number | Kind::NumberText if value.is_none() => value = Some(i),
            Kind::Number | Kind::NumberText | Kind::Bool | Kind::Null => {
                return Err(FrameFault::BadFrame(FrameRule::ValueColumns));
            }
            Kind::Time | Kind::Text => {}
        }
    }
    let value = value.ok_or(FrameFault::BadFrame(FrameRule::ValueColumns))?;
    // B4: count the rows and check the budgets before the build.
    let n = u64::try_from(frame.rows).unwrap_or(u64::MAX);
    budget.check(n, n)?;
    // B5, B6.
    let mut seen: HashSet<Vec<&str>> = HashSet::with_capacity(frame.rows);
    let mut items = Vec::with_capacity(frame.rows);
    for row in 0..frame.rows {
        let key = labels.iter().map(|&c| label_cell(&frame.columns[c], row)).collect::<Result<Vec<_>, _>>()?;
        let pairs: Vec<(String, String)> =
            labels.iter().zip(&key).map(|(&c, v)| (frame.columns[c].name.clone(), (*v).to_owned())).collect();
        // Two rows have one label set when their label values are equal, with a null as the empty text.
        if !seen.insert(key) {
            return Err(FrameFault::BadFrame(FrameRule::DuplicateLabelSet));
        }
        items.push(NumbersItem { labels: label_set(pairs), value: number_cell(&frame.columns[value], row)? });
    }
    Ok(items)
}

/// The first column of the kind `time` (9.22, rule 1; T2).
fn time_column(frame: &Frame) -> Result<usize, FrameFault> {
    frame.columns.iter().position(|c| c.kind == Kind::Time).ok_or(FrameFault::BadFrame(FrameRule::NoTimeColumn))
}

/// The columns of the kind `text`, in column order (9.22, rule 2; T3; B2).
fn label_columns(frame: &Frame) -> Vec<usize> {
    (0..frame.columns.len()).filter(|&i| frame.columns[i].kind == Kind::Text).collect()
}

/// T3, B2: two label columns with one name are a fault.
fn distinct_names(frame: &Frame, labels: &[usize]) -> Result<(), FrameFault> {
    let mut names = HashSet::with_capacity(labels.len());
    if labels.iter().all(|&c| names.insert(frame.columns[c].name.as_str())) {
        Ok(())
    } else {
        Err(FrameFault::BadFrame(FrameRule::DuplicateLabelName))
    }
}

fn is_number_kind(kind: Kind) -> bool {
    matches!(kind, Kind::Number | Kind::NumberText)
}

/// The label set of a wide field: its labels without each label whose value is the empty text (T7). The names are
/// distinct (T3, B2), so the set always exists.
fn label_set(pairs: Vec<(String, String)>) -> LabelSet {
    LabelSet::from_pairs(pairs).unwrap_or_default()
}

/// Compares two lists of label values as the operator `<` of JavaScript does: by UTF-16 code units, one value after
/// the other (9.22, rule 6). The byte order of UTF-8 gives another order for a character above U+FFFF.
fn compare_label_values(a: &[&str], b: &[&str]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return x.encode_utf16().cmp(y.encode_utf16());
        }
    }
    Ordering::Equal
}

/// The value of a label cell: the text, or the empty text for a null (9.22, rule 5).
fn label_cell(column: &Column, row: usize) -> Result<&str, FrameFault> {
    match column.value(row) {
        Some(FrameValue::Text(text)) => Ok(text),
        Some(FrameValue::Null) => Ok(""),
        _ => Err(FrameFault::BadFrame(FrameRule::BadCell)),
    }
}

/// The value of a `time` cell in epoch milliseconds: the seconds times 1000, as a double (23.11, 9.12). `None` for a
/// null.
fn time_cell(column: &Column, row: usize) -> Result<Option<f64>, FrameFault> {
    match column.value(row) {
        Some(FrameValue::Null) => Ok(None),
        Some(FrameValue::Number(digits)) if is_number_text(digits) => {
            digits.parse::<f64>().map(|s| Some(s * 1000.0)).map_err(|_| FrameFault::BadFrame(FrameRule::BadCell))
        }
        _ => Err(FrameFault::BadFrame(FrameRule::BadCell)),
    }
}

/// The value of a `number` or `number_text` cell (23.11). `None` for a null.
///
/// A `number` cell is a JSON number, or the text `nan`, `inf` or `-inf`. A `number_text` cell is a text of digits,
/// with an optional `-` and an optional fraction: the value is the nearest double, as `parseFloat` gives it. A text
/// outside the range of a double gives +Inf or -Inf.
fn number_cell(column: &Column, row: usize) -> Result<Option<f64>, FrameFault> {
    let bad = FrameFault::BadFrame(FrameRule::BadCell);
    match (column.kind, column.value(row)) {
        (_, Some(FrameValue::Null)) => Ok(None),
        (Kind::Number, Some(FrameValue::Number(digits))) => digits.parse::<f64>().map(Some).map_err(|_| bad),
        (Kind::Number, Some(FrameValue::Text("nan"))) => Ok(Some(f64::NAN)),
        (Kind::Number, Some(FrameValue::Text("inf"))) => Ok(Some(f64::INFINITY)),
        (Kind::Number, Some(FrameValue::Text("-inf"))) => Ok(Some(f64::NEG_INFINITY)),
        (Kind::NumberText, Some(FrameValue::Text(text))) if is_number_text(text) => {
            text.parse::<f64>().map(Some).map_err(|_| bad)
        }
        _ => Err(bad),
    }
}

/// The Grafana value of a cell of a value field (9.12).
fn wide_cell(column: &Column, row: usize) -> Result<WideValue, FrameFault> {
    let number = |v: Option<f64>| v.map_or(WideValue::Null, WideValue::Number);
    match column.kind {
        Kind::Time => time_cell(column, row).map(number),
        Kind::Number | Kind::NumberText => number_cell(column, row).map(number),
        Kind::Bool => match column.value(row) {
            Some(FrameValue::Bool(b)) => Ok(WideValue::Bool(b)),
            Some(FrameValue::Null) => Ok(WideValue::Null),
            _ => Err(FrameFault::BadFrame(FrameRule::BadCell)),
        },
        Kind::Null => Ok(WideValue::Null),
        Kind::Text => Err(FrameFault::BadFrame(FrameRule::BadCell)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FrameBuilder, FrameStats};

    fn frame(names: &[&str], types: &[&str], rows: &[&str]) -> Frame {
        let mut b = FrameBuilder::new(
            names.iter().map(|s| (*s).to_owned()).collect(),
            types.iter().map(|s| (*s).to_owned()).collect(),
        )
        .unwrap();
        for r in rows {
            b.push_row(r).unwrap();
        }
        b.finish("q".to_owned(), FrameStats::default())
    }

    fn budget(max_series: u64, max_cells: u64, cells_before: u64) -> Budget {
        Budget { max_series, max_cells, cells_before }
    }

    const BIG: Budget = Budget { max_series: 10_000, max_cells: 100_000_000, cells_before: 0 };

    #[test]
    fn the_series_budget_holds_the_count_that_equals_the_key() {
        // AL-G42 and AL-G47: 3 label sets with max_series = 2 is a fault, 2 label sets is not.
        let three = frame(
            &["t", "host", "v"],
            &["DateTime", "String", "Float64"],
            &[r#"[0,"a",1]"#, r#"[0,"b",2]"#, r#"[0,"c",3]"#],
        );
        assert_eq!(series_ref(&three, &budget(2, 1000, 0)), Err(FrameFault::TooManySeries));
        let two = frame(&["t", "host", "v"], &["DateTime", "String", "Float64"], &[r#"[0,"a",1]"#, r#"[0,"b",2]"#]);
        assert_eq!(series_ref(&two, &budget(2, 1000, 0)).unwrap().len(), 2);
    }

    #[test]
    fn the_cell_budget_counts_l_times_t_plus_l_and_the_cells_before() {
        // 2 label sets and 3 times: 2 x 3 + 2 = 8 cells, with one null cell. The check uses 8.
        let f = frame(
            &["t", "host", "v"],
            &["DateTime", "String", "Float64"],
            &[r#"[0,"a",1]"#, r#"[60,"a",2]"#, r#"[120,"a",3]"#, r#"[0,"b",4]"#, r#"[60,"b",null]"#],
        );
        assert_eq!(series_ref(&f, &budget(10, 1000, 992)).unwrap().len(), 2);
        assert_eq!(series_ref(&f, &budget(10, 1000, 993)), Err(FrameFault::TooManyCells));
        // A table: one cell for each row.
        let table = frame(&["host", "v"], &["String", "Float64"], &[r#"["a",1]"#, r#"["b",2]"#]);
        assert_eq!(numbers_ref(&table, &budget(10, 1000, 998)).unwrap().len(), 2);
        assert_eq!(numbers_ref(&table, &budget(10, 1000, 999)), Err(FrameFault::TooManyCells));
        assert_eq!(numbers_ref(&table, &budget(1, 1000, 0)), Err(FrameFault::TooManySeries));
    }

    #[test]
    fn the_budgets_come_after_the_frame_rules_and_before_the_label_sets_of_a_table() {
        // T4 comes before T5: a frame with two value columns is bad_frame, also with a small budget.
        let f = frame(&["t", "a", "b"], &["DateTime", "Float64", "Float64"], &["[0,1,2]", "[60,1,2]"]);
        assert_eq!(series_ref(&f, &budget(1, 1000, 999)), Err(FrameFault::BadFrame(FrameRule::ValueColumns)));
        // B4 comes before B6: three rows with one label set and max_series = 2 is too_many_series.
        let t = frame(&["host", "v"], &["String", "Float64"], &[r#"["a",1]"#, r#"["a",2]"#, r#"["a",3]"#]);
        assert_eq!(numbers_ref(&t, &budget(2, 1000, 0)), Err(FrameFault::TooManySeries));
        assert_eq!(numbers_ref(&t, &BIG), Err(FrameFault::BadFrame(FrameRule::DuplicateLabelSet)));
    }

    #[test]
    fn the_rows_with_a_null_time_are_out_and_a_frame_of_null_times_has_no_item() {
        let f = frame(&["t", "v"], &["DateTime", "Float64"], &["[null,1]", "[null,2]"]);
        assert_eq!(series_ref(&f, &budget(1, 1000, 1000)).unwrap(), Vec::new());
    }

    #[test]
    fn the_run_codes() {
        assert_eq!(FrameFault::BadFrame(FrameRule::BadCell).code(), "bad_frame");
        assert_eq!(FrameFault::TooManySeries.code(), "too_many_series");
        assert_eq!(FrameFault::TooManyCells.code(), "too_many_cells");
    }

    #[test]
    fn a_label_set_has_its_labels_in_byte_order_and_no_empty_value() {
        let set = LabelSet::from_pairs([
            ("host".into(), "x".into()),
            ("Host".into(), "y".into()),
            ("dc".into(), String::new()),
        ])
        .unwrap();
        assert_eq!(set.labels(), [("Host".to_owned(), "y".to_owned()), ("host".to_owned(), "x".to_owned())]);
        assert_eq!(set.get("host"), Some("x"));
        assert_eq!(set.get("dc"), None);
        assert!(LabelSet::from_pairs([("a".into(), "1".into()), ("a".into(), "2".into())]).is_none());
        assert!(LabelSet::from_pairs(Vec::new()).unwrap().is_empty());
    }

    #[test]
    fn a_cell_with_a_wrong_form_is_bad_frame() {
        // `push_cells` does not check the cells: a builder bug would give such a cell.
        let mut b =
            FrameBuilder::new(vec!["t".into(), "v".into()], vec!["DateTime".into(), "Decimal(10, 2)".into()]).unwrap();
        b.push_cells([Some("0"), Some("1e5")]).unwrap();
        let f = b.finish("q".into(), FrameStats::default());
        assert_eq!(series_ref(&f, &BIG), Err(FrameFault::BadFrame(FrameRule::BadCell)));
        let mut b = FrameBuilder::new(vec!["t".into(), "v".into()], vec!["DateTime".into(), "Float64".into()]).unwrap();
        b.push_cells([Some("nan"), Some("1")]).unwrap();
        let f = b.finish("q".into(), FrameStats::default());
        assert_eq!(series_ref(&f, &BIG), Err(FrameFault::BadFrame(FrameRule::BadCell)));
    }

    #[test]
    fn equal_times_keep_the_row_order_and_minus_zero_is_zero() {
        // The rows of one time keep their order, so the last row wins (9.22, rule 7). -0 and 0 are one time.
        let f = frame(&["t", "v"], &["DateTime", "Float64"], &["[0,1]", r#"["-0",2]"#, "[0,3]"]);
        let items = series_ref(&f, &BIG).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].points, [Point { time_ms: 0.0, value: 3.0 }]);
    }
}

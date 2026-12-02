// SPDX-License-Identifier: MIT OR Apache-2.0
//! The evaluator of a Math tree (23.15, 23.17).
//!
//! The tree comes from the parser of [`crate::alert::math`]: this module has no second parser. A value is a scalar,
//! a `numbers` value or a `series` value (23.15). The rules M1 to M5 give the arithmetic, and the rules J1 to J9 give
//! the join of the labels of two operands with items.
//!
//! The join finds its matches with a map of the label values, so one operation is linear in the items and the points
//! of its operands. A result has at most as many items as its larger operand, and each item at most as many points
//! as an item of an operand. A `$REF` reads the ref of the run with no copy.
//!
//! The run holds each value that the evaluation makes until the operation that reads it ends (23.23, B3). `**` nests
//! to the right with no `(`, so a text of 256 tokens can hold 51 copies of a ref at one time. Thus the evaluator counts
//! the cells of each value that it holds, and it checks them against the room of the budget before it builds a value
//! (B4). A copy of an item shares its label set, so a value holds no label bytes of its own.

use super::{RefValue, count};
use crate::alert::frame::{LabelSet, NumbersItem, Point, SeriesItem};
use crate::alert::math::{BinaryOp, Function, Node, UnaryOp};
use std::borrow::Cow;
use std::collections::HashMap;

/// The fault of the evaluation of a Math tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalFault {
    /// `label_join_ambiguous`: an operand of a join has items with different label names (J4).
    LabelJoinAmbiguous,
    /// `too_many_cells`: the values that the evaluation holds at one time pass the room of `alerting.max_cells`
    /// (23.23, B3 and B4).
    TooManyCells,
    /// The tree names a ref that the run does not hold, or its value is a scalar. The checks at save refuse both
    /// (23.16, rules 4 and 5), so a valid alert never gives this fault: the run gives `internal_error`.
    Internal,
}

/// A value of 23.15. A `$REF` borrows the ref of the run. An operation makes an owned value.
#[derive(Debug)]
enum Val<'r> {
    Scalar(f64),
    Numbers(Cow<'r, [NumbersItem]>),
    Series(Cow<'r, [SeriesItem]>),
}

/// Evaluates a Math tree. `lookup` gives the value of a ref of the run. `room` is the count of cells that the
/// evaluation can hold at one time: `alerting.max_cells` less the cells of the refs of the run (23.23, B4).
///
/// # Errors
/// The first fault in the order of the evaluation: the left operand, then the right operand, then the operation.
/// [`EvalFault::LabelJoinAmbiguous`] at a join that breaks J4. [`EvalFault::TooManyCells`] before the build of a
/// value that takes the cells that the evaluation holds above `room`. [`EvalFault::Internal`] for a name that
/// `lookup` does not know, and for a tree whose value is a scalar.
pub fn evaluate<'r>(
    root: &Node,
    lookup: &dyn Fn(&str) -> Option<&'r RefValue>,
    room: u64,
) -> Result<RefValue, EvalFault> {
    let mut cells = Cells { room, held: 0 };
    match eval(root, lookup, &mut cells)? {
        Val::Scalar(_) => Err(EvalFault::Internal),
        Val::Numbers(items) => Ok(RefValue::Numbers(owned(items, &mut cells)?)),
        Val::Series(items) => Ok(RefValue::Series(owned(items, &mut cells)?)),
    }
}

/// The cells that the evaluation holds, and the most that it can hold (23.23, B3).
struct Cells {
    room: u64,
    held: u64,
}

impl Cells {
    /// Takes the cells of a value before its build.
    fn take(&mut self, n: u64) -> Result<(), EvalFault> {
        let held = self.held.saturating_add(n);
        if held > self.room {
            return Err(EvalFault::TooManyCells);
        }
        self.held = held;
        Ok(())
    }

    /// Gives back the cells of the values that an operation read, after it built its result.
    fn give(&mut self, n: u64) {
        self.held = self.held.saturating_sub(n);
    }
}

/// The cells of `numbers` items: 1 for each item (B3).
fn numbers_cells(items: &[NumbersItem]) -> u64 {
    count(items.len())
}

/// The cells of `series` items: 1 for each item and 1 for each point (B3).
fn series_cells(items: &[SeriesItem]) -> u64 {
    items.iter().fold(count(items.len()), |sum, item| sum.saturating_add(count(item.points.len())))
}

/// The cells that the evaluation holds for a value: none for a scalar and for a ref of the run, which the run holds.
fn held(v: &Val<'_>) -> u64 {
    match v {
        Val::Numbers(Cow::Owned(items)) => numbers_cells(items),
        Val::Series(Cow::Owned(items)) => series_cells(items),
        Val::Scalar(_) | Val::Numbers(Cow::Borrowed(_)) | Val::Series(Cow::Borrowed(_)) => 0,
    }
}

/// Items that the evaluation can change. A ref of the run gives a copy, and the copy takes its cells first.
trait Cellular: Clone {
    fn cells(items: &[Self]) -> u64;
}

impl Cellular for NumbersItem {
    fn cells(items: &[Self]) -> u64 {
        numbers_cells(items)
    }
}

impl Cellular for SeriesItem {
    fn cells(items: &[Self]) -> u64 {
        series_cells(items)
    }
}

fn owned<T: Cellular>(items: Cow<'_, [T]>, cells: &mut Cells) -> Result<Vec<T>, EvalFault> {
    match items {
        Cow::Owned(items) => Ok(items),
        Cow::Borrowed(items) => {
            cells.take(T::cells(items))?;
            Ok(items.to_vec())
        }
    }
}

fn eval<'r>(
    node: &Node,
    lookup: &dyn Fn(&str) -> Option<&'r RefValue>,
    cells: &mut Cells,
) -> Result<Val<'r>, EvalFault> {
    Ok(match node {
        Node::Number(v) => Val::Scalar(*v),
        Node::Ref(r) => match lookup(&r.name).ok_or(EvalFault::Internal)? {
            RefValue::Numbers(items) => Val::Numbers(Cow::Borrowed(items)),
            RefValue::Series(items) => Val::Series(Cow::Borrowed(items)),
        },
        Node::Unary(op, a) => {
            let op = *op;
            map_values(eval(a, lookup, cells)?, |x| unary(op, x), None, cells)?
        }
        Node::Call(f, a) => {
            let f = *f;
            map_values(eval(a, lookup, cells)?, |x| call(f, x), call_null(f), cells)?
        }
        Node::Binary(op, l, r) => {
            let left = eval(l, lookup, cells)?;
            let right = eval(r, lookup, cells)?;
            binary(*op, left, right, cells)?
        }
    })
}

/// 1 for `true`, 0 for `false` (23.15).
fn truth(c: bool) -> f64 {
    if c { 1.0 } else { 0.0 }
}

/// A unary operator on a value that is not `null` (precedence 7).
fn unary(op: UnaryOp, x: f64) -> f64 {
    match op {
        UnaryOp::Neg => -x,
        // `!x` is 1 when `x` is 0, else 0. NaN is true (M3), so `!NaN` is 0.
        UnaryOp::Not => truth(x == 0.0),
    }
}

/// A function of 23.17 on a value that is not `null`.
fn call(f: Function, x: f64) -> f64 {
    match f {
        Function::Abs => x.abs(),
        Function::Ceil => x.ceil(),
        Function::Floor => x.floor(),
        // A half goes away from zero, and the result is exact: round(0.49999999999999994) is 0.
        Function::Round => x.round(),
        // log(0) is -Inf, and a negative value or -Inf gives NaN.
        Function::Log => x.ln(),
        Function::IsNan => truth(x.is_nan()),
        Function::IsInf => truth(x.is_infinite()),
        Function::IsNull => 0.0,
        Function::IsNumber => truth(x.is_finite()),
    }
}

/// A function of 23.17 on `null`: `null`, except the four `is_` functions (M4).
fn call_null(f: Function) -> Option<f64> {
    match f {
        Function::IsNan | Function::IsInf | Function::IsNumber => Some(0.0),
        Function::IsNull => Some(1.0),
        Function::Abs | Function::Ceil | Function::Floor | Function::Round | Function::Log => None,
    }
}

/// A binary operator on two values that are not `null` (M1, M2, M3, M5).
fn apply(op: BinaryOp, a: f64, b: f64) -> f64 {
    match op {
        // A value that is not 0 is true, NaN included (M3).
        BinaryOp::Or => truth(a != 0.0 || b != 0.0),
        BinaryOp::And => truth(a != 0.0 && b != 0.0),
        // The comparisons of IEEE 754: NaN gives 0, except `!=`, and -0 == 0 (M2).
        BinaryOp::Eq => truth(a == b),
        BinaryOp::Ne => truth(a != b),
        BinaryOp::Lt => truth(a < b),
        BinaryOp::Le => truth(a <= b),
        BinaryOp::Gt => truth(a > b),
        BinaryOp::Ge => truth(a >= b),
        BinaryOp::Add => a + b,
        BinaryOp::Sub => a - b,
        BinaryOp::Mul => a * b,
        BinaryOp::Div => a / b,
        // The remainder of the truncated division (fmod): its sign is the sign of the left operand.
        BinaryOp::Rem => a % b,
        // The function `pow` of C99, annex F (M5).
        BinaryOp::Pow => a.powf(b),
    }
}

/// A binary operator on two values that can be `null`: a `null` operand gives `null` (M4).
fn apply_opt(op: BinaryOp, a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(apply(op, a?, b?))
}

/// A unary operator or a function on each value or each point (J9). `null` gives `on_null`. The labels and the order
/// do not change. A point is never `null`, and the result of an operation on a point is never `null`, so a series
/// keeps each point. A value that the evaluation holds changes in place, and a ref of the run gives a copy.
fn map_values<'r>(
    v: Val<'r>,
    g: impl Fn(f64) -> f64,
    on_null: Option<f64>,
    cells: &mut Cells,
) -> Result<Val<'r>, EvalFault> {
    Ok(match v {
        Val::Scalar(x) => Val::Scalar(g(x)),
        Val::Numbers(items) => {
            let mut items = owned(items, cells)?;
            for item in &mut items {
                item.value = item.value.map_or(on_null, |x| Some(g(x)));
            }
            Val::Numbers(Cow::Owned(items))
        }
        Val::Series(items) => {
            let mut items = owned(items, cells)?;
            for p in items.iter_mut().flat_map(|item| item.points.iter_mut()) {
                p.value = g(p.value);
            }
            Val::Series(Cow::Owned(items))
        }
    })
}

/// A binary operator on two values (J1 to J8). A join takes the cells of its result before the build, and gives back
/// the cells of its operands after it.
fn binary<'r>(op: BinaryOp, left: Val<'r>, right: Val<'r>, cells: &mut Cells) -> Result<Val<'r>, EvalFault> {
    let operands = held(&left).saturating_add(held(&right));
    let out = match (left, right) {
        // J1.
        (Val::Scalar(a), Val::Scalar(b)) => Val::Scalar(apply(op, a, b)),
        // J2: a scalar applies to each value or each point. The result holds the cells of the operand.
        (Val::Scalar(a), Val::Numbers(ys)) => {
            return Ok(Val::Numbers(numbers_with(owned(ys, cells)?, |y| apply_opt(op, Some(a), y))));
        }
        (Val::Numbers(xs), Val::Scalar(b)) => {
            return Ok(Val::Numbers(numbers_with(owned(xs, cells)?, |x| apply_opt(op, x, Some(b)))));
        }
        (Val::Scalar(a), Val::Series(ys)) => {
            return Ok(Val::Series(series_with(owned(ys, cells)?, |y| apply(op, a, y))));
        }
        (Val::Series(xs), Val::Scalar(b)) => {
            return Ok(Val::Series(series_with(owned(xs, cells)?, |x| apply(op, x, b))));
        }
        // J3 to J8: two operands with items.
        (Val::Numbers(xs), Val::Numbers(ys)) => {
            let plan = join_plan(&labels_of(&xs, |i| &i.labels), &labels_of(&ys, |i| &i.labels))?;
            cells.take(count(plan.len()))?;
            let items = plan
                .iter()
                .map(|m| NumbersItem {
                    labels: m.labels(&xs[m.x].labels, &ys[m.y].labels),
                    value: apply_opt(op, xs[m.x].value, ys[m.y].value),
                })
                .collect();
            Val::Numbers(Cow::Owned(items))
        }
        (Val::Numbers(xs), Val::Series(ys)) => {
            let plan = join_plan(&labels_of(&xs, |i| &i.labels), &labels_of(&ys, |i| &i.labels))?;
            // A `null` value gives `null` for each point, and the item keeps no point (M4).
            let size = |m: &Match| if xs[m.x].value.is_some() { ys[m.y].points.len() } else { 0 };
            cells.take(plan.iter().fold(count(plan.len()), |sum, m| sum.saturating_add(count(size(m)))))?;
            let items = plan
                .iter()
                .map(|m| SeriesItem {
                    labels: m.labels(&xs[m.x].labels, &ys[m.y].labels),
                    points: points_with(&ys[m.y].points, xs[m.x].value, |x, y| apply(op, x, y)),
                })
                .collect();
            Val::Series(Cow::Owned(items))
        }
        (Val::Series(xs), Val::Numbers(ys)) => {
            let plan = join_plan(&labels_of(&xs, |i| &i.labels), &labels_of(&ys, |i| &i.labels))?;
            let size = |m: &Match| if ys[m.y].value.is_some() { xs[m.x].points.len() } else { 0 };
            cells.take(plan.iter().fold(count(plan.len()), |sum, m| sum.saturating_add(count(size(m)))))?;
            let items = plan
                .iter()
                .map(|m| SeriesItem {
                    labels: m.labels(&xs[m.x].labels, &ys[m.y].labels),
                    points: points_with(&xs[m.x].points, ys[m.y].value, |y, x| apply(op, x, y)),
                })
                .collect();
            Val::Series(Cow::Owned(items))
        }
        (Val::Series(xs), Val::Series(ys)) => {
            let plan = join_plan(&labels_of(&xs, |i| &i.labels), &labels_of(&ys, |i| &i.labels))?;
            let sizes: Vec<usize> = plan.iter().map(|m| common_count(&xs[m.x].points, &ys[m.y].points)).collect();
            cells.take(sizes.iter().fold(count(plan.len()), |sum, &n| sum.saturating_add(count(n))))?;
            let items = plan
                .iter()
                .zip(&sizes)
                .map(|(m, &n)| SeriesItem {
                    labels: m.labels(&xs[m.x].labels, &ys[m.y].labels),
                    points: common_times(op, &xs[m.x].points, &ys[m.y].points, n),
                })
                .collect();
            Val::Series(Cow::Owned(items))
        }
    };
    cells.give(operands);
    Ok(out)
}

/// Applies `g` to each value of a `numbers` value. The labels and the order do not change.
fn numbers_with<'r>(mut items: Vec<NumbersItem>, g: impl Fn(Option<f64>) -> Option<f64>) -> Cow<'r, [NumbersItem]> {
    for item in &mut items {
        item.value = g(item.value);
    }
    Cow::Owned(items)
}

/// Applies `g` to each point of a `series` value. The labels, the times and the order do not change.
fn series_with<'r>(mut items: Vec<SeriesItem>, g: impl Fn(f64) -> f64) -> Cow<'r, [SeriesItem]> {
    for p in items.iter_mut().flat_map(|item| item.points.iter_mut()) {
        p.value = g(p.value);
    }
    Cow::Owned(items)
}

/// Applies `g` to the value of a `numbers` item and each point of a `series` item. A `null` value gives `null` for
/// each point, so the result has no point (M4).
fn points_with(points: &[Point], value: Option<f64>, g: impl Fn(f64, f64) -> f64) -> Vec<Point> {
    match value {
        None => Vec::new(),
        Some(v) => points.iter().map(|p| Point { time_ms: p.time_ms, value: g(v, p.value) }).collect(),
    }
}

/// Calls `on_common` for each time that both items have, in time order. The times of an item increase strictly, so
/// one pass over both lists is enough. Two times are one time when they are equal numbers.
fn each_common(xs: &[Point], ys: &[Point], mut on_common: impl FnMut(Point, Point)) {
    let (mut i, mut j) = (0, 0);
    while i < xs.len() && j < ys.len() {
        let (x, y) = (xs[i], ys[j]);
        if x.time_ms < y.time_ms {
            i += 1;
        } else if y.time_ms < x.time_ms {
            j += 1;
        } else {
            on_common(x, y);
            i += 1;
            j += 1;
        }
    }
}

/// The count of the times that both items have: the points of the result of J7.
fn common_count(xs: &[Point], ys: &[Point]) -> usize {
    let mut n = 0;
    each_common(xs, ys, |_, _| n += 1);
    n
}

/// J7 for two series: one point for each time that both items have, in time order. `n` is the count of these times.
fn common_times(op: BinaryOp, xs: &[Point], ys: &[Point], n: usize) -> Vec<Point> {
    let mut out = Vec::with_capacity(n);
    each_common(xs, ys, |x, y| out.push(Point { time_ms: x.time_ms, value: apply(op, x.value, y.value) }));
    out
}

fn labels_of<T>(items: &[T], f: impl Fn(&T) -> &LabelSet) -> Vec<&LabelSet> {
    items.iter().map(f).collect()
}

/// The label set of the result of a match (the table of 23.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The set of the left item.
    X,
    /// The set of the right item.
    Y,
    /// The empty set (J6).
    Empty,
}

/// A match of J5: an item of each operand and the label set of the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Match {
    x: usize,
    y: usize,
    side: Side,
}

impl Match {
    fn labels(&self, x: &LabelSet, y: &LabelSet) -> LabelSet {
        match self.side {
            Side::X => x.clone(),
            Side::Y => y.clone(),
            Side::Empty => LabelSet::default(),
        }
    }
}

/// Tells if two label sets have the same names.
fn same_names(a: &LabelSet, b: &LabelSet) -> bool {
    a.labels().len() == b.labels().len() && a.labels().iter().zip(b.labels()).all(|(p, q)| p.0 == q.0)
}

/// Tells if `big` holds each label of `small`: the same name with the same value.
fn holds(big: &LabelSet, small: &LabelSet) -> bool {
    small.labels().iter().all(|(n, v)| big.get(n) == Some(v.as_str()))
}

/// The match of two items, with the table of 23.15. `None` when they do not match.
fn pair_match(x: &LabelSet, y: &LabelSet) -> Option<Side> {
    if y.is_empty() || holds(x, y) {
        // Equal, `y` empty, or `x` holds each label of `y`: the set of `x`.
        Some(Side::X)
    } else if x.is_empty() || holds(y, x) {
        Some(Side::Y)
    } else {
        None
    }
}

/// The values of the labels of `set` whose names are in `names`, in name order. The labels of a set are in byte
/// order of the names (23.8), and `names` is in this order too, so one pass is enough.
fn values_at<'a>(set: &'a LabelSet, names: &[&str]) -> Option<Vec<&'a str>> {
    let mut out = Vec::with_capacity(names.len());
    let mut labels = set.labels().iter();
    for &name in names {
        let value = labels.find(|(n, _)| n.as_str() == name)?;
        out.push(value.1.as_str());
    }
    Some(out)
}

/// Tells if each name of `a` is a name of `b`. Both lists are in byte order.
fn is_subset(a: &[&str], b: &[&str]) -> bool {
    let mut rest = b.iter();
    a.iter().all(|n| rest.any(|m| m == n))
}

/// The matches of J3 to J6, in the order of J5: each item `x` of the left operand in order, then each item `y` of the
/// right operand in order.
///
/// After J4, the items of each operand with two items or more have one set of names, so a map of the label values
/// finds the matches of each item in one look. A result never has two items with one label set.
fn join_plan(xs: &[&LabelSet], ys: &[&LabelSet]) -> Result<Vec<Match>, EvalFault> {
    // J3: when one operand has no item, the result has no item.
    if xs.is_empty() || ys.is_empty() {
        return Ok(Vec::new());
    }
    // J4: an operand with two items or more has one set of names, except when the other operand is one item with
    // the empty label set.
    let x_unit = xs.len() == 1 && xs[0].is_empty();
    let y_unit = ys.len() == 1 && ys[0].is_empty();
    let uniform = |sets: &[&LabelSet]| sets.iter().all(|s| same_names(s, sets[0]));
    if (!y_unit && !uniform(xs)) || (!x_unit && !uniform(ys)) {
        return Err(EvalFault::LabelJoinAmbiguous);
    }
    // The one item with no labels joins each item of the other operand.
    if y_unit {
        return Ok((0..xs.len()).map(|x| Match { x, y: 0, side: Side::X }).collect());
    }
    if x_unit {
        return Ok((0..ys.len()).map(|y| Match { x: 0, y, side: Side::Y }).collect());
    }
    // J6: one item on each side and no match give one match with the empty label set.
    if xs.len() == 1 && ys.len() == 1 {
        return Ok(vec![Match { x: 0, y: 0, side: pair_match(xs[0], ys[0]).unwrap_or(Side::Empty) }]);
    }
    let names = |s: &LabelSet| -> Vec<String> { s.labels().iter().map(|(n, _)| n.clone()).collect() };
    let nx = names(xs[0]);
    let ny = names(ys[0]);
    let nx: Vec<&str> = nx.iter().map(String::as_str).collect();
    let ny: Vec<&str> = ny.iter().map(String::as_str).collect();
    let mut plan = Vec::new();
    if is_subset(&ny, &nx) {
        // Each `y` has the names of `x` or fewer: `x` matches the one `y` whose values are the values of `x` at the
        // names of `y`. The set of `x` is the result.
        let map: HashMap<Vec<&str>, usize> =
            ys.iter().enumerate().filter_map(|(j, y)| values_at(y, &ny).map(|v| (v, j))).collect();
        for (i, x) in xs.iter().enumerate() {
            if let Some(&j) = values_at(x, &ny).and_then(|v| map.get(&v)) {
                plan.push(Match { x: i, y: j, side: Side::X });
            }
        }
    } else if is_subset(&nx, &ny) {
        // Each `y` has more names than `x`: `x` matches each `y` whose values at the names of `x` are the values of
        // `x`, in the order of the `y`. The set of `y` is the result.
        let mut map: HashMap<Vec<&str>, Vec<usize>> = HashMap::new();
        for (j, y) in ys.iter().enumerate() {
            if let Some(v) = values_at(y, &nx) {
                map.entry(v).or_default().push(j);
            }
        }
        for (i, x) in xs.iter().enumerate() {
            let found = values_at(x, &nx).and_then(|v| map.get(&v));
            for &j in found.into_iter().flatten() {
                plan.push(Match { x: i, y: j, side: Side::Y });
            }
        }
    }
    // Else the names differ and no set is empty: no item matches.
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::math::parse;

    fn set(pairs: &[(&str, &str)]) -> LabelSet {
        LabelSet::from_pairs(pairs.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))).unwrap()
    }

    /// The labels of an item of a test: names and values.
    type Labels<'a> = &'a [(&'a str, &'a str)];

    fn numbers(items: &[(Labels<'_>, Option<f64>)]) -> RefValue {
        RefValue::Numbers(items.iter().map(|(l, value)| NumbersItem { labels: set(l), value: *value }).collect())
    }

    fn run(text: &str, refs: &[(&str, RefValue)]) -> Result<RefValue, EvalFault> {
        let tree = parse(text).unwrap();
        evaluate(&tree.root, &|name| refs.iter().find(|(n, _)| *n == name).map(|(_, v)| v), u64::MAX)
    }

    fn values(v: &RefValue) -> Vec<Option<f64>> {
        match v {
            RefValue::Numbers(items) => items.iter().map(|i| i.value).collect(),
            RefValue::Series(_) => panic!("a series"),
        }
    }

    #[test]
    fn the_precedence_examples_of_23_15() {
        let b = numbers(&[(&[], Some(3.0))]);
        assert_eq!(values(&run("-$B ** 2", &[("B", b.clone())]).unwrap()), [Some(-9.0)]);
        assert_eq!(values(&run("$B ** 3 ** 2", &[("B", b.clone())]).unwrap()), [Some(3f64.powf(9.0))]);
        assert_eq!(values(&run("$B == 1 < 2", &[("B", b.clone())]).unwrap()), [Some(0.0)]);
        assert_eq!(values(&run("2 * $B % 3", &[("B", b)]).unwrap()), [Some(0.0)]);
    }

    #[test]
    fn null_goes_through_each_operator_except_the_is_functions() {
        let b = numbers(&[(&[], None)]);
        for text in ["$B + 1", "-$B", "!$B", "$B && 0", "$B || 1", "abs($B)", "log($B)", "$B ** 0", "1 ** $B"] {
            assert_eq!(values(&run(text, &[("B", b.clone())]).unwrap()), [None], "{text}");
        }
        let want = [("is_nan($B)", 0.0), ("is_inf($B)", 0.0), ("is_null($B)", 1.0), ("is_number($B)", 0.0)];
        for (text, v) in want {
            assert_eq!(values(&run(text, &[("B", b.clone())]).unwrap()), [Some(v)], "{text}");
        }
    }

    #[test]
    fn a_scalar_root_and_an_unknown_ref_are_internal() {
        assert_eq!(run("$Z + 1", &[]), Err(EvalFault::Internal));
        let tree = parse("$A").unwrap();
        let constant = Node::Binary(BinaryOp::Add, Box::new(Node::Number(1.0)), Box::new(Node::Number(2.0)));
        assert_eq!(evaluate(&constant, &|_| None, u64::MAX), Err(EvalFault::Internal));
        assert!(evaluate(&tree.root, &|_| None, u64::MAX).is_err());
    }

    #[test]
    fn the_match_table_of_23_15() {
        let a = set(&[("host", "a")]);
        let a_dc = set(&[("dc", "x"), ("host", "a")]);
        let b = set(&[("host", "b")]);
        let dc = set(&[("dc", "x")]);
        let none = LabelSet::default();
        assert_eq!(pair_match(&a, &a), Some(Side::X));
        assert_eq!(pair_match(&a, &none), Some(Side::X));
        assert_eq!(pair_match(&none, &a), Some(Side::Y));
        assert_eq!(pair_match(&a, &b), None);
        assert_eq!(pair_match(&a_dc, &a), Some(Side::X));
        assert_eq!(pair_match(&a, &a_dc), Some(Side::Y));
        assert_eq!(pair_match(&a, &dc), None);
    }

    #[test]
    fn j3_comes_before_j4() {
        // The left operand has two items with different names, and the right operand has no item: no item.
        let x = numbers(&[(&[("host", "a")], Some(1.0)), (&[("dc", "x")], Some(2.0))]);
        let y = RefValue::Numbers(Vec::new());
        assert_eq!(run("$X + $Y", &[("X", x.clone()), ("Y", y)]).unwrap(), RefValue::Numbers(Vec::new()));
        let one = numbers(&[(&[("host", "a")], Some(1.0))]);
        assert_eq!(run("$X + $Y", &[("X", x), ("Y", one)]), Err(EvalFault::LabelJoinAmbiguous));
    }

    #[test]
    fn a_series_with_a_numbers_value_keeps_the_order_of_the_operands() {
        let s = RefValue::Series(vec![SeriesItem {
            labels: set(&[("host", "a")]),
            points: vec![Point { time_ms: 0.0, value: 8.0 }, Point { time_ms: 60_000.0, value: 2.0 }],
        }]);
        let n = numbers(&[(&[("host", "a")], Some(4.0))]);
        let RefValue::Series(left) = run("$S / $N", &[("S", s.clone()), ("N", n.clone())]).unwrap() else { panic!() };
        assert_eq!(left[0].points.iter().map(|p| p.value).collect::<Vec<_>>(), [2.0, 0.5]);
        let RefValue::Series(right) = run("$N / $S", &[("S", s), ("N", n)]).unwrap() else { panic!() };
        assert_eq!(right[0].points.iter().map(|p| p.value).collect::<Vec<_>>(), [0.5, 2.0]);
    }

    #[test]
    fn a_larger_operand_bounds_the_result() {
        // y holds each label of x: each x matches the y with its values, in the order of y.
        let x = numbers(&[(&[("host", "b")], Some(1.0)), (&[("host", "a")], Some(2.0))]);
        let y = numbers(&[
            (&[("dc", "1"), ("host", "a")], Some(10.0)),
            (&[("dc", "2"), ("host", "b")], Some(20.0)),
            (&[("dc", "3"), ("host", "a")], Some(30.0)),
            (&[("dc", "4"), ("host", "c")], Some(40.0)),
        ]);
        let out = run("$X + $Y", &[("X", x), ("Y", y)]).unwrap();
        assert_eq!(values(&out), [Some(21.0), Some(12.0), Some(32.0)]);
        let RefValue::Numbers(items) = out else { panic!() };
        assert_eq!(items[0].labels, set(&[("dc", "2"), ("host", "b")]));
    }
}

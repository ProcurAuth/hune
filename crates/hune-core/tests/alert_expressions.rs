// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expressions of an alert: the vectors AL-G of 23.28 in their file of 32.3, and the class of a run (24.5).
//!
//! Each case of `AL-G-expressions.json` gives its input refs in ref order: a ref as items, or the frame of a query
//! with its format. Then it gives the expressions, and the items of the last ref or the class, the code and the ref
//! of the run. A case with no member `keys` uses the reference values of 29.4: `alerting.max_series` = 1000 and
//! `alerting.max_cells` = 1000000. The test fails on a member that it does not know and on a case with no expected
//! member (32.3, item 4). NaN, +Inf and -Inf are the texts `"nan"`, `"inf"` and `"-inf"`, and a number compares by the
//! bits of its double (32.3, item 2).
//!
//! The tests of [`evaluate`] run the worked example of 22.23 with frames: the first fault in ref order, no data, the
//! run deadline, and the budgets of 23.23.

use hune_core::alert::expr::{Budgets, ConditionItem, Evaluation, Outcome, RefValue, RunCode, RunFault, evaluate};
use hune_core::alert::frame::{LabelSet, NumbersItem, Point, SeriesItem};
use hune_core::alert::{
    Alert, DurationText, Expression, ExpressionBody, Level, LevelIs, ReduceFunction, ReduceMode, Severity,
    read_stored_alert,
};
use hune_core::document::{QueryFormat, TextEnum};
use hune_core::frame::{Frame, FrameBuilder, FrameStats};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

const VECTORS: &str = include_str!("../../../tests/golden/alert/AL-G-expressions.json");
const SPEC: &str = include_str!("../../../docs/09-alerting.md");
const WORKED_EXAMPLE: &str = include_str!("../../../tests/fixtures/alerts/api-errors.alert.json");

/// The reference values of `alerting.max_series` and `alerting.max_cells` (29.4).
const REFERENCE: Budgets = Budgets { max_series: 1000, max_cells: 1_000_000 };

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    inputs: Vec<Input>,
    keys: Option<Keys>,
    expressions: Vec<Expr>,
    expect: Option<Expect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keys {
    max_series: Option<u64>,
    max_cells: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(rename = "ref")]
    name: String,
    series: Option<Vec<Series>>,
    numbers: Option<Vec<Numbers>>,
    format: Option<String>,
    cols: Option<Vec<Col>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    labels: BTreeMap<String, String>,
    points: Vec<(Box<RawValue>, Box<RawValue>)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Numbers {
    labels: BTreeMap<String, String>,
    value: Box<RawValue>,
    /// Absent for a ref that is not a Threshold. `null` for an item of a Threshold that is clear.
    #[serde(default, deserialize_with = "present")]
    level: Option<Option<String>>,
}

/// Reads a member that is present, also with the value `null`.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Col {
    name: String,
    kind: String,
    values: Vec<Box<RawValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expr {
    #[serde(rename = "ref")]
    name: String,
    kind: String,
    input: Option<String>,
    function: Option<String>,
    mode: Option<String>,
    expression: Option<String>,
    window: Option<String>,
    steps: Option<Vec<Step>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    severity: String,
    is: String,
    values: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    numbers: Option<Vec<Numbers>>,
    series: Option<Vec<Series>>,
    run: Option<Run>,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Run {
    class: String,
    code: String,
    #[serde(rename = "ref")]
    at: String,
}

/// A value of the file: `null`, a number, or the text `"nan"`, `"inf"` or `"-inf"`.
fn value(raw: &RawValue) -> Option<f64> {
    match raw.get() {
        "null" => None,
        r#""nan""# => Some(f64::NAN),
        r#""inf""# => Some(f64::INFINITY),
        r#""-inf""# => Some(f64::NEG_INFINITY),
        text => Some(text.parse().unwrap_or_else(|_| panic!("not a value: {text}"))),
    }
}

/// Two values are the same when they have the same bits. Two NaN are the same.
fn same(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()),
        (None, None) => true,
        _ => false,
    }
}

fn label_set(labels: &BTreeMap<String, String>) -> LabelSet {
    LabelSet::from_pairs(labels.iter().map(|(n, v)| (n.clone(), v.clone()))).expect("distinct names")
}

fn series_items(items: &[Series]) -> Vec<SeriesItem> {
    items
        .iter()
        .map(|s| SeriesItem {
            labels: label_set(&s.labels),
            points: s
                .points
                .iter()
                .map(|(t, v)| Point {
                    time_ms: value(t).expect("a time"),
                    value: value(v).expect("a point has a value"),
                })
                .collect(),
        })
        .collect()
}

fn numbers_items(items: &[Numbers]) -> Vec<NumbersItem> {
    items.iter().map(|n| NumbersItem { labels: label_set(&n.labels), value: value(&n.value) }).collect()
}

/// Builds the frame of 7.16 of the member `cols`, as the test of FE-200 does. A time is in Unix seconds.
fn frame_of(cols: &[Col]) -> Frame {
    if cols.is_empty() {
        // The frame of a MongoDB query with no row has no column (7.16c).
        return Frame {
            etag: None,
            delta: false,
            query_id: "q".to_owned(),
            interval_ms: None,
            columns: Vec::new(),
            rows: 0,
            stats: FrameStats::default(),
        };
    }
    let types = cols
        .iter()
        .map(|c| {
            match c.kind.as_str() {
                "time" => "DateTime64(9)",
                "number" => "Float64",
                "number_text" => "Decimal(76, 38)",
                "text" => "String",
                "bool" => "Bool",
                "null" => "Nothing",
                other => panic!("unknown kind {other}"),
            }
            .to_owned()
        })
        .collect();
    let mut builder = FrameBuilder::new(cols.iter().map(|c| c.name.clone()).collect(), types).expect("a header");
    let rows = cols[0].values.len();
    for c in cols {
        assert_eq!(c.values.len(), rows, "the column {} has another number of values", c.name);
    }
    for row in 0..rows {
        let line = format!("[{}]", cols.iter().map(|c| c.values[row].get()).collect::<Vec<_>>().join(","));
        builder.push_row(&line).unwrap_or_else(|e| panic!("row {row}: {e}"));
    }
    builder.finish("q".to_owned(), FrameStats::default())
}

fn parse_enum<T: TextEnum>(text: Option<&String>, what: &str) -> T {
    let text = text.unwrap_or_else(|| panic!("no member {what}"));
    T::parse(text).unwrap_or_else(|| panic!("{what}: {text}"))
}

/// Builds an expression of 23.13 from its object. Each kind has exactly the members of its row.
fn expression(x: &Expr) -> Expression {
    let members =
        [x.input.is_some(), x.function.is_some(), x.mode.is_some(), x.expression.is_some(), x.window.is_some()];
    let body = match x.kind.as_str() {
        "reduce" => {
            assert_eq!(members, [true, true, true, false, false], "{}: the members of a Reduce", x.name);
            assert!(x.steps.is_none());
            ExpressionBody::Reduce {
                input: x.input.clone().unwrap(),
                function: parse_enum::<ReduceFunction>(x.function.as_ref(), "function"),
                mode: parse_enum::<ReduceMode>(x.mode.as_ref(), "mode"),
            }
        }
        "math" => {
            assert_eq!(members, [false, false, false, true, false], "{}: the members of a Math", x.name);
            assert!(x.steps.is_none());
            let text = x.expression.clone().unwrap();
            let tree = hune_core::alert::math::parse(&text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
            ExpressionBody::Math { expression: text, tree }
        }
        "resample" => {
            assert_eq!(members, [true, true, false, false, true], "{}: the members of a Resample", x.name);
            assert!(x.steps.is_none());
            ExpressionBody::Resample {
                input: x.input.clone().unwrap(),
                window: DurationText::parse(x.window.as_ref().unwrap()).expect("a duration"),
                function: parse_enum::<ReduceFunction>(x.function.as_ref(), "function"),
            }
        }
        "threshold" => {
            assert_eq!(members, [true, false, false, false, false], "{}: the members of a Threshold", x.name);
            let steps = x
                .steps
                .as_ref()
                .expect("steps")
                .iter()
                .map(|s| Level {
                    severity: parse_enum::<Severity>(Some(&s.severity), "severity"),
                    is: parse_enum::<LevelIs>(Some(&s.is), "is"),
                    values: s.values.clone(),
                })
                .collect();
            ExpressionBody::Threshold { input: x.input.clone().unwrap(), steps }
        }
        other => panic!("unknown kind {other}"),
    };
    Expression { expr_ref: x.name.clone(), body }
}

/// The result of a case: the items of the last ref, with the levels of the condition for a Threshold, or a run.
#[derive(Debug)]
enum Got {
    Numbers(Vec<NumbersItem>, Option<Vec<Option<Severity>>>),
    Series(Vec<SeriesItem>),
    Run(Run),
}

fn run_of(class: &str, fault: &RunFault) -> Got {
    Got::Run(Run { class: class.to_owned(), code: fault.code.as_str().to_owned(), at: fault.at.clone().unwrap() })
}

/// Runs a case with the steps of 24.5: the inputs in ref order, no data, the expressions, the condition.
fn run_case(case: &Case) -> Got {
    let keys = case.keys.as_ref();
    let budgets = Budgets {
        max_series: keys.and_then(|k| k.max_series).unwrap_or(REFERENCE.max_series),
        max_cells: keys.and_then(|k| k.max_cells).unwrap_or(REFERENCE.max_cells),
    };
    let mut run = Evaluation::new(budgets);
    for input in &case.inputs {
        let added = match (&input.series, &input.numbers, &input.format, &input.cols) {
            (Some(s), None, None, None) => run.add_ref(&input.name, RefValue::Series(series_items(s))),
            (None, Some(n), None, None) => {
                assert!(n.iter().all(|i| i.level.is_none()), "an input has no level");
                run.add_ref(&input.name, RefValue::Numbers(numbers_items(n)))
            }
            (None, None, Some(format), Some(cols)) => {
                let format = QueryFormat::parse(format).expect("a format");
                run.add_query(&input.name, format, &frame_of(cols))
            }
            _ => panic!("{}: an input has items or a frame", case.id),
        };
        if let Err(fault) = added {
            return run_of("error", &fault);
        }
    }
    if let Some(query) = run.no_data() {
        return Got::Run(Run { class: "no_data".into(), code: "no_data".into(), at: query.to_owned() });
    }
    let expressions: Vec<Expression> = case.expressions.iter().map(expression).collect();
    for x in &expressions {
        if let Err(fault) = run.add_expression(x) {
            return run_of("error", &fault);
        }
    }
    let last = case.expressions.last().map_or_else(|| case.inputs.last().unwrap().name.clone(), |x| x.name.clone());
    let levels = run.condition().map(|items| items.iter().map(|i| i.level).collect::<Vec<_>>());
    if levels.as_ref().is_some_and(Vec::is_empty) {
        return Got::Run(Run { class: "no_data".into(), code: "no_data".into(), at: last });
    }
    match run.get(&last).expect("the last ref") {
        RefValue::Numbers(items) => Got::Numbers(items.clone(), levels),
        RefValue::Series(items) => Got::Series(items.clone()),
    }
}

fn check_labels(what: &str, got: &LabelSet, want: &BTreeMap<String, String>) {
    let got: Vec<(&str, &str)> = got.labels().iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    let want: Vec<(&str, &str)> = want.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    assert_eq!(got, want, "{what}: the labels");
}

fn check(case: &Case) {
    let id = &case.id;
    let expect = case.expect.as_ref().unwrap_or_else(|| panic!("{id}: no member expect"));
    let got = run_case(case);
    match (&expect.numbers, &expect.series, &expect.run, got) {
        (Some(want), None, None, Got::Numbers(items, levels)) => {
            assert_eq!(items.len(), want.len(), "{id}: the number of items");
            for (k, (g, w)) in items.iter().zip(want).enumerate() {
                check_labels(&format!("{id} item {k}"), &g.labels, &w.labels);
                assert!(same(g.value, value(&w.value)), "{id} item {k}: {:?}", g.value);
                let level = levels.as_ref().map(|l| l[k].map(|s| s.as_str().to_owned()));
                assert_eq!(level, w.level, "{id} item {k}: the level");
            }
        }
        (None, Some(want), None, Got::Series(items)) => {
            assert_eq!(items.len(), want.len(), "{id}: the number of items");
            for (k, (g, w)) in items.iter().zip(series_items(want)).enumerate() {
                check_labels(&format!("{id} item {k}"), &g.labels, &want[k].labels);
                assert_eq!(g.points.len(), w.points.len(), "{id} item {k}: the number of points");
                for (p, q) in g.points.iter().zip(&w.points) {
                    assert_eq!(p.time_ms.to_bits(), q.time_ms.to_bits(), "{id} item {k}: a time");
                    assert!(same(Some(p.value), Some(q.value)), "{id} item {k}: {} at {}", p.value, p.time_ms);
                }
            }
        }
        (None, None, Some(want), Got::Run(run)) => assert_eq!(&run, want, "{id}"),
        (n, s, r, got) => {
            panic!("{id}: expected {:?}, got {got:?}", (n.is_some(), s.is_some(), r))
        }
    }
}

fn cases() -> Vec<Case> {
    serde_json::from_str::<File>(VECTORS).expect("the vector file").cases
}

#[test]
fn the_vectors_al_g_of_23_28() {
    let all = cases();
    assert_eq!(all.len(), 48);
    for case in &all {
        check(case);
    }
}

#[test]
fn each_vector_of_the_specification_has_a_case() {
    let in_spec: Vec<String> = SPEC
        .lines()
        .filter_map(|l| l.strip_prefix("| AL-G"))
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .map(|rest| format!("AL-G{}", rest.split(' ').next().unwrap()))
        .collect();
    let in_file: Vec<String> = cases().into_iter().map(|c| c.id).collect();
    assert_eq!(in_spec, in_file);
}

// ------------------------------------------------------------------ the class of a run (24.5)

fn example() -> Alert {
    read_stored_alert(WORKED_EXAMPLE.as_bytes(), None).expect("the worked example").alert.alert().clone()
}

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

/// The frame of the query `A` of the worked example: the error rate of each minute.
fn frame_a(values: &[&str]) -> Frame {
    let rows: Vec<String> = values.iter().enumerate().map(|(i, v)| format!("[{},{v}]", 60 * i)).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    frame(&["t", "error_pct"], &["DateTime", "Float64"], &rows)
}

/// The frame of the query `B`: `min(up{job="api"})` of an instant query (7.57).
fn frame_b(up: &str) -> Frame {
    frame(&["Value"], &["Float64"], &[&format!("[{up}]")])
}

fn run(alert: &Alert, answers: &[Result<&Frame, RunCode>]) -> Outcome {
    evaluate(alert, answers, REFERENCE, &mut || false).1
}

#[test]
fn the_worked_example_gives_one_series_with_its_level() {
    let alert = example();
    let (a, b) = (frame_a(&["4", "\"nan\"", "30", "null"]), frame_b("1"));
    // C = mean of 4 and 30 with drop_non_numeric = 17; D = 17 * (1 == 1); E: above 5 (warning), above 20 (critical).
    let item = ConditionItem { key: String::new(), value: 17.0, breach: true, level: Some(Severity::Warning) };
    assert_eq!(run(&alert, &[Ok(&a), Ok(&b)]), Outcome::Decided(vec![item]));
    // The API is down: D = 17 * 0 = 0, a clear series.
    let down = frame_b("0");
    let item = ConditionItem { key: String::new(), value: 0.0, breach: false, level: None };
    assert_eq!(run(&alert, &[Ok(&a), Ok(&down)]), Outcome::Decided(vec![item]));
    // The refs of the run, for the dry run: A, B, C, D, E in ref order, and E holds 1 or 0.
    let (evaluation, _) = evaluate(&alert, &[Ok(&a), Ok(&b)], REFERENCE, &mut || false);
    let names: Vec<&str> = evaluation.refs().map(|(n, _)| n).collect();
    assert_eq!(names, ["A", "B", "C", "D", "E"]);
    let RefValue::Numbers(e) = evaluation.get("E").unwrap() else { panic!("E is numbers") };
    assert_eq!(e[0].value, Some(1.0));
    // A holds 1 item and 3 points (the null cell gives no point), B, C, D and E 1 cell each.
    assert_eq!(evaluation.cells(), 4 + 4);
}

#[test]
fn the_first_fault_in_ref_order_gives_the_class() {
    let alert = example();
    let bad_a = frame(&["t", "x", "y"], &["DateTime", "Float64", "Float64"], &["[0,1,2]"]);
    let a = frame_a(&["4"]);
    let at = |code, r: &str| Outcome::Error(RunFault::at(code, r));
    // A frame fault of A comes before the query fault of B.
    assert_eq!(run(&alert, &[Ok(&bad_a), Err(RunCode::Timeout)]), at(RunCode::BadFrame, "A"));
    assert_eq!(run(&alert, &[Ok(&a), Err(RunCode::Timeout)]), at(RunCode::Timeout, "B"));
    // The run drops the queries after the first fault: their answers are absent.
    assert_eq!(run(&alert, &[Err(RunCode::SourceBusy)]), at(RunCode::SourceBusy, "A"));
    // An error wins over no data (24.5, consequences).
    let empty = frame_a(&[]);
    assert_eq!(run(&alert, &[Ok(&empty), Err(RunCode::Connect)]), at(RunCode::Connect, "B"));
    // An answer that is absent with no fault before it is a fault of Hune.
    let none = Outcome::Error(RunFault { code: RunCode::InternalError, at: None });
    assert_eq!(run(&alert, &[Ok(&a)]), none);
}

#[test]
fn no_data_is_a_frame_with_no_row_or_only_null_values() {
    let alert = example();
    let b = frame_b("1");
    assert_eq!(run(&alert, &[Ok(&frame_a(&[])), Ok(&b)]), Outcome::NoData("A".into()));
    assert_eq!(run(&alert, &[Ok(&frame_a(&["null", "null"])), Ok(&b)]), Outcome::NoData("A".into()));
    assert_eq!(run(&alert, &[Ok(&frame_a(&["4"])), Ok(&frame_b("null"))]), Outcome::NoData("B".into()));
    // The rows of A have a null time: A has a value but no item. The condition then has no item.
    let no_time = frame(&["t", "error_pct"], &["DateTime", "Float64"], &["[null,4]"]);
    assert_eq!(run(&alert, &[Ok(&no_time), Ok(&b)]), Outcome::NoData("E".into()));
    // A NaN value is data. The condition refuses it (24.5, consequences): mean of NaN in drop_non_numeric is null.
    let nan = frame_a(&["\"nan\""]);
    assert_eq!(run(&alert, &[Ok(&nan), Ok(&b)]), Outcome::Error(RunFault::at(RunCode::NotFinite, "E")));
}

#[test]
fn the_run_deadline_comes_before_each_frame_and_each_expression() {
    let alert = example();
    let (a, b) = (frame_a(&["4"]), frame_b("1"));
    let timeout = Outcome::Error(RunFault { code: RunCode::EvaluationTimeout, at: None });
    // The checks: before A, before B, before C, before D, before E.
    for passed_at in 0..5 {
        let mut asked = 0;
        let mut deadline = || {
            asked += 1;
            asked > passed_at
        };
        assert_eq!(evaluate(&alert, &[Ok(&a), Ok(&b)], REFERENCE, &mut deadline).1, timeout, "{passed_at}");
    }
    let mut asked = 0;
    let mut never = || {
        asked += 1;
        false
    };
    assert!(matches!(evaluate(&alert, &[Ok(&a), Ok(&b)], REFERENCE, &mut never).1, Outcome::Decided(_)));
    assert_eq!(asked, 5);
}

#[test]
fn the_cells_of_the_run_are_the_cells_that_its_refs_hold() {
    // B5: the check of a time_series query uses L x T + L cells. B3 and B4: the run then holds the cells of the ref,
    // and the check of a later ref adds its cells to the cells that the run holds.
    let f = frame(
        &["t", "host", "v"],
        &["DateTime", "String", "Float64"],
        &[r#"[0,"a",1]"#, r#"[60,"a",null]"#, r#"[120,"a",3]"#, r#"[0,"b",null]"#, r#"[60,"b",5]"#],
    );
    // L = 2, T = 3: the check uses 2 x 3 + 2 = 8 cells. The ref holds 2 items and 3 points: 5 cells.
    let budgets = Budgets { max_series: 1000, max_cells: 1000 };
    let mut run = Evaluation::new(budgets);
    let mut full = Evaluation::new(budgets);
    full.add_ref("X", RefValue::Numbers(vec![NumbersItem { labels: LabelSet::default(), value: None }; 993])).unwrap();
    assert_eq!(full.add_query("A", QueryFormat::TimeSeries, &f), Err(RunFault::at(RunCode::TooManyCells, "A")));
    run.add_query("A", QueryFormat::TimeSeries, &f).unwrap();
    assert_eq!(run.cells(), 5);
    let items = |n: usize| {
        let item = NumbersItem { labels: LabelSet::default(), value: Some(1.0) };
        RefValue::Numbers((0..n).map(|_| item.clone()).collect())
    };
    assert_eq!(run.clone().add_ref("B", items(996)), Err(RunFault::at(RunCode::TooManyCells, "B")));
    run.add_ref("B", items(995)).unwrap();
    assert_eq!(run.cells(), 1000);
}

#[test]
fn each_expression_checks_the_budgets_before_the_run_keeps_its_ref() {
    let budgets = Budgets { max_series: 2, max_cells: 1000 };
    let set = |h: &str| LabelSet::from_pairs([("host".to_owned(), h.to_owned())]).unwrap();
    let series = |hosts: &[&str], points: usize| {
        RefValue::Series(
            hosts
                .iter()
                .map(|h| SeriesItem {
                    labels: set(h),
                    points: (0..points).map(|i| Point { time_ms: 1000.0 * i as f64, value: 1.0 }).collect(),
                })
                .collect(),
        )
    };
    let x = |name: &str, body: ExpressionBody| Expression { expr_ref: name.to_owned(), body };
    let math = |text: &str| ExpressionBody::Math {
        expression: text.to_owned(),
        tree: hune_core::alert::math::parse(text).unwrap(),
    };
    // A Math of two items with two items holds 2 items: B1 holds. A Resample counts its windows with a sample.
    let mut run = Evaluation::new(budgets);
    run.add_ref("A", series(&["a", "b"], 400)).unwrap();
    assert_eq!(run.cells(), 802);
    let fault = run.add_expression(&x("B", math("$A * 2"))).expect_err("802 + 802 cells");
    assert_eq!(fault, RunFault::at(RunCode::TooManyCells, "B"));
    let window = DurationText::parse("1m").unwrap();
    let resample = ExpressionBody::Resample { input: "A".into(), window, function: ReduceFunction::Last };
    // 400 points of 1 s give 7 windows of 1 min for each item: 2 + 14 cells.
    run.add_expression(&x("C", resample)).unwrap();
    assert_eq!(run.cells(), 802 + 16);
    // A Reduce has the count of its input.
    let reduce =
        ExpressionBody::Reduce { input: "C".into(), function: ReduceFunction::Count, mode: ReduceMode::Strict };
    run.add_expression(&x("D", reduce)).unwrap();
    assert_eq!(run.cells(), 802 + 16 + 2);
    // The fault names the expression, and the run keeps no ref for it.
    let mut wide = Evaluation::new(budgets);
    wide.add_ref("A", series(&["a", "b"], 1)).unwrap();
    wide.add_ref("B", RefValue::Numbers(vec![NumbersItem { labels: LabelSet::default(), value: Some(1.0) }])).unwrap();
    assert!(wide.add_expression(&x("C", math("$A + $B"))).is_ok());
    let three =
        RefValue::Numbers(["a", "b", "c"].iter().map(|h| NumbersItem { labels: set(h), value: Some(1.0) }).collect());
    let mut many = Evaluation::new(Budgets { max_series: 3, max_cells: 1000 });
    many.add_ref("A", three).unwrap();
    let mut tight = Evaluation::new(Budgets { max_series: 2, max_cells: 1000 });
    for (name, value) in many.refs() {
        assert_eq!(tight.add_ref(name, value.clone()), Err(RunFault::at(RunCode::TooManySeries, "A")));
    }
    assert!(tight.get("A").is_none());
}

#[test]
fn a_math_counts_the_values_that_it_holds_during_its_work() {
    // B3: the run holds the values of a Math while it computes them. `**` nests to the right with no `(`, so each
    // `abs($A)` on the left waits for the right side. A: one series of 3,999 points, 4,000 cells. The budget has room
    // for one copy of A, not for two: the third copy is never made.
    let budgets = Budgets { max_series: 10, max_cells: 10_000 };
    let a = RefValue::Series(vec![SeriesItem {
        labels: LabelSet::from_pairs([("host".to_owned(), "a".to_owned())]).unwrap(),
        points: (0..3_999).map(|i| Point { time_ms: 1000.0 * f64::from(i), value: -1.0 }).collect(),
    }]);
    let math = |name: &str, text: &str| Expression {
        expr_ref: name.to_owned(),
        body: ExpressionBody::Math { expression: text.to_owned(), tree: hune_core::alert::math::parse(text).unwrap() },
    };
    let mut run = Evaluation::new(budgets);
    run.add_ref("A", a.clone()).unwrap();
    let chain = ["abs($A)"; 3].join(" ** ");
    assert_eq!(run.add_expression(&math("B", &chain)), Err(RunFault::at(RunCode::TooManyCells, "B")));
    assert_eq!(run.cells(), 4_000);
    // One copy of A fits, and its value is right.
    run.add_expression(&math("C", "abs($A) * 2")).unwrap();
    assert_eq!(run.cells(), 8_000);
    let Some(RefValue::Series(items)) = run.get("C") else { panic!("a series") };
    assert!(items[0].points.iter().all(|p| p.value == 2.0));
    // The longest chain in 256 tokens: 51 copies of A. At the last `**`, the run holds A, the 51 copies and the
    // result: 53 x 4,000 cells. A budget with room for them gives the value of `pow`, and one cell less refuses it.
    let chain = ["abs($A)"; 51].join(" ** ");
    for (max_cells, fits) in [(53 * 4_000, true), (53 * 4_000 - 1, false)] {
        let mut wide = Evaluation::new(Budgets { max_series: 10, max_cells });
        wide.add_ref("A", a.clone()).unwrap();
        let got = wide.add_expression(&math("B", &chain));
        if fits {
            got.unwrap();
            let Some(RefValue::Series(items)) = wide.get("B") else { panic!("a series") };
            assert!(items[0].points.iter().all(|p| p.value == 1.0));
            assert_eq!(wide.cells(), 8_000);
        } else {
            assert_eq!(got, Err(RunFault::at(RunCode::TooManyCells, "B")));
        }
    }
}

#[test]
fn a_value_of_another_type_is_internal() {
    // A valid alert never gives it: the static types of 23.21 refuse such an input at save.
    let mut run = Evaluation::new(REFERENCE);
    run.add_ref("A", RefValue::Numbers(Vec::new())).unwrap();
    let reduce = Expression {
        expr_ref: "C".into(),
        body: ExpressionBody::Reduce { input: "A".into(), function: ReduceFunction::Last, mode: ReduceMode::Strict },
    };
    assert_eq!(run.add_expression(&reduce), Err(RunFault::at(RunCode::InternalError, "C")));
    let threshold = Expression {
        expr_ref: "E".into(),
        body: ExpressionBody::Threshold {
            input: "Z".into(),
            steps: vec![Level { severity: Severity::Info, is: LevelIs::Above, values: vec![0.0] }],
        },
    };
    assert_eq!(run.add_expression(&threshold), Err(RunFault::at(RunCode::InternalError, "E")));
    assert_eq!(run.add_query("Q", QueryFormat::Logs, &frame_a(&["1"])), Err(RunFault::at(RunCode::InternalError, "Q")));
}

#[test]
fn the_run_codes_are_the_closed_list_of_24_12_and_23_26() {
    // The table of 24.12 names the codes of 23.26 in one row: each code of both tables, in table order.
    let section = |start: &str, end: &str| -> Vec<String> {
        let from = SPEC.find(start).unwrap();
        let to = from + SPEC[from..].find(end).unwrap();
        SPEC[from..to]
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .filter_map(|rest| rest.split('`').next())
            .map(str::to_owned)
            .collect()
    };
    let mut want = section("### 24.12 The run codes", "THE REASON TEXTS");
    let expr = section("### 23.26 The run codes of the expressions", "### 23.27");
    let at = want.iter().position(|c| c == "invalid_time_range").unwrap() + 1;
    want.splice(at..at, expr);
    let got: Vec<&str> = RunCode::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(got, want);
}

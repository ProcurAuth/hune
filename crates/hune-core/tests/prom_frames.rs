// SPDX-License-Identifier: MIT OR Apache-2.0
//! The decoder of the answer of a Prometheus server and the frames of 7.57 and 7.58 (8d.6, 8d.11), with no server.
//!
//! The golden answers are in `tests/golden/prometheus/answers/<server>/<case>.txt`. They were captured from
//! Prometheus 3.16.0 (`p3`, with the four write flags on in `p3a`), Prometheus 2.53.5 (`p2`) and VictoriaMetrics
//! 1.157.0 (`vm`), with synthetic data only. Each file holds the request line (`# ...`), the status line, the
//! headers, an empty line and the body. The names start with the case id: `pq01_` (the probe), `pq02_`
//! (the frames), `pq06_` (the limits), `pq11_` (the errors) and `pq14_` (the marks).

use hune_core::annotation::annotations_from_frame;
use hune_core::frame::{Frame, FrameStats, Kind};
use hune_core::prom::plan::{InstantPlan, LabelValuesPlan, LabelsPlan, RangePlan};
use hune_core::prom::{
    AnswerFault, FrameCaps, ProbeFault, PromPlan, check_buildinfo, check_flags, check_vector_one, decode_frame,
};
use serde_json::{Value, json};

/// One saved answer: the status, the content type and the body.
struct Saved {
    status: u16,
    content_type: Option<String>,
    body: String,
}

fn saved(server: &str, case: &str) -> Saved {
    let path = format!("{}/../../tests/golden/prometheus/answers/{server}/{case}.txt", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")).replace("\r\n", "\n");
    let (head, body) = text.split_once("\n\n").expect("an empty line after the headers");
    let mut lines = head.lines();
    assert!(lines.next().unwrap().starts_with("# "));
    let status: u16 = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let mut content_type = None;
    for l in lines {
        if let Some((n, v)) = l.split_once(": ")
            && n.eq_ignore_ascii_case("content-type")
        {
            content_type = Some(v.trim().to_owned());
        }
    }
    Saved { status, content_type, body: body.trim_end().to_owned() }
}

const JSON_CT: Option<&str> = Some("application/json");

fn big() -> FrameCaps {
    FrameCaps { max_rows: 1_000_000, max_series: 1_000, max_result_bytes: 1 << 30 }
}

fn caps(rows: u64, series: u64, bytes: u64) -> FrameCaps {
    FrameCaps { max_rows: rows, max_series: series, max_result_bytes: bytes }
}

fn range() -> PromPlan {
    PromPlan::Range(RangePlan {
        query: "spike_bf".into(),
        start_ms: 1_794_211_200_000,
        end_ms: 1_794_212_985_000,
        step_ms: 15_000,
        marks: false,
    })
}

fn marks(step_ms: u64) -> PromPlan {
    PromPlan::Range(RangePlan { query: "x".into(), start_ms: 0, end_ms: 1_000_000, step_ms, marks: true })
}

fn instant() -> PromPlan {
    PromPlan::Instant(InstantPlan { query: "x".into(), time_ms: 1_794_212_000_000, interval_ms: 15_000 })
}

fn names_plan() -> PromPlan {
    PromPlan::LabelNames(LabelsPlan { start_ms: 0, end_ms: 1 })
}

fn values_plan() -> PromPlan {
    PromPlan::LabelValues(LabelValuesPlan { label: "job".into(), selector: None, start_ms: 0, end_ms: 1 })
}

fn stats() -> FrameStats {
    FrameStats { elapsed_ms: 7, read_rows: Some(99), read_bytes: Some(99), result_bytes: Some(99) }
}

fn run(plan: &PromPlan, status: u16, ct: Option<&str>, body: &str, c: &FrameCaps) -> Result<Frame, AnswerFault> {
    decode_frame(plan, status, ct, body.as_bytes(), c, "q1".into(), stats())
}

fn ok(plan: &PromPlan, body: &str) -> Frame {
    run(plan, 200, JSON_CT, body, &big()).expect("a frame")
}

fn run_saved(plan: &PromPlan, s: &Saved, c: &FrameCaps) -> Result<Frame, AnswerFault> {
    run(plan, s.status, s.content_type.as_deref(), &s.body, c)
}

fn golden(plan: &PromPlan, server: &str, case: &str) -> Frame {
    run_saved(plan, &saved(server, case), &big()).unwrap_or_else(|e| panic!("{server}/{case}: {e:?}"))
}

/// The JSON of a frame as a value.
fn json_of(f: &Frame) -> Value {
    serde_json::from_str(&f.to_json()).unwrap()
}

fn names(f: &Frame) -> Vec<&str> {
    f.columns.iter().map(|c| c.name.as_str()).collect()
}

fn col(f: &Frame, i: usize) -> Vec<Value> {
    json_of(f)["values"][i].as_array().unwrap().clone()
}

fn vector_body(items: &[Value]) -> String {
    json!({"status": "success", "data": {"resultType": "vector", "result": items}}).to_string()
}

fn matrix_body(items: &[Value]) -> String {
    json!({"status": "success", "data": {"resultType": "matrix", "result": items}}).to_string()
}

fn bad(f: Result<Frame, AnswerFault>) -> String {
    match f {
        Err(AnswerFault::BadResponse { message }) => message,
        other => panic!("expected BadResponse, got {other:?}"),
    }
}

// ---- pq02: the frames ----

#[test]
fn pq02_matrix_of_the_backfill_has_the_columns_of_7_57() {
    let f = golden(&range(), "p3", "qr_backfill");
    assert_eq!(names(&f), ["Time", "__name__", "grp", "series", "Value"]);
    let types: Vec<&str> = f.columns.iter().map(|c| c.type_text.as_str()).collect();
    assert_eq!(types, ["timestamp", "label", "label", "label", "float"]);
    let kinds: Vec<Kind> = f.columns.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [Kind::Time, Kind::Text, Kind::Text, Kind::Text, Kind::Number]);
    assert_eq!(f.rows, 360);
    assert_eq!(f.interval_ms, Some(15_000));
    assert_eq!(f.query_id, "q1");
    assert_eq!(f.stats.elapsed_ms, 7);
    assert_eq!((f.stats.read_rows, f.stats.read_bytes), (None, None));
    assert!(f.stats.result_bytes.is_some_and(|b| b > 0));
    let j = json_of(&f);
    assert_eq!(j["values"][0][0], json!(1_794_211_200));
    assert_eq!(j["values"][0][1], json!(1_794_211_215));
    assert_eq!(j["values"][1][0], json!("spike_bf"));
    assert_eq!(j["values"][3][0], json!("s0"));
    assert_eq!(j["values"][4][0], json!(0.0));
    assert_eq!(j["values"][4][1], json!(1.0));
    // The second series starts at row 121.
    assert_eq!(j["values"][3][120], json!("s1"));
    assert_eq!(j["values"][4][120], json!(1000.0));
    assert_eq!(j["interval_ms"], json!(15_000));
}

#[test]
fn pq02_the_decimal_times_keep_their_digits() {
    let f = ok(
        &range(),
        &matrix_body(&[json!({"metric": {}, "values": [[1_794_211_200.125, "1"], [1_794_211_200.5, "2"]]})]),
    );
    assert_eq!(col(&f, 0), [json!(1_794_211_200.125), json!(1_794_211_200.5)]);
    // The text of the time is exact: 125 ms is `.125`, 500 ms is `.5`.
    assert!(f.to_json().contains("[1794211200.125,1794211200.5]"));
}

#[test]
fn pq02_a_vector_is_sorted_by_its_label_sets() {
    let item = |labels: Value, v: &str| json!({"metric": labels, "value": [1_794_212_000, v]});
    let body = vector_body(&[
        item(json!({"b": "2", "a": "x"}), "3"),
        item(json!({"a": "x"}), "2"),
        item(json!({"a": "w", "z": "1"}), "1"),
        item(json!({"a": "x", "b": "1"}), "4"),
        item(json!({}), "0"),
    ]);
    let f = ok(&instant(), &body);
    assert_eq!(names(&f), ["Time", "a", "b", "z", "Value"]);
    // The empty set first. A shorter set that starts a longer one comes first. The name, then the value.
    assert_eq!(col(&f, 4), [json!(0.0), json!(1.0), json!(2.0), json!(4.0), json!(3.0)]);
    assert_eq!(col(&f, 1), [json!(null), json!("w"), json!("x"), json!("x"), json!("x")]);
    assert_eq!(col(&f, 2), [json!(null), json!(null), json!(null), json!("1"), json!("2")]);
    assert_eq!(col(&f, 3), [json!(null), json!("1"), json!(null), json!(null), json!(null)]);
    assert_eq!(f.rows, 5);
}

#[test]
fn pq02_label_columns_come_in_byte_order() {
    let body =
        vector_body(&[json!({"metric": {"b": "1", "B": "2", "a": "3", "_x": "4", "é": "5"}, "value": [1, "1"]})]);
    let f = ok(&instant(), &body);
    assert_eq!(names(&f), ["Time", "B", "_x", "a", "b", "é", "Value"]);
}

#[test]
fn pq02_a_label_named_time_or_value_gives_two_columns_with_one_name() {
    let body = vector_body(&[json!({"metric": {"Time": "t", "Value": "v"}, "value": [1, "5"]})]);
    let f = ok(&instant(), &body);
    assert_eq!(names(&f), ["Time", "Time", "Value", "Value"]);
    assert_eq!(f.columns[1].type_text, "label");
    assert_eq!(f.columns[3].type_text, "float");
}

#[test]
fn pq02_scalar_and_string_give_one_row() {
    let f = golden(&instant(), "p3", "q_scalar");
    assert_eq!(names(&f), ["Time", "Value"]);
    assert_eq!(f.rows, 1);
    assert_eq!(col(&f, 0), [json!(1_794_212_000)]);
    assert_eq!(col(&f, 1), [json!(1.0)]);
    assert_eq!(f.columns[1].type_text, "float");
    let f = golden(&instant(), "p3", "q_string");
    assert_eq!(names(&f), ["Time", "Value"]);
    assert_eq!(f.rows, 1);
    assert_eq!(f.columns[1].type_text, "string");
    assert_eq!(f.columns[1].kind, Kind::Text);
    assert_eq!(col(&f, 1), [json!("abc")]);
}

#[test]
fn pq02_an_empty_result_gives_time_and_value_and_no_row() {
    for (server, case) in [("p3", "q_up"), ("vm", "q_string")] {
        let f = golden(&instant(), server, case);
        assert_eq!(names(&f), ["Time", "Value"], "{server}/{case}");
        assert_eq!(f.rows, 0);
        // The column names count: `"Time"` 6 + 1 and `"Value"` 7 + 1.
        assert_eq!(f.stats.result_bytes, Some(15));
    }
    let f = ok(&range(), &matrix_body(&[]));
    assert_eq!(names(&f), ["Time", "Value"]);
    assert_eq!(f.rows, 0);
}

#[test]
fn pq02_nan_and_infinities_use_the_special_numbers() {
    let f = golden(&instant(), "p3", "q_scrape_nan");
    assert_eq!(f.rows, 2);
    // Sorted by label set: `spike_inf` before `spike_nan`.
    assert_eq!(col(&f, f.columns.len() - 1), [json!("inf"), json!("nan")]);
    assert_eq!(f.columns.last().unwrap().kind, Kind::Number);
    assert_eq!(col(&golden(&instant(), "p3", "q_neginf"), 1), [json!("-inf")]);
    assert_eq!(col(&golden(&instant(), "p3", "q_posinf"), 1), [json!("inf")]);
    assert_eq!(
        col(&golden(&instant(), "vm", "inf_range"), 1),
        [json!("inf"), json!("inf"), json!("inf"), json!("inf"), json!("inf")]
    );
}

#[test]
fn pq02_a_label_with_a_quote_a_backslash_and_utf8_is_escaped_once() {
    let f = golden(&instant(), "p3", "q_weird");
    let path = f.columns.iter().position(|c| c.name == "path").unwrap();
    assert_eq!(col(&f, path), [json!("a\"b\\c é")]);
    assert!(f.to_json().contains(r#""a\"b\\c é""#));
    let f = golden(&instant(), "vm", "q_weird");
    let path = f.columns.iter().position(|c| c.name == "path").unwrap();
    assert_eq!(col(&f, path), [json!("a\"b\\c é")]);
}

#[test]
fn pq02_the_frame_of_victoria_metrics_has_the_frame_of_prometheus() {
    let (p, v) = (json_of(&golden(&range(), "p3", "qr_backfill")), json_of(&golden(&range(), "vm", "qr_backfill")));
    assert_eq!(p["columns"], v["columns"]);
    assert_eq!(p["values"], v["values"]);
    assert_eq!(p["stats"]["result_bytes"], v["stats"]["result_bytes"]);
}

#[test]
fn pq16_victoria_metrics_forms() {
    // A scalar is a vector with no label: the same frame as the scalar of Prometheus, with the same columns.
    let vm = golden(&instant(), "vm", "q_scalar");
    let p3 = golden(&instant(), "p3", "q_scalar");
    assert_eq!(json_of(&vm)["columns"], json_of(&p3)["columns"]);
    assert_eq!(json_of(&vm)["values"], json_of(&p3)["values"]);
    // A NaN sample is dropped by the server: an empty vector.
    assert_eq!(golden(&instant(), "vm", "q_nan").rows, 0);
    assert_eq!(golden(&range(), "vm", "nan_range").rows, 0);
    // The member `stats` is ignored, also inside the answer, and `errorType` is the status.
    let body = r#"{"status":"success","data":{"resultType":"vector","result":[],"stats":{"x":1}},"stats":{"seriesFetched": "0"}}"#;
    assert_eq!(ok(&instant(), body).rows, 0);
}

#[test]
fn pq02_unknown_members_and_infos_are_ignored() {
    let body = r#"{"infos":["PromQL info: x"],"z":[1,{"a":null}],"data":{"extra":1,"result":[],"resultType":"vector"},"status":"success"}"#;
    // The member `result` before the member `resultType` works: the reader keeps the text of `result`.
    assert_eq!(ok(&instant(), body).rows, 0);
    let body = r#"{"status":"success","data":{"result":[{"metric":{"a":"1"},"value":[1,"2"]}],"resultType":"vector"}}"#;
    assert_eq!(col(&ok(&instant(), body), 2), [json!(2.0)]);
    let body =
        r#"{"status":"success","data":{"result":[{"metric":{"a":"1"},"value":[1,"abc"]}],"resultType":"vector"}}"#;
    assert!(bad(run(&instant(), 200, JSON_CT, body, &big())).contains("value"));
    let body = r#"{"status":"success","data":{"result":[],"resultType":"matrix"}}"#;
    assert!(
        bad(run(&instant(), 200, JSON_CT, r#"{"status":"success","data":{"result":[]}}"#, &big()))
            .contains("resultType")
    );
    assert_eq!(ok(&range(), body).rows, 0);
    let body = r#"{"infos":["PromQL info: x"],"z":[1,{"a":null}],"data":{"extra":1,"resultType":"vector","result":[]},"status":"success"}"#;
    assert_eq!(ok(&instant(), body).rows, 0);
}

#[test]
fn pq02_label_names_and_values_give_one_text_column() {
    let f = golden(&names_plan(), "p3", "lab_get");
    assert_eq!(names(&f), ["label"]);
    assert_eq!(f.columns[0].type_text, "string");
    assert_eq!(f.columns[0].kind, Kind::Text);
    assert_eq!(col(&f, 0), [json!("__name__"), json!("grp"), json!("series")]);
    assert_eq!(f.interval_ms, None);
    let f = golden(&values_plan(), "p3", "lv_get");
    assert_eq!(names(&f), ["value"]);
    let f = golden(&values_plan(), "p3", "lv_utf8");
    assert_eq!(col(&f, 0), [json!("a\"b\\c é")]);
    let f = golden(&values_plan(), "vm", "lv_utf8");
    assert_eq!(col(&f, 0), [json!("a\"b\\c é")]);
    // The order of the answer stays.
    let body = r#"{"status":"success","data":["z","a","m"]}"#;
    assert_eq!(col(&ok(&names_plan(), body), 0), [json!("z"), json!("a"), json!("m")]);
}

// ---- pq06: the limits ----

#[test]
fn pq06_the_limit_warning_with_one_series_too_many_is_the_series_fault() {
    // The server cut the answer at `limit` and gave a warning: the series check comes first (8d.6).
    let s = saved("p3", "lim_query");
    assert_eq!(run_saved(&instant(), &s, &caps(100, 1, 1 << 20)).unwrap_err(), AnswerFault::Series { count: 2 });
    let s = saved("p3", "lim_query_range");
    assert_eq!(run_saved(&range(), &s, &caps(100, 1, 1 << 20)).unwrap_err(), AnswerFault::Series { count: 2 });
    // With room for the series, the warning is the fault.
    let err = run_saved(&instant(), &saved("p3", "lim_query"), &caps(100, 2, 1 << 20)).unwrap_err();
    assert_eq!(err, AnswerFault::Warnings { message: "results truncated due to limit".into() });
}

#[test]
fn pq06_a_cut_answer_above_the_rows_gives_the_row_fault_and_not_the_warning() {
    // `limit` is `min(max_series, R) + 1`. With `R` below `max_series`, the cut answer holds `R + 1` series.
    let err = run_saved(&instant(), &saved("p3", "lim_query"), &caps(1, 10, 1 << 20)).unwrap_err();
    assert_eq!(err, AnswerFault::Rows { effective: 1 });
    let err = run_saved(&names_plan(), &saved("p3", "lim_labels"), &caps(0, 10, 1 << 20)).unwrap_err();
    assert_eq!(err, AnswerFault::Rows { effective: 0 });
}

#[test]
fn pq06_series_count_is_exact() {
    let item = |i: usize| json!({"metric": {"i": i.to_string()}, "value": [1, "1"]});
    let items: Vec<Value> = (0..4).map(item).collect();
    assert_eq!(run(&instant(), 200, JSON_CT, &vector_body(&items), &caps(100, 4, 1 << 20)).unwrap().rows, 4);
    let items: Vec<Value> = (0..5).map(item).collect();
    let err = run(&instant(), 200, JSON_CT, &vector_body(&items), &caps(100, 4, 1 << 20)).unwrap_err();
    assert_eq!(err, AnswerFault::Series { count: 5 });
    // The count covers the series that follow the cap.
    let items: Vec<Value> = (0..40).map(item).collect();
    let err = run(&instant(), 200, JSON_CT, &vector_body(&items), &caps(100, 4, 1 << 20)).unwrap_err();
    assert_eq!(err, AnswerFault::Series { count: 40 });
}

#[test]
fn pq06_a_series_above_the_cap_with_a_broken_sample_is_a_bad_response() {
    let mut items: Vec<Value> = (0..3).map(|i| json!({"metric": {"i": i.to_string()}, "value": [1, "1"]})).collect();
    items.push(json!({"metric": {}, "value": [1, "abc"]}));
    let e = run(&instant(), 200, JSON_CT, &vector_body(&items), &caps(100, 2, 1 << 20));
    assert!(bad(e).contains("value"));
}

#[test]
fn pq06_rows_are_exact() {
    let s = saved("p3", "qr_backfill");
    assert_eq!(run_saved(&range(), &s, &caps(360, 10, 1 << 30)).unwrap().rows, 360);
    assert_eq!(run_saved(&range(), &s, &caps(359, 10, 1 << 30)).unwrap_err(), AnswerFault::Rows { effective: 359 });
    assert_eq!(run_saved(&range(), &s, &caps(0, 10, 1 << 30)).unwrap_err(), AnswerFault::Rows { effective: 0 });
    // A vector: the rows are the series. A scalar: one row.
    let s = saved("p3", "q_scalar");
    assert_eq!(run_saved(&instant(), &s, &caps(1, 10, 1 << 30)).unwrap().rows, 1);
    assert_eq!(run_saved(&instant(), &s, &caps(0, 10, 1 << 30)).unwrap_err(), AnswerFault::Rows { effective: 0 });
    // The names.
    let body = r#"{"status":"success","data":["a","b","c"]}"#;
    assert_eq!(run(&names_plan(), 200, JSON_CT, body, &caps(3, 1, 1 << 20)).unwrap().rows, 3);
    let e = run(&names_plan(), 200, JSON_CT, body, &caps(2, 1, 1 << 20)).unwrap_err();
    assert_eq!(e, AnswerFault::Rows { effective: 2 });
    let e = run(&values_plan(), 200, JSON_CT, body, &caps(2, 1, 1 << 20)).unwrap_err();
    assert_eq!(e, AnswerFault::Rows { effective: 2 });
}

#[test]
fn pq06_the_byte_cap_is_exact() {
    let s = saved("p3", "qr_backfill");
    let f = run_saved(&range(), &s, &big()).unwrap();
    let bytes = f.stats.result_bytes.unwrap();
    // Each cell counts the length of its JSON text plus 1. A row has Time (10), three labels, Value.
    let row0 = ("1794211200".len() + 1)
        + ("\"spike_bf\"".len() + 1)
        + ("\"bf\"".len() + 1)
        + ("\"s0\"".len() + 1)
        + ("0.0".len() + 1);
    assert!(bytes > row0 as u64);
    assert_eq!(run_saved(&range(), &s, &caps(1000, 10, bytes)).unwrap().stats.result_bytes, Some(bytes));
    assert_eq!(run_saved(&range(), &s, &caps(1000, 10, bytes - 1)).unwrap_err(), AnswerFault::ResultBytes);
    // A small case that one can count by hand: the column names `"Time"` 6 + 1 and `"Value"` 7 + 1, and one row,
    // `Time` 1 + 1, `Value` 3 + 1, no label. The decoded answer takes more bytes than this frame, so a cap this
    // small stops the reader first (`one_series` below has room for the decoded answer).
    let body = vector_body(&[json!({"metric": {}, "value": [1, "1"]})]);
    let f = run(&instant(), 200, JSON_CT, &body, &big()).unwrap();
    assert_eq!(f.stats.result_bytes, Some(15 + 6));
    // A null label counts 4 + 1, and the escapes count: `"a\"b"` is 6 bytes.
    let body = vector_body(&[
        json!({"metric": {"a": "a\"b"}, "value": [1, "1"]}),
        json!({"metric": {"b": "x"}, "value": [1, "NaN"]}),
    ]);
    let f = run(&instant(), 200, JSON_CT, &body, &big()).unwrap();
    // The names: 7 + `"a"` 4 + `"b"` 4 + 8 = 23. Row 1: 2 + (6+1) + 5 + (3+1) = 18. Row 2: 2 + 5 + (3+1) + (5+1) = 17.
    assert_eq!(f.stats.result_bytes, Some(23 + 18 + 17));
    // The cap is exact at the last cell and at the column names. The series repeats a label of 100 bytes on 50
    // rows: the frame is larger than the decoded answer, so the frame count meets the cap first.
    let (body, names, rows) = one_series(50);
    let bytes = names + rows.iter().sum::<u64>();
    let f = run(&range(), 200, JSON_CT, &body, &caps(50, 1, bytes)).unwrap();
    assert_eq!((f.rows, f.stats.result_bytes), (50, Some(bytes)));
    assert_eq!(run(&range(), 200, JSON_CT, &body, &caps(50, 1, bytes - 1)).unwrap_err(), AnswerFault::ResultBytes);
    // The names alone pass the cap: the frame then has no row.
    assert_eq!(run(&range(), 200, JSON_CT, &body, &caps(50, 1, names - 1)).unwrap_err(), AnswerFault::ResultBytes);
}

/// A matrix of one series with the label `a` of 100 bytes and `n` samples at the times 1 to `n` with the value 1:
/// the body, the bytes of the column names and the bytes of each row, counted by hand.
fn one_series(n: i64) -> (String, u64, Vec<u64>) {
    let values: Vec<Value> = (1..=n).map(|t| json!([t, "1"])).collect();
    let body = matrix_body(&[json!({"metric": {"a": "v".repeat(100)}, "values": values})]);
    // `"Time"` 6 + 1, `"a"` 3 + 1, `"Value"` 7 + 1.
    let names = 7 + 4 + 8;
    // `Time` (its digits + 1), the label (102 + 1), `Value` (`1.0`: 3 + 1).
    let rows = (1..=n).map(|t| t.to_string().len() as u64 + 1 + 103 + 4).collect();
    (body, names, rows)
}

#[test]
fn pq06_the_row_check_comes_before_the_byte_check_of_the_same_row() {
    // 51 samples. The cap of bytes holds the column names and 50 rows.
    let (body, names, rows) = one_series(51);
    let fifty = names + rows[..50].iter().sum::<u64>();
    // Row 51 breaks both caps: the row number is checked first.
    let e = run(&range(), 200, JSON_CT, &body, &caps(50, 1, fifty)).unwrap_err();
    assert_eq!(e, AnswerFault::Rows { effective: 50 });
    // The reader stops at sample 51 before the frame exists: the row error comes first, also when row 50 of the
    // frame would break the byte cap.
    let e = run(&range(), 200, JSON_CT, &body, &caps(50, 1, fifty - 1)).unwrap_err();
    assert_eq!(e, AnswerFault::Rows { effective: 50 });
    // With room for the rows, row 50 breaks the byte cap first.
    let e = run(&range(), 200, JSON_CT, &body, &caps(51, 1, fifty - 1)).unwrap_err();
    assert_eq!(e, AnswerFault::ResultBytes);
    assert_eq!(run(&range(), 200, JSON_CT, &body, &caps(51, 1, fifty + rows[50])).unwrap().rows, 51);
}

#[test]
fn pq06_warnings_of_the_server() {
    let s = saved("p3", "warn_quantile");
    let e = run_saved(&instant(), &s, &caps(100, 10, 1 << 20)).unwrap_err();
    assert_eq!(
        e,
        AnswerFault::Warnings {
            message: "PromQL warning: quantile value should be between 0 and 1, got 2 (1:10)".into()
        }
    );
    // An empty list is no warning. The first line of the first warning, cut at 1,000 bytes.
    let body = r#"{"status":"success","data":{"resultType":"vector","result":[]},"warnings":[]}"#;
    assert_eq!(ok(&instant(), body).rows, 0);
    let long = format!("{}\nsecond line", "é".repeat(600));
    let body =
        json!({"status": "success", "data": {"resultType": "vector", "result": []}, "warnings": [long, "other"]});
    let AnswerFault::Warnings { message } = run(&instant(), 200, JSON_CT, &body.to_string(), &big()).unwrap_err()
    else {
        panic!("warnings expected")
    };
    assert_eq!(message.len(), 1000);
    assert!(message.chars().all(|c| c == 'é'));
    // A warning before the rows: the warning of an answer with a row fault is the fault only when R holds.
    let body = r#"{"status":"success","data":{"resultType":"vector","result":[]},"warnings":[7]}"#;
    assert!(!bad(run(&instant(), 200, JSON_CT, body, &big())).is_empty());
}

#[test]
fn pq06_a_native_histogram_is_refused() {
    let body = vector_body(&[
        json!({"metric": {"a": "1"}, "histogram": [1_794_212_000, {"count": "1", "sum": "1", "buckets": []}]}),
    ]);
    assert_eq!(run(&instant(), 200, JSON_CT, &body, &big()).unwrap_err(), AnswerFault::NativeHistogram);
    let body = matrix_body(&[json!({"metric": {"a": "1"}, "histograms": [[1_794_212_000, {"count": "1"}]]})]);
    assert_eq!(run(&range(), 200, JSON_CT, &body, &big()).unwrap_err(), AnswerFault::NativeHistogram);
    // A null member is no histogram.
    let body = matrix_body(&[json!({"metric": {"a": "1"}, "values": [[1, "1"]], "histograms": null})]);
    assert_eq!(ok(&range(), &body).rows, 1);
}

// ---- pq06: the memory of the reader (8d.6) ----

/// `head`, then `item` `n` times with `,` between, then `tail`.
fn repeat_body(head: &str, item: &str, n: usize, tail: &str) -> String {
    let mut s = String::with_capacity(head.len() + n * (item.len() + 1) + tail.len());
    s.push_str(head);
    for i in 0..n {
        if i > 0 {
            s.push(',');
        }
        s.push_str(item);
    }
    s.push_str(tail);
    s
}

/// A tail that breaks the JSON of an array or an object: a reader that reads it gives a fault of the shape.
const BROKEN: &str = ",{";

const MATRIX_HEAD: &str = r#"{"status":"success","data":{"resultType":"matrix","result":["#;

#[test]
fn pq06_the_reader_stops_at_name_r_plus_1() {
    let head = r#"{"status":"success","data":["#;
    // Name 1,001 stops the reader: it never reads the broken tail.
    let body = repeat_body(head, r#""""#, 1001, BROKEN);
    for plan in [names_plan(), values_plan()] {
        let e = run(&plan, 200, JSON_CT, &body, &caps(1000, 10, 1 << 20)).unwrap_err();
        assert_eq!(e, AnswerFault::Rows { effective: 1000 });
    }
    // With 1,000 names the reader reads to the end and finds the fault of the shape: the object has no end.
    let body = repeat_body(head, r#""""#, 1000, "]");
    bad(run(&names_plan(), 200, JSON_CT, &body, &caps(1000, 10, 1 << 20)));
}

#[test]
fn pq06_the_reader_stops_at_sample_r_plus_1_across_the_series() {
    // Two series of 600 and 401 samples: sample 1,001 stops the reader in the second series.
    let s1 = repeat_body(r#"{"metric":{"a":"1"},"values":["#, r#"[1,"1"]"#, 600, "]}");
    let s2 = repeat_body(r#"{"metric":{"a":"2"},"values":["#, r#"[1,"1"]"#, 401, BROKEN);
    let body = format!("{MATRIX_HEAD}{s1},{s2}");
    for plan in [range(), instant(), marks(1000)] {
        let e = run(&plan, 200, JSON_CT, &body, &caps(1000, 10, 1 << 20)).unwrap_err();
        assert_eq!(e, AnswerFault::Rows { effective: 1000 });
    }
    // A vector: each series is one row.
    let head = r#"{"status":"success","data":{"resultType":"vector","result":["#;
    let body = repeat_body(head, r#"{"metric":{},"value":[1,"1"]}"#, 1001, BROKEN);
    let e = run(&instant(), 200, JSON_CT, &body, &caps(1000, 2000, 1 << 20)).unwrap_err();
    assert_eq!(e, AnswerFault::Rows { effective: 1000 });
    // With 1,000 samples the reader reads to the end: the series has no end.
    let s2 = repeat_body(r#"{"metric":{"a":"2"},"values":["#, r#"[1,"1"]"#, 400, "]");
    bad(run(&range(), 200, JSON_CT, &format!("{MATRIX_HEAD}{s1},{s2}"), &caps(1000, 10, 1 << 20)));
}

#[test]
fn pq06_a_label_name_twice_stops_the_reader_at_once() {
    // The second `a` is the fault, before the reader reads the broken tail.
    let body = format!(r#"{MATRIX_HEAD}{{"values":[],"metric":{{"a":"","b":"","a":""{BROKEN}"#);
    assert_eq!(bad(run(&range(), 200, JSON_CT, &body, &big())), "A label name comes twice in one metric.");
    // One metric with the same name 100,000 times.
    let body = repeat_body(&format!(r#"{MATRIX_HEAD}{{"values":[],"metric":{{"#), r#""a":"""#, 100_000, "}}]}}");
    assert_eq!(bad(run(&range(), 200, JSON_CT, &body, &big())), "A label name comes twice in one metric.");
}

#[test]
fn pq06_the_decoded_answer_stays_under_max_result_bytes() {
    let max = 64 * 1024;
    // 20,000 empty names: a body of 60 kB. The frame takes 60 kB too, but each name takes 24 bytes and more in
    // memory, so the reader stops when the bytes that it keeps pass the cap.
    let head = r#"{"status":"success","data":["#;
    let body = repeat_body(head, r#""""#, 20_000, "]}");
    assert!(body.len() < max as usize);
    let e = run(&names_plan(), 200, JSON_CT, &body, &caps(1_000_000, 10, max)).unwrap_err();
    assert_eq!(e, AnswerFault::ResultBytes);
    // The reader stops at once: it never reads the broken tail.
    let body = repeat_body(head, r#""""#, 20_000, BROKEN);
    let e = run(&names_plan(), 200, JSON_CT, &body, &caps(1_000_000, 10, max)).unwrap_err();
    assert_eq!(e, AnswerFault::ResultBytes);
    // 7,000 samples `[0,"0"]` of one series: a body of 56 kB and a frame of 42 kB, but 112 kB of samples.
    let body = repeat_body(&format!(r#"{MATRIX_HEAD}{{"metric":{{}},"values":["#), r#"[0,"0"]"#, 7000, "]}]}}");
    assert!(body.len() < max as usize);
    let e = run(&range(), 200, JSON_CT, &body, &caps(1_000_000, 10, max)).unwrap_err();
    assert_eq!(e, AnswerFault::ResultBytes);
    // With room, the same answers give their frames.
    assert_eq!(run(&range(), 200, JSON_CT, &body, &caps(1_000_000, 10, 4 * max)).unwrap().rows, 7000);
    let body = repeat_body(head, r#""""#, 20_000, "]}");
    assert_eq!(run(&names_plan(), 200, JSON_CT, &body, &caps(1_000_000, 10, 16 * max)).unwrap().rows, 20_000);
}

#[test]
fn pq06_a_long_text_with_an_escape_counts_its_copy_of_the_parse() {
    // A label value of 300 kB that ends with an escape: the parser copies it into its scratch buffer, and the reader
    // copies it again. The meter counts four times the longest text with an escape before the parse (V-01).
    let max = 1_048_576_u64;
    let long = "a".repeat(300_000);
    let escaped = format!(r#"{MATRIX_HEAD}{{"metric":{{"a":"{long}\\"}},"values":[[1,"1"]]}}]}}}}"#);
    assert!((escaped.len() as u64) < max);
    let e = run(&range(), 200, JSON_CT, &escaped, &caps(1_000_000, 10, max)).unwrap_err();
    assert_eq!(e, AnswerFault::ResultBytes);
    // The same text with no escape needs no copy of the parse: the frame comes.
    let plain = format!(r#"{MATRIX_HEAD}{{"metric":{{"a":"{long}"}},"values":[[1,"1"]]}}]}}}}"#);
    assert_eq!(run(&range(), 200, JSON_CT, &plain, &caps(1_000_000, 10, max)).unwrap().rows, 1);
}

/// A `metric` with the labels `l000`, `l001`, ... with empty values.
fn many_labels(n: usize) -> Value {
    Value::Object((0..n).map(|i| (format!("l{i:03}"), json!(""))).collect())
}

#[test]
fn pq06_timing_more_than_256_label_names_is_a_fault() {
    assert_eq!(hune_core::prom::MAX_PROM_LABEL_COLUMNS, 256);
    // 256 names in one series: 256 label columns. The column names count in the bytes of the frame.
    let f = ok(&range(), &matrix_body(&[json!({"metric": many_labels(256), "values": [[1, "1"]]})]));
    assert_eq!(f.columns.len(), 258);
    // The names: `"Time"` 7, `"Value"` 8, and `"l000"` 6 + 1 for each label. The row: 2, 256 x 3, 4.
    assert_eq!(f.stats.result_bytes, Some(7 + 8 + 256 * 7 + 2 + 256 * 3 + 4));
    // 257 names in one series, or across the series.
    let one = matrix_body(&[json!({"metric": many_labels(257), "values": [[1, "1"]]})]);
    assert_eq!(run(&range(), 200, JSON_CT, &one, &big()).unwrap_err(), AnswerFault::LabelNames);
    let spread: Vec<Value> = (0..257).map(|i| json!({"metric": {format!("l{i}"): "x"}, "value": [1, "1"]})).collect();
    assert_eq!(run(&instant(), 200, JSON_CT, &vector_body(&spread), &big()).unwrap_err(), AnswerFault::LabelNames);
    assert_eq!(ok(&instant(), &vector_body(&spread[..256])).columns.len(), 258);
    // The marks too.
    let marks_body = matrix_body(&[json!({"metric": many_labels(257), "values": [[1, "1"]]})]);
    assert_eq!(run(&marks(1000), 200, JSON_CT, &marks_body, &big()).unwrap_err(), AnswerFault::LabelNames);
    // Name 257 stops the reader at once: one metric with 300,000 names and a broken tail.
    let items: Vec<String> = (0..300_000).map(|i| format!(r#""n{i}":"""#)).collect();
    let body = format!(r#"{MATRIX_HEAD}{{"values":[],"metric":{{{}{BROKEN}"#, items.join(","));
    let start = std::time::Instant::now();
    assert_eq!(run(&range(), 200, JSON_CT, &body, &big()).unwrap_err(), AnswerFault::LabelNames);
    assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
}

#[test]
fn pq06_timing_a_series_with_no_row_makes_no_cell() {
    // One series with 256 labels and one sample, then `n` series with no sample (`values` is empty) or, for the
    // marks, with no active sample. The frame has one row: its work does not grow with series x columns.
    for (n, max_ms) in [(2_000, 500), (50_000, 1_500)] {
        let mut items = vec![json!({"metric": many_labels(256), "values": [[1, "1"]]})];
        items.extend((0..n).map(|k| json!({"metric": {"l000": k.to_string()}, "values": []})));
        let body = matrix_body(&items);
        let c = caps(1_000_000, 100_000, 1 << 30);
        let start = std::time::Instant::now();
        let f = run(&range(), 200, JSON_CT, &body, &c).unwrap();
        let took = start.elapsed();
        assert_eq!((f.rows, f.columns.len()), (1, 258));
        assert!(took.as_millis() < max_ms, "{n} empty series: {took:?}");
        let mut items = vec![json!({"metric": many_labels(256), "values": [[1, "1"]]})];
        items.extend((0..n).map(|k| json!({"metric": {"l000": k.to_string()}, "values": [[1, "0"]]})));
        let body = matrix_body(&items);
        let start = std::time::Instant::now();
        let f = run(&marks(1000), 200, JSON_CT, &body, &c).unwrap();
        let took = start.elapsed();
        assert_eq!((f.rows, f.columns.len()), (1, 258));
        assert!(took.as_millis() < max_ms, "{n} series with no mark: {took:?}");
    }
}

// ---- pq11: the errors ----

#[test]
fn pq11_errors_of_each_status_class() {
    let e = run_saved(&instant(), &saved("p3", "e_parse"), &big()).unwrap_err();
    assert_eq!(
        e,
        AnswerFault::ServerError {
            status: 400,
            error_type: Some("bad_data".into()),
            message: Some("invalid parameter \"query\": 1:5: parse error: unclosed left parenthesis".into()),
        }
    );
    let e = run_saved(&instant(), &saved("p3", "e_m2m"), &big()).unwrap_err();
    let AnswerFault::ServerError { status, error_type, message } = e else { panic!("server error expected") };
    assert_eq!((status, error_type.as_deref()), (422, Some("execution")));
    assert!(message.unwrap().starts_with("found duplicate series for the match group"));
    let e = run_saved(&range(), &saved("p3", "e_maxpoints_11001"), &big()).unwrap_err();
    assert!(matches!(e, AnswerFault::ServerError { status: 400, error_type: Some(t), .. } if t == "bad_data"));
    // A text body, a 404 and a 403 with no JSON.
    for (case, status) in [("e_nopath", 404), ("e_reload", 403), ("e_admin_get", 405)] {
        let e = run_saved(&instant(), &saved("p3", case), &big()).unwrap_err();
        assert_eq!(e, AnswerFault::Status { status }, "{case}");
    }
    // VictoriaMetrics: `errorType` is the status as a text.
    let e = run_saved(&instant(), &saved("vm", "e_parse"), &big()).unwrap_err();
    let AnswerFault::ServerError { status, error_type, message } = e else { panic!("server error expected") };
    assert_eq!((status, error_type.as_deref()), (400, Some("400")));
    assert!(message.unwrap().starts_with("error when executing query="));
    let e = run_saved(&range(), &saved("vm", "e_maxpoints"), &big()).unwrap_err();
    assert!(matches!(e, AnswerFault::ServerError { status: 422, error_type: Some(t), .. } if t == "422"));
    let e = run_saved(&range(), &saved("vm", "mp_30001"), &big()).unwrap_err();
    assert!(matches!(e, AnswerFault::ServerError { status: 422, .. }));
}

#[test]
fn pq11_the_error_type_and_the_message_follow_the_rules() {
    let err = |status: u16, ct: Option<&str>, body: &str| run(&instant(), status, ct, body, &big()).unwrap_err();
    // An error type outside `^[a-z0-9_]{1,32}$` is dropped.
    for t in ["Bad-Type", "UPPER", "", "with space", &"a".repeat(33)] {
        let body = json!({"status": "error", "errorType": t, "error": "x"}).to_string();
        assert_eq!(
            err(400, JSON_CT, &body),
            AnswerFault::ServerError { status: 400, error_type: None, message: Some("x".into()) },
            "{t:?}"
        );
    }
    let t32 = "a".repeat(32);
    let body = json!({"status": "error", "errorType": t32, "error": "x"}).to_string();
    assert_eq!(
        err(500, JSON_CT, &body),
        AnswerFault::ServerError { status: 500, error_type: Some(t32), message: Some("x".into()) }
    );
    // The first line of the message, cut at 1,000 bytes at a character boundary.
    let body =
        json!({"status": "error", "errorType": "x", "error": format!("{}\nsecond", "é".repeat(700))}).to_string();
    let AnswerFault::ServerError { message: Some(m), .. } = err(422, JSON_CT, &body) else {
        panic!("server error expected")
    };
    assert_eq!(m.len(), 1000);
    // A missing or a wrong member gives `None`. The unknown members are ignored.
    let body = r#"{"status":"error","extra":[1],"errorType":5,"error":{"a":1}}"#;
    assert_eq!(err(400, JSON_CT, body), AnswerFault::ServerError { status: 400, error_type: None, message: None });
    // No error status, no JSON body, no JSON content type, or a body that is not an object: the bare status.
    assert_eq!(err(502, JSON_CT, "<html>bad gateway</html>"), AnswerFault::Status { status: 502 });
    assert_eq!(err(503, Some("text/html"), r#"{"status":"error"}"#), AnswerFault::Status { status: 503 });
    assert_eq!(err(503, None, r#"{"status":"error"}"#), AnswerFault::Status { status: 503 });
    assert_eq!(err(500, JSON_CT, r#"{"status":"success","data":[]}"#), AnswerFault::Status { status: 500 });
    assert_eq!(err(500, JSON_CT, "[1]"), AnswerFault::Status { status: 500 });
    assert_eq!(err(301, JSON_CT, ""), AnswerFault::Status { status: 301 });
    assert_eq!(err(499, JSON_CT, &"x".repeat(100)), AnswerFault::Status { status: 499 });
    // A status 204 or 206 is not 200.
    assert_eq!(err(204, JSON_CT, ""), AnswerFault::Status { status: 204 });
    // The content type: case and parameters.
    let body = r#"{"status":"error","errorType":"timeout","error":"e"}"#;
    assert!(matches!(
        err(503, Some("Application/JSON; charset=utf-8"), body),
        AnswerFault::ServerError { status: 503, .. }
    ));
}

#[test]
fn pq11_an_answer_that_breaks_8d6_is_a_bad_response() {
    let c = &big();
    let one = |label: &str, v: &str| vector_body(&[json!({"metric": {label: "x"}, "value": [1, v]})]);
    // The content type of a 200.
    assert!(bad(run(&instant(), 200, Some("text/plain"), "{}", c)).contains("Content-Type"));
    assert!(bad(run(&instant(), 200, None, "{}", c)).contains("Content-Type"));
    assert!(!bad(run(&instant(), 200, Some("application/jsonx"), "{}", c)).is_empty());
    // The envelope.
    for body in [
        "",
        "null",
        "[]",
        "{",
        r#"{"status":"success"}"#,
        r#"{"data":{"resultType":"vector","result":[]}}"#,
        r#"{"status":"error","errorType":"x","error":"y"}"#,
        r#"{"status":"ok","data":{"resultType":"vector","result":[]}}"#,
        r#"{"status":5,"data":{"resultType":"vector","result":[]}}"#,
        r#"{"status":"success","status":"success","data":{"resultType":"vector","result":[]}}"#,
        r#"{"status":"success","data":{"resultType":"vector","result":[]}} x"#,
        r#"{"status":"success","data":{"resultType":"vector","result":[]},"warnings":"w"}"#,
        r#"{"status":"success","data":{"resultType":"nope","result":[]}}"#,
        r#"{"status":"success","data":{"result":[]}}"#,
        r#"{"status":"success","data":{"resultType":"vector"}}"#,
        r#"{"status":"success","data":{"resultType":"vector","result":{}}}"#,
        r#"{"status":"success","data":{"resultType":"vector","resultType":"vector","result":[]}}"#,
        r#"{"status":"success","data":[]}"#,
    ] {
        let e = run(&instant(), 200, JSON_CT, body, c);
        let m = bad(e);
        assert!(!m.is_empty() && m.is_ascii(), "{body}: {m}");
    }
    // The shape of a series and of a sample.
    for (label, v) in [("a", "abc"), ("a", ""), ("a", "Inf"), ("a", "inf"), ("a", "1e999"), ("a", "0x1"), ("a", "1 ")] {
        bad(run(&instant(), 200, JSON_CT, &one(label, v), c));
    }
    for sample in [
        json!([1]),
        json!([1, "1", 3]),
        json!(["1", "1"]),
        json!([1, 1]),
        json!([1, null]),
        json!({"a": 1}),
        json!([-1, "1"]),
        json!([4_294_967_296u64, "1"]),
        json!([4_294_967_295.999_5, "1"]),
        json!([1.0001, "1"]),
        json!(null),
    ] {
        let body = vector_body(&[json!({"metric": {}, "value": sample})]);
        bad(run(&instant(), 200, JSON_CT, &body, c));
    }
    let body = r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1.5e0,"1"]}]}}"#;
    bad(run(&instant(), 200, JSON_CT, body, c));
    for item in [
        json!({"value": [1, "1"]}),
        json!({"metric": {}}),
        json!({"metric": {"a": 1}, "value": [1, "1"]}),
        json!({"metric": [], "value": [1, "1"]}),
        json!({"metric": {}, "values": [[1, "1"]]}),
        json!(5),
    ] {
        bad(run(&instant(), 200, JSON_CT, &vector_body(&[item]), c));
    }
    bad(run(&range(), 200, JSON_CT, &matrix_body(&[json!({"metric": {}, "value": [1, "1"]})]), c));
    // A duplicate label name in one metric.
    let body = r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"a":"1","b":"2","a":"3"},"value":[1,"1"]}]}}"#;
    assert!(bad(run(&instant(), 200, JSON_CT, body, c)).contains("twice"));
    // A range plan takes a matrix only. A names plan takes an array of texts.
    assert!(bad(run(&range(), 200, JSON_CT, &vector_body(&[]), c)).contains("range"));
    bad(run(&range(), 200, JSON_CT, r#"{"status":"success","data":{"resultType":"scalar","result":[1,"1"]}}"#, c));
    for body in [
        r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#,
        r#"{"status":"success","data":["a",1]}"#,
        r#"{"status":"success","data":["a",null]}"#,
        r#"{"status":"success","data":null}"#,
    ] {
        bad(run(&names_plan(), 200, JSON_CT, body, c));
    }
    // A scalar and a string with the wrong shape.
    bad(run(&instant(), 200, JSON_CT, r#"{"status":"success","data":{"resultType":"scalar","result":[1,"x"]}}"#, c));
    bad(run(&instant(), 200, JSON_CT, r#"{"status":"success","data":{"resultType":"scalar","result":[]}}"#, c));
    bad(run(&instant(), 200, JSON_CT, r#"{"status":"success","data":{"resultType":"string","result":[1,5]}}"#, c));
    // The message holds no byte of the answer.
    let body =
        r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"SECRET-VALUE"]}]}}"#;
    assert!(!bad(run(&instant(), 200, JSON_CT, body, c)).contains("SECRET"));
    let body = r#"{"status":"SECRET-STATUS","data":{"resultType":"vector","result":[]}}"#;
    assert!(!bad(run(&instant(), 200, JSON_CT, body, c)).contains("SECRET"));
}

#[test]
fn pq11_a_body_that_is_not_utf8_is_refused() {
    let mut body = br#"{"status":"success","data":{"resultType":"string","result":[1,"a"#.to_vec();
    body.extend_from_slice(&[0xff, 0xfe]);
    body.extend_from_slice(br#""]}}"#);
    let e = decode_frame(&instant(), 200, JSON_CT, &body, &big(), "q".into(), stats()).unwrap_err();
    assert_eq!(e, AnswerFault::NotUtf8);
    // A body that is not UTF-8 with a status other than 200 is a bare status.
    let e = decode_frame(&instant(), 500, JSON_CT, &body, &big(), "q".into(), stats()).unwrap_err();
    assert_eq!(e, AnswerFault::Status { status: 500 });
}

#[test]
fn pq11_a_deep_or_hostile_body_does_not_panic() {
    let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
    for plan in [instant(), range(), names_plan(), marks(1000)] {
        bad(run(&plan, 200, JSON_CT, &deep, &big()));
        bad(run(&plan, 200, JSON_CT, &format!(r#"{{"status":"success","data":{deep}}}"#), &big()));
    }
    let _ = run(&instant(), 200, JSON_CT, &format!(r#"{{"status":"error","x":{deep}}}"#), &big());
    let _ = run(&instant(), 400, JSON_CT, &format!(r#"{{"status":"error","x":{deep}}}"#), &big());
}

// ---- pq14: the marks of 7.58 ----

/// The frame of the marks of one series with the samples `(seconds, value)` at the step `step_s`.
fn marks_of(step_s: u64, samples: &[(i64, &str)]) -> Frame {
    let values: Vec<Value> = samples.iter().map(|(t, v)| json!([t, v])).collect();
    let body = matrix_body(&[json!({"metric": {"a": "x"}, "values": values})]);
    run(&marks(step_s * 1000), 200, JSON_CT, &body, &big()).expect("the marks")
}

fn regions(f: &Frame) -> Vec<(i64, i64)> {
    let (t, e) = (col(f, 0), col(f, 1));
    t.iter().zip(&e).map(|(a, b)| (a.as_i64().unwrap(), b.as_i64().unwrap())).collect()
}

#[test]
fn pq14_the_example_of_7_58() {
    // The values 0, 1, 1, 0, 1 at 0, 60, 120, 180 and 240 s, with I = 60 s: the region 60 to 120 and the point 240.
    let f = marks_of(60, &[(0, "0"), (60, "1"), (120, "1"), (180, "0"), (240, "1")]);
    assert_eq!(names(&f), ["Time", "TimeEnd", "a"]);
    assert_eq!(f.columns[0].kind, Kind::Time);
    assert_eq!(f.columns[1].kind, Kind::Time);
    assert_eq!(f.columns[2].kind, Kind::Text);
    let types: Vec<&str> = f.columns.iter().map(|c| c.type_text.as_str()).collect();
    assert_eq!(types, ["timestamp", "timestamp", "label"]);
    assert_eq!(regions(&f), [(60, 120), (240, 240)]);
    assert_eq!(col(&f, 2), [json!("x"), json!("x")]);
    assert_eq!(f.interval_ms, Some(60_000));
    // The server then makes the marks: a point has no end.
    let marks = annotations_from_frame(&f).unwrap();
    assert_eq!((marks[0].time_ms, marks[0].end_ms), (60_000, Some(120_000)));
    assert_eq!((marks[1].time_ms, marks[1].end_ms), (240_000, None));
}

#[test]
fn pq14_active_samples_follow_the_rule_of_grafana() {
    // Above 0 is active. 0, a negative value and NaN are not. +Inf is active. -Inf is not.
    let f =
        marks_of(10, &[(10, "0"), (20, "-1"), (30, "NaN"), (40, "+Inf"), (50, "1e-300"), (60, "-Inf"), (70, "0.5")]);
    assert_eq!(regions(&f), [(40, 50), (70, 70)]);
    assert_eq!(marks_of(10, &[(10, "0"), (20, "-5"), (30, "NaN"), (40, "-Inf")]).rows, 0);
}

#[test]
fn pq14_a_gap_of_one_step_extends_the_region_and_more_closes_it() {
    // The next active time at most `I` after the end: the same region.
    assert_eq!(regions(&marks_of(60, &[(0, "1"), (60, "1"), (120, "1")])), [(0, 120)]);
    // An inactive sample between them leaves a gap of 2 steps: two regions.
    assert_eq!(regions(&marks_of(60, &[(0, "1"), (60, "0"), (120, "1")])), [(0, 0), (120, 120)]);
    // A gap of exactly `I` after the last active sample extends. A gap of `I` + 1 ms does not.
    assert_eq!(regions(&marks_of(60, &[(0, "1"), (60, "1"), (100, "0"), (120, "1")])), [(0, 120)]);
    let body = matrix_body(&[json!({"metric": {}, "values": [[0, "1"], [60.001, "1"]]})]);
    let f = run(&marks(60_000), 200, JSON_CT, &body, &big()).unwrap();
    assert_eq!(f.rows, 2);
    assert_eq!(col(&f, 1), [json!(0), json!(60.001)]);
    // The gap counts from the end of the region, not from its start.
    assert_eq!(
        regions(&marks_of(60, &[(0, "1"), (60, "1"), (120, "1"), (180, "1"), (300, "1")])),
        [(0, 180), (300, 300)]
    );
    // One sample is a point: `TimeEnd` is `Time`.
    assert_eq!(regions(&marks_of(60, &[(120, "7")])), [(120, 120)]);
}

#[test]
fn pq14_the_rows_come_in_the_order_of_the_series_then_of_the_time() {
    let body = matrix_body(&[
        json!({"metric": {"name": "b"}, "values": [[10, "1"], [100, "1"]]}),
        json!({"metric": {"name": "a", "title": "T"}, "values": [[50, "1"]]}),
        json!({"metric": {}, "values": [[5, "1"]]}),
    ]);
    let f = run(&marks(1000), 200, JSON_CT, &body, &big()).unwrap();
    assert_eq!(names(&f), ["Time", "TimeEnd", "name", "title"]);
    // The sorted order: the empty set, then `name=a`, then `name=b`.
    assert_eq!(col(&f, 0), [json!(5), json!(50), json!(10), json!(100)]);
    assert_eq!(col(&f, 2), [json!(null), json!("a"), json!("b"), json!("b")]);
    assert_eq!(col(&f, 3), [json!(null), json!("T"), json!(null), json!(null)]);
    // The labels `title`, `text` and `tags` give the roles of their names (7.37).
    let marks = annotations_from_frame(&f).unwrap();
    assert_eq!(marks.len(), 4);
    assert_eq!(marks.iter().find(|m| m.time_ms == 50_000).unwrap().title, "T");
}

#[test]
fn pq14_an_empty_answer_has_the_columns_and_no_row() {
    let f = run(&marks(1000), 200, JSON_CT, &matrix_body(&[]), &big()).unwrap();
    assert_eq!(names(&f), ["Time", "TimeEnd"]);
    assert_eq!(f.rows, 0);
    assert!(annotations_from_frame(&f).unwrap().is_empty());
    // A series with no active sample gives no row, but its label columns stay.
    let f = marks_of(60, &[(0, "0")]);
    assert_eq!(names(&f), ["Time", "TimeEnd", "a"]);
    assert_eq!(f.rows, 0);
}

#[test]
fn pq14_the_caps_apply_to_the_samples_and_to_the_marks() {
    let samples = [(0, "1"), (100, "1"), (200, "0"), (300, "1")];
    let values: Vec<Value> = samples.iter().map(|(t, v)| json!([t, v])).collect();
    let body = matrix_body(&[json!({"metric": {"a": "x"}, "values": values})]);
    // Four samples, two regions: `R` = 3 refuses the samples, `R` = 4 passes.
    let go = |r: u64, bytes: u64| run(&marks(100_000), 200, JSON_CT, &body, &caps(r, 10, bytes));
    assert_eq!(go(4, 1 << 20).unwrap().rows, 2);
    assert_eq!(go(3, 1 << 20).unwrap_err(), AnswerFault::Rows { effective: 3 });
    let ok_bytes = go(4, 1 << 20).unwrap().stats.result_bytes.unwrap();
    // The names: `"Time"` 6 + 1, `"TimeEnd"` 9 + 1, `"a"` 3 + 1 = 21. Row 1: `0` and `100`, label `"x"`:
    // (1+1) + (3+1) + (3+1) = 10. Row 2: `300`, `300`, `"x"`: 4 + 4 + 4 = 12.
    assert_eq!(ok_bytes, 21 + 22);
    // The cap is exact. With a label of 1,000 bytes on each mark, the frame is larger than the decoded answer, so
    // the frame count meets the cap first. Row 1: 2 + 4 + (1002 + 1). Row 2: 4 + 4 + (1002 + 1).
    let long = matrix_body(&[json!({"metric": {"a": "x".repeat(1000)}, "values": values})]);
    let go = |bytes: u64| run(&marks(100_000), 200, JSON_CT, &long, &caps(4, 10, bytes));
    let exact = 21 + (2 + 4 + 1003) + (4 + 4 + 1003);
    assert_eq!(go(1 << 20).unwrap().stats.result_bytes, Some(exact));
    assert_eq!(go(exact).unwrap().rows, 2);
    assert_eq!(go(exact - 1).unwrap_err(), AnswerFault::ResultBytes);
    // The series cap, and the warnings, come first.
    let e = run(&marks(100_000), 200, JSON_CT, &body, &caps(100, 0, 1 << 20)).unwrap_err();
    assert_eq!(e, AnswerFault::Series { count: 1 });
    // A native histogram is refused for the marks too.
    let h = matrix_body(&[json!({"metric": {}, "histograms": [[1, {"count": "1"}]]})]);
    assert_eq!(run(&marks(1000), 200, JSON_CT, &h, &big()).unwrap_err(), AnswerFault::NativeHistogram);
}

#[test]
fn pq14_the_backfill_series_are_active_from_the_second_sample() {
    // `spike_bf` has the values 0, 1, 2, ...: the first sample is not active, the others are. With a step of
    // 15 s, one region for each series, from the second sample to the last.
    let f = golden(&marks(15_000), "p3", "qr_backfill");
    assert_eq!(f.rows, 3);
    assert_eq!(col(&f, 0), [json!(1_794_211_215), json!(1_794_211_200), json!(1_794_211_200)]);
    assert_eq!(col(&f, 1)[0], json!(1_794_212_985));
}

// ---- pq01: the probe ----

type ProbeCheck = fn(u16, Option<&str>, &[u8]) -> Result<(), ProbeFault>;

fn check_saved(check: ProbeCheck, server: &str, case: &str) -> Result<(), ProbeFault> {
    let s = saved(server, case);
    check(s.status, s.content_type.as_deref(), s.body.as_bytes())
}

fn flags_body(items: &[(&str, &str)]) -> String {
    let mut m = serde_json::Map::new();
    for (k, v) in items {
        m.insert((*k).to_owned(), json!(v));
    }
    json!({"status": "success", "data": m}).to_string()
}

const FOUR_OFF: [(&str, &str); 4] = [
    ("web.enable-admin-api", "false"),
    ("web.enable-lifecycle", "false"),
    ("web.enable-remote-write-receiver", "false"),
    ("web.enable-otlp-receiver", "false"),
];

#[test]
fn pq01_p0_reads_the_version() {
    for (server, case, version) in [
        ("p3", "buildinfo", "3.16.0"),
        ("p3a", "buildinfo", "3.16.0"),
        ("p2", "buildinfo", "2.53.5"),
        ("vm", "buildinfo", "2.24.0"),
    ] {
        let s = saved(server, case);
        assert_eq!(
            check_buildinfo(s.status, s.content_type.as_deref(), s.body.as_bytes()),
            Ok(version.to_owned()),
            "{server}"
        );
    }
    let p0 = |status: u16, ct: Option<&str>, body: &str| check_buildinfo(status, ct, body.as_bytes());
    let shape = |r: Result<String, ProbeFault>| match r {
        Err(ProbeFault::Shape { message }) => message,
        other => panic!("shape fault expected, got {other:?}"),
    };
    assert_eq!(p0(404, JSON_CT, ""), Err(ProbeFault::Status { status: 404 }));
    assert_eq!(p0(401, Some("text/plain"), "no"), Err(ProbeFault::Status { status: 401 }));
    assert_eq!(p0(302, None, ""), Err(ProbeFault::Status { status: 302 }));
    assert!(shape(p0(200, Some("text/html"), "<html>")).starts_with("P0:"));
    assert!(shape(p0(200, None, r#"{"status":"success","data":{"version":"1"}}"#)).starts_with("P0:"));
    for body in [
        "",
        "[]",
        r#"{"status":"success"}"#,
        r#"{"status":"success","data":{}}"#,
        r#"{"status":"success","data":{"version":5}}"#,
        r#"{"status":"success","data":{"version":""}}"#,
        r#"{"status":"error","data":{"version":"1"}}"#,
        r#"{"data":{"version":"1"}}"#,
        r#"{"status":"success","data":"3.16.0"}"#,
    ] {
        assert!(shape(p0(200, JSON_CT, body)).starts_with("P0:"), "{body}");
    }
    let v64 = "v".repeat(64);
    let body = |v: &str| json!({"status": "success", "data": {"version": v}}).to_string();
    assert_eq!(p0(200, JSON_CT, &body(&v64)), Ok(v64.clone()));
    assert!(shape(p0(200, JSON_CT, &body(&"v".repeat(65)))).starts_with("P0:"));
    assert_eq!(p0(200, JSON_CT, &body("x")), Ok("x".into()));
}

#[test]
fn pq01_p1_wants_a_vector_with_one_series_and_the_value_one() {
    assert_eq!(check_saved(check_vector_one, "p3", "q_vector1"), Ok(()));
    assert_eq!(check_saved(check_vector_one, "vm", "q_vector1"), Ok(()));
    let p1 = |status: u16, ct: Option<&str>, body: &str| check_vector_one(status, ct, body.as_bytes());
    let one = |label: &str, v: &str| {
        vector_body(&[
            json!({"metric": if label.is_empty() { json!({}) } else { json!({label: "x"}) }, "value": [1, v]}),
        ])
    };
    assert_eq!(p1(200, JSON_CT, &one("", "1")), Ok(()));
    assert_eq!(p1(200, JSON_CT, &one("", "1.0")), Ok(()));
    assert_eq!(p1(200, JSON_CT, &one("", "+1e0")), Ok(()));
    assert_eq!(p1(503, JSON_CT, ""), Err(ProbeFault::Status { status: 503 }));
    let shape =
        |r: Result<(), ProbeFault>| matches!(r, Err(ProbeFault::Shape { message }) if message.starts_with("P1:"));
    assert!(shape(p1(200, JSON_CT, &one("", "2"))));
    assert!(shape(p1(200, JSON_CT, &one("", "NaN"))));
    assert!(shape(p1(200, JSON_CT, &one("a", "1"))));
    assert!(shape(p1(200, JSON_CT, &vector_body(&[]))));
    assert!(shape(p1(
        200,
        JSON_CT,
        &vector_body(&[json!({"metric": {}, "value": [1, "1"]}), json!({"metric": {"a": "1"}, "value": [1, "1"]})])
    )));
    assert!(shape(p1(200, JSON_CT, &matrix_body(&[json!({"metric": {}, "values": [[1, "1"]]})]))));
    assert!(shape(p1(200, JSON_CT, r#"{"status":"success","data":{"resultType":"scalar","result":[1,"1"]}}"#)));
    assert!(shape(p1(200, JSON_CT, "{")));
    assert!(shape(p1(200, Some("text/plain"), &one("", "1"))));
    assert!(shape(p1(
        200,
        JSON_CT,
        r#"{"status":"error","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"1"]}]}}"#
    )));
}

#[test]
fn pq01_p2_reads_the_four_flags() {
    // Prometheus 3.16.0 with the four flags off.
    assert_eq!(check_saved(check_flags, "p3", "flags"), Ok(()));
    // The second server with the four flags on: the first flag of the table.
    assert_eq!(check_saved(check_flags, "p3a", "flags"), Err(ProbeFault::Flag { name: "web.enable-admin-api".into() }));
    // Prometheus 2.53.5 has no flag `web.enable-otlp-receiver`: a missing flag fails.
    assert_eq!(
        check_saved(check_flags, "p2", "flags"),
        Err(ProbeFault::Flag { name: "web.enable-otlp-receiver".into() })
    );
    // VictoriaMetrics has no route `flags`.
    assert_eq!(check_saved(check_flags, "vm", "path_api_v1_status_flags"), Err(ProbeFault::Status { status: 400 }));
}

#[test]
fn pq01_p2_names_the_first_flag_that_fails_in_the_order_of_the_table() {
    let p2 = |items: &[(&str, &str)]| check_flags(200, JSON_CT, flags_body(items).as_bytes());
    assert_eq!(p2(&FOUR_OFF), Ok(()));
    let with = |name: &str, value: &str| -> Vec<(String, String)> {
        FOUR_OFF
            .iter()
            .map(|(k, v)| ((*k).to_owned(), if *k == name { value.to_owned() } else { (*v).to_owned() }))
            .collect()
    };
    for (name, _) in FOUR_OFF {
        for bad in ["true", "", "False", "0", "yes"] {
            let items = with(name, bad);
            let items: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            assert_eq!(p2(&items), Err(ProbeFault::Flag { name: name.into() }), "{name}={bad}");
        }
    }
    // Two flags fail: the first of the table wins, whatever the order of the members.
    let all_on: Vec<(&str, &str)> = FOUR_OFF.iter().rev().map(|(k, _)| (*k, "true")).collect();
    assert_eq!(p2(&all_on), Err(ProbeFault::Flag { name: "web.enable-admin-api".into() }));
    let mut two = FOUR_OFF.to_vec();
    two[2].1 = "true";
    two[3].1 = "true";
    assert_eq!(p2(&two), Err(ProbeFault::Flag { name: "web.enable-remote-write-receiver".into() }));
    // A missing flag fails, in the order of the table.
    for (skip, (name, _)) in FOUR_OFF.iter().enumerate() {
        let items: Vec<(&str, &str)> =
            FOUR_OFF.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, x)| *x).collect();
        assert_eq!(p2(&items), Err(ProbeFault::Flag { name: (*name).into() }), "skip {skip}");
    }
    // Mimir answers an empty object.
    assert_eq!(p2(&[]), Err(ProbeFault::Flag { name: "web.enable-admin-api".into() }));
}

#[test]
fn pq01_p2_reads_enable_feature_as_a_list() {
    let p2 = |feature: Option<&str>| {
        let mut items = FOUR_OFF.to_vec();
        if let Some(f) = feature {
            items.push(("enable-feature", f));
        }
        check_flags(200, JSON_CT, flags_body(&items).as_bytes())
    };
    let fault = Err(ProbeFault::Flag { name: "enable-feature".into() });
    assert_eq!(p2(None), Ok(()));
    assert_eq!(p2(Some("")), Ok(()));
    assert_eq!(p2(Some("exemplar-storage,native-histograms")), Ok(()));
    assert_eq!(p2(Some("remote-write-receiver-x")), Ok(()));
    assert_eq!(p2(Some("remote-write-receiver")), fault);
    assert_eq!(p2(Some("otlp-write-receiver")), fault);
    assert_eq!(p2(Some("exemplar-storage,remote-write-receiver,native-histograms")), fault);
    assert_eq!(p2(Some("exemplar-storage, otlp-write-receiver")), fault);
    assert_eq!(p2(Some(" otlp-write-receiver ")), fault);
    // The flag table order: a failing flag of the four comes before `enable-feature`.
    let items = [("web.enable-lifecycle", "true"), ("enable-feature", "otlp-write-receiver")];
    let mut all = FOUR_OFF.to_vec();
    all[1] = items[0];
    all.push(items[1]);
    assert_eq!(
        check_flags(200, JSON_CT, flags_body(&all).as_bytes()),
        Err(ProbeFault::Flag { name: "web.enable-lifecycle".into() })
    );
}

#[test]
fn pq01_p2_refuses_a_broken_answer() {
    let shape = |status: u16, ct: Option<&str>, body: &str| check_flags(status, ct, body.as_bytes());
    assert_eq!(shape(404, JSON_CT, ""), Err(ProbeFault::Status { status: 404 }));
    assert_eq!(shape(401, None, ""), Err(ProbeFault::Status { status: 401 }));
    for (ct, body) in [
        (Some("text/plain"), r#"{"status":"success","data":{}}"#),
        (JSON_CT, ""),
        (JSON_CT, "[]"),
        (JSON_CT, r#"{"status":"success","data":[]}"#),
        (JSON_CT, r#"{"status":"success"}"#),
        (JSON_CT, r#"{"status":"error","data":{}}"#),
        (JSON_CT, r#"{"status":"success","data":{"web.enable-admin-api":false}}"#),
        (JSON_CT, r#"{"status":"success","data":{"web.enable-admin-api":"false","web.enable-admin-api":"false"}}"#),
    ] {
        assert!(
            matches!(shape(200, ct, body), Err(ProbeFault::Shape { message }) if message.starts_with("P2:")),
            "{body}"
        );
    }
    // The other flags may hold any value.
    let body = r#"{"status":"success","data":{"a":1,"b":[2],"web.enable-admin-api":"false","web.enable-lifecycle":"false","web.enable-remote-write-receiver":"false","web.enable-otlp-receiver":"false"}}"#;
    assert_eq!(shape(200, JSON_CT, body), Ok(()));
}

#[test]
fn pq01_p2_refuses_a_repeated_status_or_data() {
    // A repeated member of the top object is a fault, as in the envelope of a query: the probe never takes the last
    // copy of a member.
    let on = r#"{"web.enable-admin-api":"true","web.enable-lifecycle":"true","web.enable-remote-write-receiver":"true","web.enable-otlp-receiver":"true"}"#;
    let off = r#"{"web.enable-admin-api":"false","web.enable-lifecycle":"false","web.enable-remote-write-receiver":"false","web.enable-otlp-receiver":"false"}"#;
    for body in [
        format!(r#"{{"status":"success","data":{on},"data":{off}}}"#),
        format!(r#"{{"status":"error","data":{off},"status":"success"}}"#),
        format!(r#"{{"status":"success","status":"success","data":{off}}}"#),
    ] {
        let got = check_flags(200, JSON_CT, body.as_bytes());
        assert!(matches!(&got, Err(ProbeFault::Shape { message }) if message.starts_with("P2:")), "{body}: {got:?}");
    }
    // The same answer with each member once passes.
    assert_eq!(check_flags(200, JSON_CT, format!(r#"{{"status":"success","data":{off}}}"#).as_bytes()), Ok(()));
    // P0 follows the same rule for `status`, `data` and `data.version`.
    for body in [
        r#"{"status":"success","data":{"version":"1"},"data":{"version":"2"}}"#,
        r#"{"status":"error","data":{"version":"1"},"status":"success"}"#,
        r#"{"status":"success","data":{"version":"1","version":"2"}}"#,
    ] {
        let got = check_buildinfo(200, JSON_CT, body.as_bytes());
        assert!(matches!(&got, Err(ProbeFault::Shape { message }) if message.starts_with("P0:")), "{body}: {got:?}");
    }
}

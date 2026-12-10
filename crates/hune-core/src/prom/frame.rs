// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frames of a Prometheus answer (7.57, 7.58) and the count of 8d.6. Pure: no I/O.
//!
//! The builders check the caps row by row, before they make a cell. A row number `R + 1` is the fault
//! [`AnswerFault::Rows`]. The count of bytes adds, for each column name and each value of the frame, the length of
//! its JSON text plus 1. A cell that does not fit gives [`AnswerFault::ResultBytes`] before the cell exists.
//!
//! The work of a frame is linear in its rows times its columns. A series with no row makes no cell, and the frame
//! has at most 256 label columns (8d.6).

use crate::frame::{Frame, FrameBuilder, FrameStats};
use crate::prom::answer::{AnswerFault, FrameCaps};
use crate::prom::wire::{Sample, Series};

/// The type texts that give the right kind to a column. The builder replaces them with the names of 7.57.
const KIND_TIME: &str = "DateTime64(3)";
const KIND_TEXT: &str = "Nullable(String)";
const KIND_NUMBER: &str = "Float64";

/// What the frame gets from the caller: the query id, the statistics and the interval.
pub(crate) struct Meta {
    pub query_id: String,
    pub stats: FrameStats,
    pub interval_ms: Option<u64>,
}

/// The rows and the bytes that a frame can still take.
struct Room {
    max_rows: u64,
    max_bytes: u64,
    rows: u64,
    bytes: u64,
}

impl Room {
    fn new(caps: &FrameCaps) -> Self {
        Room { max_rows: caps.max_rows, max_bytes: caps.max_result_bytes, rows: 0, bytes: 0 }
    }

    /// Counts the column names: for each name, the length of its JSON text plus 1.
    fn names<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> Result<(), AnswerFault> {
        for n in names {
            self.bytes = self.bytes.saturating_add(escaped_len(n) + 1);
        }
        if self.bytes > self.max_bytes {
            return Err(AnswerFault::ResultBytes);
        }
        Ok(())
    }

    /// Counts one row of `bytes` bytes. The row number is checked first.
    fn take(&mut self, bytes: u64) -> Result<(), AnswerFault> {
        self.rows += 1;
        if self.rows > self.max_rows {
            return Err(AnswerFault::Rows { effective: self.max_rows });
        }
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.max_bytes {
            return Err(AnswerFault::ResultBytes);
        }
        Ok(())
    }
}

/// Writes epoch milliseconds as Unix seconds with 3 decimals at most and no zero at the end (7.51).
pub(crate) fn push_seconds(out: &mut String, ms: i64) {
    use std::fmt::Write;
    out.clear();
    let abs = ms.unsigned_abs();
    if ms < 0 {
        out.push('-');
    }
    let (s, frac) = (abs / 1000, abs % 1000);
    let _ = write!(out, "{s}");
    if frac != 0 {
        let _ = write!(out, ".{frac:03}");
        while out.ends_with('0') {
            out.pop();
        }
    }
}

/// The length of `s` as a JSON string, with the two quote marks: `"` and `\` take 2 bytes, `\n`, `\r` and `\t`
/// take 2 bytes, another control character takes 6 bytes.
pub(crate) fn escaped_len(s: &str) -> u64 {
    2 + s
        .bytes()
        .map(|b| match b {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' => 2u64,
            0..=0x1f => 6,
            _ => 1,
        })
        .sum::<u64>()
}

/// The cell of a value: the digits of the JSON number, or `nan`, `inf` and `-inf` for the specials, and the length
/// of the JSON text of the cell.
fn value_cell(v: f64, buf: &mut ryu::Buffer) -> (&str, u64) {
    if v.is_nan() {
        ("nan", 5)
    } else if v == f64::INFINITY {
        ("inf", 5)
    } else if v == f64::NEG_INFINITY {
        ("-inf", 6)
    } else {
        let t = buf.format_finite(v);
        (t, t.len() as u64)
    }
}

/// Puts the value of each label column of `s` into `out`, one cell for each column: `null` when the series has no
/// such label. It gives the bytes of these cells. The index of a label of `s` is its column.
fn label_cells<'a>(s: &'a Series, out: &mut [Option<&'a str>]) -> u64 {
    out.fill(None);
    // A `null` cell takes 4 + 1 bytes.
    let mut bytes = 5 * out.len() as u64;
    for (i, v) in &s.labels {
        out[usize::from(*i)] = Some(v.as_str());
        bytes = bytes - 5 + escaped_len(v) + 1;
    }
    bytes
}

fn builder(names: Vec<String>, types: Vec<&'static str>) -> Result<FrameBuilder, AnswerFault> {
    FrameBuilder::new(names, types.into_iter().map(str::to_owned).collect())
        .map_err(|_| internal("The frame has no column."))
}

fn internal(message: &str) -> AnswerFault {
    AnswerFault::BadResponse { message: message.to_owned() }
}

fn finish(b: FrameBuilder, types: &[&str], bytes: u64, meta: Meta) -> Frame {
    let stats = FrameStats { read_rows: None, read_bytes: None, result_bytes: Some(bytes), ..meta.stats };
    let mut frame = b.finish(meta.query_id, stats);
    for (col, t) in frame.columns.iter_mut().zip(types) {
        col.type_text = (*t).to_owned();
    }
    frame.interval_ms = meta.interval_ms;
    frame
}

/// The frame of a `matrix` or a `vector` (7.57): `Time`, one column for each label name, `Value`. `labels` holds
/// the label names in byte order, and the index of a label of a series is its place in `labels`. The series MUST
/// be sorted. The frame has one row for each sample.
pub(crate) fn samples_frame(
    series: &[Series],
    labels: &[String],
    caps: &FrameCaps,
    meta: Meta,
) -> Result<Frame, AnswerFault> {
    let mut names = vec!["Time".to_owned()];
    names.extend(labels.iter().cloned());
    names.push("Value".to_owned());
    let mut proxies = vec![KIND_TIME];
    proxies.extend(std::iter::repeat_n(KIND_TEXT, labels.len()));
    proxies.push(KIND_NUMBER);
    let mut types = vec!["timestamp"];
    types.extend(std::iter::repeat_n("label", labels.len()));
    types.push("float");
    let mut room = Room::new(caps);
    room.names(names.iter().map(String::as_str))?;
    let mut b = builder(names, proxies)?;
    let mut cells: Vec<Option<&str>> = vec![None; labels.len()];
    let (mut time_buf, mut num_buf) = (String::new(), ryu::Buffer::new());
    for s in series.iter().filter(|s| !s.samples.is_empty()) {
        let label_bytes = label_cells(s, &mut cells);
        for &(t, v) in &s.samples {
            push_seconds(&mut time_buf, t);
            let (value, value_len) = value_cell(v, &mut num_buf);
            room.take(time_buf.len() as u64 + 1 + label_bytes + value_len + 1)?;
            let row = std::iter::once(Some(time_buf.as_str())).chain(cells.iter().copied()).chain([Some(value)]);
            b.push_cells(row).map_err(|_| internal("The frame refused a cell."))?;
        }
    }
    Ok(finish(b, &types, room.bytes, meta))
}

/// The frame of a `scalar` (7.57): one row with `Time` and `Value`.
pub(crate) fn scalar_frame(sample: Sample, caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let one = Series { labels: Vec::new(), samples: vec![sample] };
    samples_frame(std::slice::from_ref(&one), &[], caps, meta)
}

/// The frame of a `string` (7.57): one row with `Time` and `Value`. The value has the type `string`.
pub(crate) fn string_frame(time_ms: i64, text: &str, caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let mut room = Room::new(caps);
    room.names(["Time", "Value"])?;
    let mut b = builder(vec!["Time".to_owned(), "Value".to_owned()], vec![KIND_TIME, "String"])?;
    let mut time = String::new();
    push_seconds(&mut time, time_ms);
    room.take(time.len() as u64 + 1 + escaped_len(text) + 1)?;
    b.push_cells([Some(time.as_str()), Some(text)]).map_err(|_| internal("The frame refused a cell."))?;
    Ok(finish(b, &["timestamp", "string"], room.bytes, meta))
}

/// The frame of `labels` and `label_values` (7.56): one text column, one row for each name, in the order of
/// the answer.
pub(crate) fn names_frame(column: &str, names: &[String], caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let mut room = Room::new(caps);
    room.names([column])?;
    let mut b = builder(vec![column.to_owned()], vec!["String"])?;
    for n in names {
        room.take(escaped_len(n) + 1)?;
        b.push_cells([Some(n.as_str())]).map_err(|_| internal("The frame refused a cell."))?;
    }
    Ok(finish(b, &["string"], room.bytes, meta))
}

/// The frame of the marks of a range plan (7.58): `Time`, `TimeEnd`, then one column for each label name. `labels`
/// holds the label names in byte order, as for [`samples_frame`]. The series MUST be sorted. The frame has one row
/// for each region. `step_ms` is the step `I`.
pub(crate) fn marks_frame(
    series: &[Series],
    labels: &[String],
    step_ms: u64,
    caps: &FrameCaps,
    meta: Meta,
) -> Result<Frame, AnswerFault> {
    let mut names = vec!["Time".to_owned(), "TimeEnd".to_owned()];
    names.extend(labels.iter().cloned());
    let mut proxies = vec![KIND_TIME, KIND_TIME];
    proxies.extend(std::iter::repeat_n(KIND_TEXT, labels.len()));
    let mut types = vec!["timestamp", "timestamp"];
    types.extend(std::iter::repeat_n("label", labels.len()));
    let mut room = Room::new(caps);
    room.names(names.iter().map(String::as_str))?;
    let mut b = builder(names, proxies)?;
    let mut cells: Vec<Option<&str>> = vec![None; labels.len()];
    let (mut start_buf, mut end_buf) = (String::new(), String::new());
    let step = i64::try_from(step_ms).unwrap_or(i64::MAX);
    for s in series {
        // The label cells of the series, made at its first region: a series with no active sample makes no cell.
        let mut label_bytes = None;
        let mut emit = |start: i64, end: i64, room: &mut Room, b: &mut FrameBuilder| -> Result<(), AnswerFault> {
            let label_bytes = *label_bytes.get_or_insert_with(|| label_cells(s, &mut cells));
            push_seconds(&mut start_buf, start);
            push_seconds(&mut end_buf, end);
            room.take(start_buf.len() as u64 + 1 + end_buf.len() as u64 + 1 + label_bytes)?;
            let row = [Some(start_buf.as_str()), Some(end_buf.as_str())].into_iter().chain(cells.iter().copied());
            b.push_cells(row).map_err(|_| internal("The frame refused a cell."))
        };
        let mut region: Option<(i64, i64)> = None;
        for &(t, v) in &s.samples {
            // Active: the value is above 0. `NaN` is not active, and `+Inf` is active.
            if v.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                continue;
            }
            region = match region {
                Some((start, end)) if t >= end && t - end <= step => Some((start, t)),
                Some((start, end)) => {
                    emit(start, end, &mut room, &mut b)?;
                    Some((t, t))
                }
                None => Some((t, t)),
            };
        }
        if let Some((start, end)) = region {
            emit(start, end, &mut room, &mut b)?;
        }
    }
    Ok(finish(b, &types, room.bytes, meta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::write_json_string;
    use crate::prom::plan::seconds_text;

    #[test]
    fn seconds_text_of_the_frame_is_the_text_of_the_plan() {
        let mut out = String::new();
        for ms in [0, 1, 20, 200, 500, 1000, 1500, 1_794_211_200_000, 1_794_211_200_125, 4_294_967_295_999, -1500] {
            push_seconds(&mut out, ms);
            assert_eq!(out, seconds_text(ms), "{ms}");
        }
    }

    #[test]
    fn the_escaped_length_is_the_length_of_the_written_text() {
        for s in ["", "abc", "a\"b", "a\\b", "line\nbreak", "tab\t", "\u{1}\u{1f}", "é€😀", "\u{7f}"] {
            let mut out = String::new();
            write_json_string(&mut out, s);
            assert_eq!(escaped_len(s), out.len() as u64, "{s:?}");
        }
    }

    fn meta() -> Meta {
        Meta { query_id: "q".into(), stats: FrameStats::default(), interval_ms: None }
    }

    #[test]
    fn timing_a_series_with_no_row_makes_no_cell() {
        // One series with 256 labels and one sample, then 200,000 series with no sample, or with no active sample
        // for the marks. The work of the frame follows its rows times its columns, not its series times its
        // columns: the label cells of a series exist only for its rows.
        let columns: Vec<String> = (0..256).map(|i| format!("l{i:03}")).collect();
        for marks in [false, true] {
            let mut series =
                vec![Series { labels: (0..256).map(|i| (i, String::new())).collect(), samples: vec![(1000, 1.0)] }];
            let empty = if marks { vec![(1000, 0.0)] } else { Vec::new() };
            series.extend((0..200_000).map(|k| Series { labels: vec![(0, k.to_string())], samples: empty.clone() }));
            let caps = FrameCaps { max_rows: 10, max_series: 1_000_000, max_result_bytes: 1 << 30 };
            let start = std::time::Instant::now();
            let f = if marks {
                marks_frame(&series, &columns, 1000, &caps, meta())
            } else {
                samples_frame(&series, &columns, &caps, meta())
            };
            let took = start.elapsed();
            assert_eq!(f.unwrap().rows, 1);
            assert!(took.as_millis() < 150, "marks {marks}: {took:?}");
        }
    }

    #[test]
    fn value_cells_follow_the_frame_rules() {
        let mut buf = ryu::Buffer::new();
        assert_eq!(value_cell(1.0, &mut buf), ("1.0", 3));
        assert_eq!(value_cell(f64::NAN, &mut buf), ("nan", 5));
        assert_eq!(value_cell(f64::INFINITY, &mut buf), ("inf", 5));
        assert_eq!(value_cell(f64::NEG_INFINITY, &mut buf), ("-inf", 6));
        let (t, n) = value_cell(1e21, &mut buf);
        assert_eq!((t, n), ("1e21", 4));
    }
}

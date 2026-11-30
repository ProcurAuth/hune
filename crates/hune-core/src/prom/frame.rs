// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frames of a Prometheus answer (7.57, 7.58) and the count of 8d.6. Pure: no I/O.
//!
//! The builders check the caps row by row, before they make a cell. A row number `R + 1` is the fault
//! [`AnswerFault::Rows`]. The count of bytes adds, for each value of the frame, the length of its JSON text plus 1.
//! A cell that does not fit gives [`AnswerFault::ResultBytes`] before the cell exists.

use crate::frame::{Frame, FrameBuilder, FrameStats};
use crate::prom::answer::{AnswerFault, FrameCaps};
use crate::prom::wire::{Sample, Series};
use std::collections::BTreeSet;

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

/// The label names of the series in byte order, each once.
fn label_columns(series: &[Series]) -> Vec<&str> {
    let set: BTreeSet<&str> = series.iter().flat_map(|s| s.labels.iter().map(|(n, _)| n.as_str())).collect();
    set.into_iter().collect()
}

/// Puts the value of each label column of `s` into `out`. It gives the bytes of these cells.
fn label_cells<'a>(s: &'a Series, columns: &[&str], out: &mut [Option<&'a str>]) -> u64 {
    let mut bytes = 0u64;
    let mut labels = s.labels.iter().peekable();
    for (i, name) in columns.iter().enumerate() {
        while labels.next_if(|(n, _)| n.as_str() < *name).is_some() {}
        match labels.next_if(|(n, _)| n.as_str() == *name) {
            Some((_, v)) => {
                out[i] = Some(v.as_str());
                bytes += escaped_len(v) + 1;
            }
            None => {
                out[i] = None;
                bytes += 4 + 1;
            }
        }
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

/// The frame of a `matrix` or a `vector` (7.57): `Time`, one column for each label name, `Value`. The series MUST
/// be sorted. The frame has one row for each sample.
pub(crate) fn samples_frame(series: &[Series], caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let labels = label_columns(series);
    let mut names = vec!["Time".to_owned()];
    names.extend(labels.iter().map(|n| (*n).to_owned()));
    names.push("Value".to_owned());
    let mut proxies = vec![KIND_TIME];
    proxies.extend(std::iter::repeat_n(KIND_TEXT, labels.len()));
    proxies.push(KIND_NUMBER);
    let mut types = vec!["timestamp"];
    types.extend(std::iter::repeat_n("label", labels.len()));
    types.push("float");
    let mut b = builder(names, proxies)?;
    let mut room = Room::new(caps);
    let mut cells: Vec<Option<&str>> = vec![None; labels.len()];
    let (mut time_buf, mut num_buf) = (String::new(), ryu::Buffer::new());
    for s in series {
        let label_bytes = label_cells(s, &labels, &mut cells);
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
    samples_frame(std::slice::from_ref(&one), caps, meta)
}

/// The frame of a `string` (7.57): one row with `Time` and `Value`. The value has the type `string`.
pub(crate) fn string_frame(time_ms: i64, text: &str, caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let mut b = builder(vec!["Time".to_owned(), "Value".to_owned()], vec![KIND_TIME, "String"])?;
    let mut room = Room::new(caps);
    let mut time = String::new();
    push_seconds(&mut time, time_ms);
    room.take(time.len() as u64 + 1 + escaped_len(text) + 1)?;
    b.push_cells([Some(time.as_str()), Some(text)]).map_err(|_| internal("The frame refused a cell."))?;
    Ok(finish(b, &["timestamp", "string"], room.bytes, meta))
}

/// The frame of `labels` and `label_values` (7.56): one text column, one row for each name, in the order of
/// the answer.
pub(crate) fn names_frame(column: &str, names: &[String], caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let mut b = builder(vec![column.to_owned()], vec!["String"])?;
    let mut room = Room::new(caps);
    for n in names {
        room.take(escaped_len(n) + 1)?;
        b.push_cells([Some(n.as_str())]).map_err(|_| internal("The frame refused a cell."))?;
    }
    Ok(finish(b, &["string"], room.bytes, meta))
}

/// The frame of the marks of a range plan (7.58): `Time`, `TimeEnd`, then one column for each label name. The
/// series MUST be sorted. The frame has one row for each region. `step_ms` is the step `I`.
pub(crate) fn marks_frame(series: &[Series], step_ms: u64, caps: &FrameCaps, meta: Meta) -> Result<Frame, AnswerFault> {
    let labels = label_columns(series);
    let mut names = vec!["Time".to_owned(), "TimeEnd".to_owned()];
    names.extend(labels.iter().map(|n| (*n).to_owned()));
    let mut proxies = vec![KIND_TIME, KIND_TIME];
    proxies.extend(std::iter::repeat_n(KIND_TEXT, labels.len()));
    let mut types = vec!["timestamp", "timestamp"];
    types.extend(std::iter::repeat_n("label", labels.len()));
    let mut b = builder(names, proxies)?;
    let mut room = Room::new(caps);
    let mut cells: Vec<Option<&str>> = vec![None; labels.len()];
    let (mut start_buf, mut end_buf) = (String::new(), String::new());
    let step = i64::try_from(step_ms).unwrap_or(i64::MAX);
    for s in series {
        let label_bytes = label_cells(s, &labels, &mut cells);
        let mut emit = |start: i64, end: i64, room: &mut Room, b: &mut FrameBuilder| -> Result<(), AnswerFault> {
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

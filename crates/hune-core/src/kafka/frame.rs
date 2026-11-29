// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frames of a Kafka result (7.16f, 7.41, 7.43, 8c.7).
//!
//! The builder of a query `messages` takes the records one at a time. It drops the records outside the
//! time of the range, decodes the value once when the mode is `json`, runs the filter, and keeps the
//! rows in a bounded heap in the order of 7.41. The heap holds `min(limit, R + 1)` rows at most, where
//! `R` is the effective `max_result_rows`. The row number `R + 1` is the fault [`BuildFault::Rows`] at
//! once.
//!
//! # The count of bytes (8c.7)
//!
//! The count adds, for each value of a row that the heap holds, the length in bytes of its text in the
//! frame, plus 1. A `null` counts 4 plus 1. It adds [`ROW_OVERHEAD_BYTES`] more for each row: a held row
//! costs a line, a heap entry and a sort key besides its text. The check runs after each row that the heap
//! takes. A row that the heap evicts gives its bytes back.
//!
//! A cell is checked before it is made. The builder knows the bytes that the row can still take, so it
//! refuses a value that is larger than this room before it makes one copy of the value.
//!
//! # The faults
//!
//! - [`BuildFault::Decode`] (`422 query_error`, `kafka_code` null): a key or a value that does not decode
//!   in its mode, or a field of the wrong JSON type. The message names the topic, the partition, the
//!   offset and the mode, and it holds no byte of the record. A decode fault holds for each record that
//!   passes the range and the filter, so the result does not depend on the order of the fetches.
//! - [`BuildFault::BadResponse`] (`502 source_bad_response`): a header name that is not valid UTF-8, and a
//!   time below -1 or above 253402300799999.
//!
//! The module does no I/O. It reads no clock.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::frame::{Frame, FrameBuilder, FrameStats, write_json_string};
use crate::kafka::filter::filter_holds;
use crate::kafka::jsondoc::{JsonDoc, JsonKind};
use crate::kafka::limits::{MAX_TIME_MS, MAX_TIME_S};
use crate::kafka::plan::{
    BaseColumn, FieldSpec, FieldType, FromSpec, KeyMode, LagBy, LagPlan, MessagesPlan, Order, UntilSpec, ValueMode,
};
use crate::kafka::record::KafkaRecord;

/// The bytes that the count adds for each row that the heap holds: the struct of the heap entry, the sort
/// key and the header of the line (8c.7).
pub const ROW_OVERHEAD_BYTES: u64 = 64;

#[cfg(test)]
thread_local! {
    /// The bytes of cell text that the builder wrote on this thread. The tests read it.
    static BUILT_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Gives the bytes of cell text that the builder wrote on this thread.
#[cfg(test)]
pub(crate) fn built_bytes() -> u64 {
    BUILT_BYTES.with(std::cell::Cell::get)
}

fn note_built(_bytes: usize) {
    #[cfg(test)]
    BUILT_BYTES.with(|c| c.set(c.get() + _bytes as u64));
}

/// The bytes that the count of the rows can still take for one row. A cell that does not fit gives
/// [`BuildFault::ResultBytes`] before the cell is made.
struct RowRoom {
    /// The bytes that the text of the row can take, or `None` when the row does not join the heap.
    left: Option<u64>,
    /// The bytes of the cells that the row has now, each plus 1.
    used: u64,
}

impl RowRoom {
    /// Checks that a cell of at least `bytes` bytes still fits. The count adds 1 for each cell.
    fn need(&self, bytes: u64) -> Result<(), BuildFault> {
        match self.left {
            Some(left) if self.used.saturating_add(bytes).saturating_add(1) > left => Err(BuildFault::ResultBytes),
            _ => Ok(()),
        }
    }

    /// Takes the bytes of a cell that was made, plus 1.
    fn take(&mut self, bytes: usize) -> Result<(), BuildFault> {
        self.used += bytes as u64 + 1;
        match self.left {
            Some(left) if self.used > left => Err(BuildFault::ResultBytes),
            _ => Ok(()),
        }
    }
}

/// The caps of one query (8c.7), from the effective limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameCaps {
    /// The effective `max_result_rows`, named `R`.
    pub max_rows: u64,
    /// The key `max_result_bytes`.
    pub max_result_bytes: u64,
}

/// The reason why a record cannot join the frame, or why the frame cannot be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildFault {
    /// The result has more than `R` rows: `422 query_limit`, or `403 ceiling_exceeded`.
    Rows {
        /// The effective `max_result_rows`.
        effective: u64,
    },
    /// The count of bytes is above `max_result_bytes`: `422 query_limit`.
    ResultBytes,
    /// A key, a value or a field does not decode: `422 query_error` with `kafka_code` `null`. The text
    /// never holds a byte of the record.
    Decode {
        /// The message of 7.16f.
        message: String,
    },
    /// A header name that is not valid UTF-8, or a time out of range: `502 source_bad_response`.
    BadResponse {
        /// The message.
        message: String,
    },
}

// ---- The cells ----

/// The standard base64 text of RFC 4648, section 4, with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The Unix seconds of a time in epoch milliseconds, with 3 decimals at most and no zero at the end of the decimals. The time
/// 1794211200125 gives `1794211200.125`. The time MUST be 0 or more.
pub fn seconds_text(ms: i64) -> String {
    let (s, f) = (ms / 1000, ms % 1000);
    if f == 0 {
        return s.to_string();
    }
    let frac = format!("{f:03}");
    format!("{s}.{}", frac.trim_end_matches('0'))
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_json_string(&mut out, s);
    note_built(out.len());
    out
}

/// The cell of a double: the JSON number as `serde_json` writes it. `None` for a value that is not finite.
fn double_text(f: f64) -> Option<String> {
    serde_json::Number::from_f64(f).map(|n| n.to_string())
}

/// The compact JSON text of the headers (7.16f). `None` when a header name is not valid UTF-8.
pub fn headers_text(record: &KafkaRecord) -> Option<String> {
    let mut out = String::from("[");
    for (i, h) in record.headers.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let name = std::str::from_utf8(&h.name).ok()?;
        out.push('[');
        write_json_string(&mut out, name);
        out.push(',');
        match &h.value {
            None => out.push_str("null"),
            Some(v) => match std::str::from_utf8(v) {
                Ok(t) => write_json_string(&mut out, t),
                Err(_) => {
                    out.push_str("{\"base64\":\"");
                    out.push_str(&base64_encode(v));
                    out.push_str("\"}");
                }
            },
        }
        out.push(']');
    }
    out.push(']');
    Some(out)
}

// ---- The columns ----

/// The type name and the ClickHouse proxy type of a column. The proxy selects the kind and the value check
/// of the frame (7.16).
#[derive(Clone, Copy)]
struct ColType {
    name: &'static str,
    proxy: &'static str,
}

const TIMESTAMP: ColType = ColType { name: "timestamp", proxy: "DateTime64(3)" };
const INT32: ColType = ColType { name: "int32", proxy: "Int32" };
const INT64: ColType = ColType { name: "int64", proxy: "Int64" };
const DOUBLE: ColType = ColType { name: "double", proxy: "Float64" };
const BOOL: ColType = ColType { name: "bool", proxy: "Bool" };
const TEXT: ColType = ColType { name: "text", proxy: "String" };
const JSON: ColType = ColType { name: "json", proxy: "String" };
const BASE64: ColType = ColType { name: "base64", proxy: "String" };
const HEADERS: ColType = ColType { name: "headers", proxy: "String" };

fn base_name(c: BaseColumn) -> &'static str {
    match c {
        BaseColumn::Time => "time",
        BaseColumn::Partition => "partition",
        BaseColumn::Offset => "offset",
        BaseColumn::Value => "value",
        BaseColumn::Key => "key",
        BaseColumn::Headers => "headers",
    }
}

fn field_type(f: FieldType) -> ColType {
    match f {
        FieldType::Text => TEXT,
        FieldType::Number => DOUBLE,
        FieldType::Bool => BOOL,
        FieldType::TimeMs | FieldType::TimeS => TIMESTAMP,
        FieldType::Json => JSON,
    }
}

fn make_frame(
    names: &[String],
    types: &[ColType],
    lines: &[String],
    bytes: u64,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    let proxies = types.iter().map(|t| t.proxy.to_owned()).collect();
    let bad = |e: crate::frame::FrameError| BuildFault::BadResponse { message: e.message().to_owned() };
    let mut builder = FrameBuilder::new(names.to_vec(), proxies).map_err(bad)?;
    for line in lines {
        builder.push_row(line).map_err(bad)?;
    }
    let stats = FrameStats { read_rows: None, read_bytes: None, result_bytes: Some(bytes), ..stats };
    let mut frame = builder.finish(query_id, stats);
    for (col, t) in frame.columns.iter_mut().zip(types) {
        col.type_text = t.name.to_owned();
    }
    Ok(frame)
}

/// The count of bytes of one row: the length of the text of each cell, plus 1.
fn row_bytes(cells: &[String]) -> u64 {
    cells.iter().map(|c| c.len() as u64 + 1).sum()
}

fn row_line(cells: &[String]) -> String {
    let mut line = String::with_capacity(cells.iter().map(|c| c.len() + 1).sum::<usize>() + 2);
    note_built(line.capacity());
    line.push('[');
    for (i, c) in cells.iter().enumerate() {
        if i > 0 {
            line.push(',');
        }
        line.push_str(c);
    }
    line.push(']');
    line
}

// ---- The query messages ----

/// The sort key of a row: the time, the partition and the offset. No time is older than each time.
type SortKey = (Option<i64>, i32, i64);

struct HeldRow {
    key: SortKey,
    newest: bool,
    line: String,
    bytes: u64,
}

impl HeldRow {
    fn order(&self, other: &Self) -> Ordering {
        let o = self.key.cmp(&other.key);
        if self.newest { o.reverse() } else { o }
    }
}

impl PartialEq for HeldRow {
    fn eq(&self, other: &Self) -> bool {
        self.order(other) == Ordering::Equal
    }
}

impl Eq for HeldRow {}

impl PartialOrd for HeldRow {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeldRow {
    /// The greatest row is the last one in the order of the result: the heap gives it first.
    fn cmp(&self, other: &Self) -> Ordering {
        self.order(other)
    }
}

/// Builds the frame of a query `messages` from the records of the range (7.41).
pub struct MessagesFrameBuilder {
    plan: MessagesPlan,
    caps: FrameCaps,
    capacity: usize,
    heap: BinaryHeap<HeldRow>,
    bytes: u64,
}

impl std::fmt::Debug for MessagesFrameBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessagesFrameBuilder")
            .field("rows", &self.heap.len())
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl MessagesFrameBuilder {
    /// Makes a builder for a plan. The heap holds `min(limit, R + 1)` rows at most.
    pub fn new(plan: &MessagesPlan, caps: FrameCaps) -> Self {
        let cap = plan.limit.min(caps.max_rows.saturating_add(1));
        let capacity = usize::try_from(cap).unwrap_or(usize::MAX);
        MessagesFrameBuilder { plan: plan.clone(), caps, capacity, heap: BinaryHeap::new(), bytes: 0 }
    }

    /// Gives the number of rows that the heap holds.
    pub fn rows(&self) -> usize {
        self.heap.len()
    }

    /// Gives the count of bytes of the rows that the heap holds (8c.7).
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    fn place(&self, topic: &str, record: &KafkaRecord) -> String {
        format!("{topic}/{}/{}", record.partition, record.offset)
    }

    /// Gives one record of the range to the builder. The builder drops the record when its time is outside
    /// `from.time` or `until.time`, or when the filter refuses it.
    ///
    /// # Errors
    ///
    /// A [`BuildFault`]. A builder that gave a fault MUST NOT be used again.
    pub fn push(&mut self, topic: &str, record: KafkaRecord) -> Result<(), BuildFault> {
        // The time of the record (7.16f). A timestamp of -1 is no time.
        let time = match record.timestamp_ms {
            Some(-1) | None => None,
            Some(t) if (0..=MAX_TIME_MS).contains(&t) => Some(t),
            Some(_) => {
                return Err(BuildFault::BadResponse {
                    message: format!("the time of the record at {} is out of range", self.place(topic, &record)),
                });
            }
        };
        if let FromSpec::Time(t) = self.plan.from
            && time.is_none_or(|v| v < t)
        {
            return Ok(());
        }
        if let UntilSpec::Time(t) = self.plan.until
            && time.is_some_and(|v| v > t)
        {
            return Ok(());
        }
        // The value is decoded one time, also when the filter then drops the record.
        let doc = match (self.plan.value, &record.value) {
            (ValueMode::Json, Some(bytes)) => match JsonDoc::parse(bytes) {
                Some(d) => Some(d),
                None => {
                    return Err(BuildFault::Decode {
                        message: format!(
                            "The value at {} is not valid JSON in the mode json; use the mode text or base64.",
                            self.place(topic, &record)
                        ),
                    });
                }
            },
            _ => None,
        };
        if let Some(filter) = &self.plan.filter
            && !filter_holds(filter, &record, doc.as_ref())
        {
            return Ok(());
        }
        let key: SortKey = (time, record.partition, record.offset);
        let newest = self.plan.order == Order::NewestFirst;
        // Does the heap take the row? The sort key tells it before any cell exists. A row that the heap
        // refuses is built still, to find a decode fault, but the count of bytes never refuses it.
        let probe = HeldRow { key, newest, bytes: 0, line: String::new() };
        let full = self.heap.len() >= self.capacity;
        let taken = !(full && self.heap.peek().is_none_or(|top| probe.order(top) != Ordering::Less));
        let mut room = RowRoom { left: None, used: 0 };
        // The fault of the rows comes before the fault of the bytes (8c.7): a row that leads to it has no room
        // check.
        let rows_after = if full { self.heap.len() } else { self.heap.len() + 1 };
        if taken && rows_after as u64 <= self.caps.max_rows {
            // The bytes that remain after the heap gives back the row that it evicts.
            let freed = if full { self.heap.peek().map_or(0, |top| top.bytes) } else { 0 };
            let kept = self.bytes.saturating_sub(freed);
            // A row that cannot hold its overhead never fits.
            if kept.saturating_add(ROW_OVERHEAD_BYTES) > self.caps.max_result_bytes {
                return Err(BuildFault::ResultBytes);
            }
            room.left = Some(self.caps.max_result_bytes - kept - ROW_OVERHEAD_BYTES);
        }
        let line = self.line(topic, &record, time, doc.as_ref(), &mut room)?;
        if !taken {
            return Ok(());
        }
        let row = HeldRow { key, newest, bytes: room.used + ROW_OVERHEAD_BYTES, line };
        self.bytes += row.bytes;
        self.heap.push(row);
        if self.heap.len() > self.capacity
            && let Some(evicted) = self.heap.pop()
        {
            self.bytes -= evicted.bytes;
        }
        if self.heap.len() as u64 > self.caps.max_rows {
            return Err(BuildFault::Rows { effective: self.caps.max_rows });
        }
        if self.bytes > self.caps.max_result_bytes {
            return Err(BuildFault::ResultBytes);
        }
        Ok(())
    }

    /// The line of one row, in the order of the frame: the base columns, then the fields. Each cell goes
    /// straight into the line. A cell that does not fit in `room` gives [`BuildFault::ResultBytes`] before
    /// the builder makes it.
    fn line(
        &self,
        topic: &str,
        record: &KafkaRecord,
        time: Option<i64>,
        doc: Option<&JsonDoc>,
        room: &mut RowRoom,
    ) -> Result<String, BuildFault> {
        let mut line = String::from("[");
        let mut first = true;
        for c in &self.plan.columns {
            if !first {
                line.push(',');
            }
            first = false;
            let before = line.len();
            match c {
                BaseColumn::Time => line.push_str(&time.map_or_else(|| "null".to_owned(), seconds_text)),
                BaseColumn::Partition => line.push_str(&record.partition.to_string()),
                BaseColumn::Offset => line.push_str(&format!("\"{}\"", record.offset)),
                BaseColumn::Value => {
                    let mode = self.plan.value;
                    self.write_bytes_cell(&mut line, topic, record, "value", record.value.as_deref(), mode, doc, room)?;
                }
                BaseColumn::Key => {
                    let mode = match self.plan.key {
                        KeyMode::Text => ValueMode::Text,
                        KeyMode::Base64 => ValueMode::Base64,
                    };
                    self.write_bytes_cell(&mut line, topic, record, "key", record.key.as_deref(), mode, None, room)?;
                }
                BaseColumn::Headers => match headers_text(record) {
                    Some(t) => {
                        room.need(t.len() as u64)?;
                        line.push_str(&json_string(&t));
                    }
                    None => {
                        return Err(BuildFault::BadResponse {
                            message: format!(
                                "a header name of the record at {} is not valid UTF-8",
                                self.place(topic, record)
                            ),
                        });
                    }
                },
            }
            room.take(line.len() - before)?;
        }
        for f in &self.plan.fields {
            if !first {
                line.push(',');
            }
            first = false;
            let cell = self.field_cell(topic, record, f, doc)?;
            room.take(cell.len())?;
            line.push_str(&cell);
        }
        line.push(']');
        note_built(line.len());
        Ok(line)
    }

    /// Writes the cell of a key or a value into the line. The check of the room comes after the check of the
    /// mode and before the copy of the bytes.
    #[allow(clippy::too_many_arguments)]
    fn write_bytes_cell(
        &self,
        line: &mut String,
        topic: &str,
        record: &KafkaRecord,
        what: &str,
        bytes: Option<&[u8]>,
        mode: ValueMode,
        doc: Option<&JsonDoc>,
        room: &RowRoom,
    ) -> Result<(), BuildFault> {
        let Some(b) = bytes else {
            line.push_str("null");
            return Ok(());
        };
        match mode {
            ValueMode::Text => match std::str::from_utf8(b) {
                Ok(t) => {
                    // The text of the cell has the quotes and the escapes: at least the length of the bytes.
                    room.need(t.len() as u64 + 2)?;
                    write_json_string(line, t);
                    note_built(t.len());
                }
                Err(_) => {
                    return Err(BuildFault::Decode {
                        message: format!(
                            "The {what} at {} is not valid UTF-8 in the mode text; use the mode base64.",
                            self.place(topic, record)
                        ),
                    });
                }
            },
            ValueMode::Json => match doc {
                Some(d) => {
                    room.need(d.compact().len() as u64 + 2)?;
                    write_json_string(line, d.compact());
                    note_built(d.compact().len());
                }
                None => line.push_str("null"),
            },
            ValueMode::Base64 => {
                room.need((b.len().div_ceil(3) * 4) as u64 + 2)?;
                let text = base64_encode(b);
                note_built(text.len());
                write_json_string(line, &text);
            }
        }
        Ok(())
    }

    fn field_cell(
        &self,
        topic: &str,
        record: &KafkaRecord,
        f: &FieldSpec,
        doc: Option<&JsonDoc>,
    ) -> Result<String, BuildFault> {
        let found = doc.and_then(|d| d.lookup(&f.pointer.steps));
        let Some(v) = found else { return Ok("null".to_owned()) };
        if v.kind() == JsonKind::Null {
            return Ok("null".to_owned());
        }
        let fail = |what: &str| BuildFault::Decode {
            message: format!(
                "The field {} at {} is not {what}; its type is {}.",
                f.name,
                self.place(topic, record),
                match f.ty {
                    FieldType::Text => "text",
                    FieldType::Number => "number",
                    FieldType::Bool => "bool",
                    FieldType::TimeMs => "time_ms",
                    FieldType::TimeS => "time_s",
                    FieldType::Json => "json",
                }
            ),
        };
        match f.ty {
            FieldType::Text => v.as_string().map(|s| json_string(&s)).ok_or_else(|| fail("a JSON string")),
            FieldType::Number => v.as_f64().and_then(double_text).ok_or_else(|| fail("a finite JSON number")),
            FieldType::Bool => v.as_bool().map(|b| b.to_string()).ok_or_else(|| fail("a JSON boolean")),
            FieldType::TimeMs => v
                .as_integer()
                .filter(|n| (0..=MAX_TIME_MS).contains(n))
                .map(seconds_text)
                .ok_or_else(|| fail("a JSON integer from 0 to 253402300799999")),
            FieldType::TimeS => v
                .as_integer()
                .filter(|n| (0..=MAX_TIME_S).contains(n))
                .map(|n| seconds_text(n * 1000))
                .ok_or_else(|| fail("a JSON integer from 0 to 253402300799")),
            FieldType::Json => Ok(json_string(v.text())),
        }
    }

    /// Makes the frame from the rows of the heap, in the order of 7.41. `stats` gives the elapsed time. The
    /// builder sets `read_rows` and `read_bytes` to `None` and `result_bytes` to its count (7.16f).
    ///
    /// # Errors
    ///
    /// A value that the frame check refuses gives [`BuildFault::BadResponse`]. The builder makes each value
    /// itself, so this is a guard.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        let mut rows = self.heap.into_vec();
        rows.sort_by(|a, b| a.order(b));
        let mut names: Vec<String> = self.plan.columns.iter().map(|c| base_name(*c).to_owned()).collect();
        let mut types: Vec<ColType> = self
            .plan
            .columns
            .iter()
            .map(|c| match c {
                BaseColumn::Time => TIMESTAMP,
                BaseColumn::Partition => INT32,
                BaseColumn::Offset => INT64,
                BaseColumn::Value => match self.plan.value {
                    ValueMode::Text => TEXT,
                    ValueMode::Json => JSON,
                    ValueMode::Base64 => BASE64,
                },
                BaseColumn::Key => match self.plan.key {
                    KeyMode::Text => TEXT,
                    KeyMode::Base64 => BASE64,
                },
                BaseColumn::Headers => HEADERS,
            })
            .collect();
        for f in &self.plan.fields {
            names.push(f.name.clone());
            types.push(field_type(f.ty));
        }
        let lines: Vec<String> = rows.into_iter().map(|r| r.line).collect();
        make_frame(&names, &types, &lines, self.bytes, query_id, stats)
    }
}

// ---- The rows of a small result ----

/// The rows of a frame that has no heap: the check of the rows and of the bytes after each row.
struct Sink {
    caps: FrameCaps,
    lines: Vec<String>,
    bytes: u64,
}

impl Sink {
    fn new(caps: FrameCaps) -> Sink {
        Sink { caps, lines: Vec::new(), bytes: 0 }
    }

    fn push(&mut self, cells: &[String]) -> Result<(), BuildFault> {
        self.lines.push(row_line(cells));
        self.bytes += row_bytes(cells);
        if self.lines.len() as u64 > self.caps.max_rows {
            return Err(BuildFault::Rows { effective: self.caps.max_rows });
        }
        if self.bytes > self.caps.max_result_bytes {
            return Err(BuildFault::ResultBytes);
        }
        Ok(())
    }
}

/// One row of the frame of a query `offsets` (7.43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartitionOffsets {
    /// The partition.
    pub partition: i32,
    /// The start offset of the partition.
    pub start: i64,
    /// The end offset of the partition (8c.6).
    pub end: i64,
}

fn int64_cell(n: i128) -> String {
    format!("\"{n}\"")
}

/// Makes the frame of a query `offsets` (7.43): one row for each partition, in the order of the partition.
///
/// # Errors
///
/// [`BuildFault::Rows`] or [`BuildFault::ResultBytes`] when the frame is above a cap.
pub fn offsets_frame(
    rows: &[PartitionOffsets],
    caps: FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    let mut sorted = rows.to_vec();
    sorted.sort_by_key(|r| r.partition);
    let mut sink = Sink::new(caps);
    for r in &sorted {
        let count = i128::from(r.end) - i128::from(r.start);
        sink.push(&[
            r.partition.to_string(),
            int64_cell(i128::from(r.start)),
            int64_cell(i128::from(r.end)),
            int64_cell(count),
        ])?;
    }
    let names: Vec<String> = ["partition", "start", "end", "count"].iter().map(|s| (*s).to_owned()).collect();
    make_frame(&names, &[INT32, INT64, INT64, INT64], &sink.lines, sink.bytes, query_id, stats)
}

/// The end offset of one partition of a topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LagEnd {
    /// The partition.
    pub partition: i32,
    /// The end offset (8c.6).
    pub end: i64,
}

/// The partitions of one topic with their end offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LagTopic {
    /// The topic.
    pub topic: String,
    /// The partitions. The frame orders them by partition.
    pub ends: Vec<LagEnd>,
}

/// The committed offset of one group for one partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LagCommit {
    /// The topic.
    pub topic: String,
    /// The partition.
    pub partition: i32,
    /// The committed offset, or `None` for a partition with no commit.
    pub offset: Option<i64>,
}

/// The committed offsets of one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LagGroup {
    /// The group.
    pub group: String,
    /// The offsets that the coordinator gave. A group that does not exist has none. A pair that this list
    /// does not hold has no commit.
    pub commits: Vec<LagCommit>,
}

/// The answers of the broker for a query `lag` (8c.6).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LagInput {
    /// The end offsets of each topic of the query.
    pub topics: Vec<LagTopic>,
    /// The committed offsets of each group of the query.
    pub groups: Vec<LagGroup>,
}

/// The sums of one row of the frames `by` `topic` and `by` `group`.
#[derive(Default)]
struct LagSum {
    lag: i128,
    partitions: i64,
    uncommitted: i64,
}

impl LagSum {
    fn add(&mut self, lag: Option<i128>) {
        self.partitions += 1;
        match lag {
            Some(l) => self.lag += l,
            None => self.uncommitted += 1,
        }
    }

    fn cells(&self) -> [String; 3] {
        [int64_cell(self.lag), self.partitions.to_string(), self.uncommitted.to_string()]
    }
}

/// Makes the frame of a query `lag` (7.43). The lag of a partition is `end` minus the committed offset. It
/// is negative when the committed offset is above the end offset, and `null` for a partition with no commit.
///
/// # Errors
///
/// [`BuildFault::Rows`] or [`BuildFault::ResultBytes`] when the frame is above a cap.
pub fn lag_frame(
    plan: &LagPlan,
    input: &LagInput,
    caps: FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    let mut sink = Sink::new(caps);
    for group in &plan.groups {
        let mut committed: HashMap<(&str, i32), Option<i64>> = HashMap::new();
        if let Some(g) = input.groups.iter().find(|g| &g.group == group) {
            for c in &g.commits {
                committed.entry((c.topic.as_str(), c.partition)).or_insert(c.offset);
            }
        }
        let mut group_sum = LagSum::default();
        for topic in &plan.topics {
            let Some(t) = input.topics.iter().find(|t| &t.topic == topic) else { continue };
            let mut ends = t.ends.clone();
            ends.sort_by_key(|e| e.partition);
            let mut topic_sum = LagSum::default();
            for e in &ends {
                let commit = committed.get(&(topic.as_str(), e.partition)).copied().flatten();
                let lag = commit.map(|c| i128::from(e.end) - i128::from(c));
                match plan.by {
                    LagBy::Partition => sink.push(&[
                        json_string(group),
                        json_string(topic),
                        e.partition.to_string(),
                        commit.map_or_else(|| "null".to_owned(), |c| int64_cell(i128::from(c))),
                        int64_cell(i128::from(e.end)),
                        lag.map_or_else(|| "null".to_owned(), int64_cell),
                    ])?,
                    LagBy::Topic => topic_sum.add(lag),
                    LagBy::Group => group_sum.add(lag),
                }
            }
            if plan.by == LagBy::Topic {
                let [l, p, u] = topic_sum.cells();
                sink.push(&[json_string(group), json_string(topic), l, p, u])?;
            }
        }
        if plan.by == LagBy::Group {
            let [l, p, u] = group_sum.cells();
            sink.push(&[json_string(group), l, p, u])?;
        }
    }
    let (names, types): (Vec<&str>, Vec<ColType>) = match plan.by {
        LagBy::Partition => (
            vec!["group", "topic", "partition", "committed", "end", "lag"],
            vec![TEXT, TEXT, INT32, INT64, INT64, INT64],
        ),
        LagBy::Topic => {
            (vec!["group", "topic", "lag", "partitions", "uncommitted"], vec![TEXT, TEXT, INT64, INT32, INT32])
        }
        LagBy::Group => (vec!["group", "lag", "partitions", "uncommitted"], vec![TEXT, INT64, INT32, INT32]),
    };
    let names: Vec<String> = names.into_iter().map(str::to_owned).collect();
    make_frame(&names, &types, &sink.lines, sink.bytes, query_id, stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_follows_rfc_4648() {
        for (input, want) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
            (b"\xff\x00", "/wA="),
        ] {
            assert_eq!(base64_encode(input), want);
        }
    }

    /// A plan of a query `messages` with the given members.
    fn plan_of(members: &str) -> MessagesPlan {
        use crate::kafka::{KafkaExpandRequest, PlanBody, prepare};
        use crate::sql::{RequestValues, check_time_range, resolve_values};
        let values = resolve_values(&[], &RequestValues::new()).unwrap();
        let range = check_time_range(1_794_211_200_000, 1_794_232_800_000).unwrap();
        let topics = vec!["orders".to_owned()];
        let text =
            format!(r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":100,{members}}}}}"#);
        let req = KafkaExpandRequest { values: &values, range, topics: &topics, groups: None };
        match prepare(&[text.as_str()], &req).unwrap().body {
            PlanBody::Messages(m) => m,
            other => panic!("{other:?}"),
        }
    }

    fn record_with(value: Vec<u8>) -> KafkaRecord {
        KafkaRecord { partition: 0, offset: 0, timestamp_ms: Some(1), key: None, value: Some(value), headers: vec![] }
    }

    #[test]
    fn l2_03_a_value_above_the_room_is_refused_before_any_copy_of_it() {
        // A text value of 8 MiB, a base64 value of 6 MiB and a JSON value of 8 MiB, with a cap of 1 MiB.
        let caps = FrameCaps { max_rows: 100, max_result_bytes: 1 << 20 };
        let cases = [
            (r#""value":"text","columns":["value"]"#, vec![b'x'; 8 << 20]),
            (r#""value":"base64","columns":["value"]"#, vec![0xffu8; 6 << 20]),
        ];
        for (members, value) in cases {
            let mut b = MessagesFrameBuilder::new(&plan_of(members), caps);
            let before = built_bytes();
            assert_eq!(b.push("orders", record_with(value)), Err(BuildFault::ResultBytes), "{members}");
            let built = built_bytes() - before;
            assert!(built < 1 << 20, "{members}: the builder wrote {built} bytes of cells");
        }
        // A value that fits is written once into the line, and the line is the one copy.
        let mut b = MessagesFrameBuilder::new(&plan_of(r#""value":"text","columns":["value"]"#), caps);
        let before = built_bytes();
        b.push("orders", record_with(vec![b'x'; 100_000])).unwrap();
        assert!(built_bytes() - before <= 2 * 100_100 + 100);
    }

    #[test]
    fn seconds_have_three_decimals_at_most() {
        assert_eq!(seconds_text(1_794_211_200_125), "1794211200.125");
        assert_eq!(seconds_text(1_794_211_200_100), "1794211200.1");
        assert_eq!(seconds_text(1_794_211_200_010), "1794211200.01");
        assert_eq!(seconds_text(1_794_211_200_000), "1794211200");
        assert_eq!(seconds_text(0), "0");
        assert_eq!(seconds_text(1), "0.001");
        assert_eq!(seconds_text(MAX_TIME_MS), "253402300799.999");
    }
}

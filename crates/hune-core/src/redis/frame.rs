// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frames of a Redis result (7.84 to 7.86, 7.88, 8f.7).
//!
//! The source of `hune-source` reads the replies of the server, decodes them into bytes and integers, and gives
//! them to the builders of this module. The module does no I/O, reads no clock and knows no RESP.
//!
//! # The count of bytes (8f.7)
//!
//! The count adds, for each cell of a row, the length in bytes of its text in the frame, plus 1. A `null`
//! counts 4 plus 1. It adds [`ROW_OVERHEAD_BYTES`] more for each row. The builder computes the length of a
//! cell before it makes the text of the cell, and it checks the count before it keeps the row. A cell of a
//! value that does not decode is the fault [`BuildFault::DecodeFault`], so the decode check comes before the
//! checks of the rows and of the bytes.
//!
//! # The faults
//!
//! Each builder gives a [`BuildFault`]. The caller maps it to the code of 8f.9:
//!
//! - [`BuildFault::RowLimit`]: the row `R + 1` (`422 query_limit`, or `403 ceiling_exceeded`).
//! - [`BuildFault::ByteLimit`]: the count is above `max_result_bytes` (`422 query_limit`).
//! - [`BuildFault::DecodeFault`] and [`BuildFault::FieldType`]: `422 query_error` with `redis_code` `null`.
//!   The message names the query type and the key of the query, the pattern or the field of the query. It
//!   never names a key or a field that the server gave, and it holds no byte of a value. Each name in a
//!   message holds printable ASCII only: a control or a bidi character becomes `?`.
//! - [`BuildFault::BadReply`]: `502 source_bad_response`.
//!
//! A builder that gave a fault MUST NOT be used again.

use std::borrow::Cow;

use crate::frame::{Frame, FrameBuilder, FrameStats, write_json_string};
use crate::kafka::frame::{base64_encode, escaped_len, seconds_text};
use crate::kafka::json::scan_number;
use crate::redis::limits::{MAX_TIME_MS, MAX_TIME_S, ROW_OVERHEAD_BYTES};
use crate::redis::pattern::{Key, KeyPattern};
use crate::redis::plan::{HashField, HashFieldType, InfoFieldType, KeyColumn, ListRange, RedisPlan, ValueMode};
use crate::report::shown;

/// The caps of one query (8f.7), from the effective limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameCaps {
    /// The effective `max_result_rows`, named `R`.
    pub max_rows: u64,
    /// The key `max_result_bytes`.
    pub max_result_bytes: u64,
    /// True when `R` comes from the ceiling `max_rows` (`rows_from_ceiling` of the effective limits).
    pub rows_from_ceiling: bool,
}

/// The reason why a row cannot join the frame, or why the frame cannot be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildFault {
    /// The result has more than `R` rows: `422 query_limit` with `limit` `max_result_rows`, or
    /// `403 ceiling_exceeded` when `from_ceiling` is true.
    RowLimit {
        /// The effective `max_result_rows`.
        effective: u64,
        /// True when the ceiling gave the value.
        from_ceiling: bool,
    },
    /// The count of bytes is above `max_result_bytes`: `422 query_limit`.
    ByteLimit,
    /// A key, a value, an item or a member does not decode in its mode: `422 query_error` with `redis_code`
    /// `null`. The text never holds a byte of the value.
    DecodeFault {
        /// The message of 7.88.
        message: String,
    },
    /// A field of another type than the query asks for (7.84, 7.86): `422 query_error` with `redis_code`
    /// `null`. The message names the field and the key or the section, and it holds no value.
    FieldType {
        /// The message.
        message: String,
    },
    /// A reply that breaks the forms of 7.84 to 7.86: `502 source_bad_response`.
    BadReply {
        /// The message. It holds no value of the reply.
        message: String,
    },
}

impl BuildFault {
    pub(crate) fn rows(caps: &FrameCaps) -> BuildFault {
        BuildFault::RowLimit { effective: caps.max_rows, from_ceiling: caps.rows_from_ceiling }
    }

    pub(crate) fn bad_reply(message: impl Into<String>) -> BuildFault {
        BuildFault::BadReply { message: message.into() }
    }

    pub(crate) fn decode(message: impl Into<String>) -> BuildFault {
        BuildFault::DecodeFault { message: message.into() }
    }
}

// ---- The number rule of 7.88 ----

/// The number rule of 7.88. A value is a number when its text has 1 to 64 bytes and is a number of the grammar
/// of RFC 8259, or the exact text `nan`, `inf` or `-inf`. Gives the text of the cell: an integer of 1 to 15
/// digits keeps its digits, each other number gives the nearest double as `serde_json` writes it, and
/// `nan`, `inf` and `-inf` give a JSON string. A number outside the range of a double is not a number.
///
/// ```
/// use hune_core::redis::frame::number_cell;
/// assert_eq!(number_cell(b"42").as_deref(), Some("42"));
/// assert_eq!(number_cell(b"-inf").as_deref(), Some("\"-inf\""));
/// assert_eq!(number_cell(b"0.10000000000000001").as_deref(), Some("0.1"));
/// assert_eq!(number_cell(b"1e999"), None);
/// assert_eq!(number_cell(b"0x10"), None);
/// ```
pub fn number_cell(text: &[u8]) -> Option<String> {
    if text.is_empty() || text.len() > 64 {
        return None;
    }
    match text {
        b"nan" => return Some("\"nan\"".to_owned()),
        b"inf" => return Some("\"inf\"".to_owned()),
        b"-inf" => return Some("\"-inf\"".to_owned()),
        _ => {}
    }
    if scan_number(text, 0)? != text.len() {
        return None;
    }
    // The grammar holds only ASCII bytes.
    let s = std::str::from_utf8(text).ok()?;
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.len() <= 15 && digits.bytes().all(|c| c.is_ascii_digit()) {
        return Some(s.to_owned());
    }
    let f: f64 = s.parse().ok()?;
    if !f.is_finite() {
        return None;
    }
    serde_json::Number::from_f64(f).map(|n| n.to_string())
}

/// The cell of an integer of the server (an id, a count, a PTTL): the number rule on its decimal text.
pub fn integer_cell(n: i64) -> String {
    number_cell(n.to_string().as_bytes()).unwrap_or_else(|| n.to_string())
}

/// Reads a decimal integer of the form `0` or `[1-9][0-9]*` with at most `max` as its value.
fn canonical_uint(text: &[u8], max: i64) -> Option<i64> {
    if text.is_empty() || text.len() > 15 || !text.iter().all(u8::is_ascii_digit) || (text[0] == b'0' && text.len() > 1)
    {
        return None;
    }
    let n: i64 = std::str::from_utf8(text).ok()?.parse().ok()?;
    (n <= max).then_some(n)
}

/// The cell of a time in Unix seconds (an integer from 0 to 253402300799), or `None`.
pub(crate) fn time_s_cell(text: &[u8]) -> Option<String> {
    canonical_uint(text, MAX_TIME_S).map(|n| n.to_string())
}

/// The cell of a time in epoch milliseconds (an integer from 0 to 253402300799999), or `None`.
pub(crate) fn time_ms_cell(text: &[u8]) -> Option<String> {
    canonical_uint(text, MAX_TIME_MS).map(seconds_text)
}

// ---- The types of the columns (7.88) ----

/// A type name of the table of 7.88.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ty {
    Time,
    Number,
    Bool,
    Text,
    Base64,
}

impl Ty {
    /// The type name: the member `type` of a column.
    fn name(self) -> &'static str {
        match self {
            Ty::Time => "time",
            Ty::Number => "number",
            Ty::Bool => "bool",
            Ty::Text => "text",
            Ty::Base64 => "base64",
        }
    }

    /// The ClickHouse type that selects the kind and the value check of the frame (7.16).
    fn proxy(self) -> &'static str {
        match self {
            Ty::Time => "DateTime64(3)",
            Ty::Number => "Float64",
            Ty::Bool => "Bool",
            Ty::Text | Ty::Base64 => "String",
        }
    }

    fn of_mode(mode: ValueMode) -> Ty {
        match mode {
            ValueMode::Text => Ty::Text,
            ValueMode::Base64 => Ty::Base64,
        }
    }
}

fn make_frame(
    names: Vec<String>,
    types: &[Ty],
    lines: &[String],
    bytes: u64,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    let proxies = types.iter().map(|t| t.proxy().to_owned()).collect();
    let bad = |e: crate::frame::FrameError| BuildFault::bad_reply(e.message().to_owned());
    let mut builder = FrameBuilder::new(names, proxies).map_err(bad)?;
    for line in lines {
        builder.push_row(line).map_err(bad)?;
    }
    let stats = FrameStats { read_rows: None, read_bytes: None, result_bytes: Some(bytes), ..stats };
    let mut frame = builder.finish(query_id, stats);
    for (col, t) in frame.columns.iter_mut().zip(types) {
        col.type_text = t.name().to_owned();
    }
    Ok(frame)
}

// ---- The cells and the rows ----

fn note_built(_bytes: usize) {
    #[cfg(test)]
    tests::BUILT_BYTES.with(|c| c.set(c.get() + _bytes as u64));
}

/// One cell of a row, before its text exists. The length is known without a copy.
pub(crate) enum Cell<'a> {
    Null,
    Bool(bool),
    /// A cell that is already its final text: a number or a time.
    Plain(Cow<'a, str>),
    /// A text that the cell writes as a JSON string.
    Text(&'a str),
    /// Bytes that the cell writes as a base64 JSON string.
    Base64(&'a [u8]),
}

impl Cell<'_> {
    /// The length of the cell in the line, with the escapes of JSON.
    pub(crate) fn len(&self) -> u64 {
        match self {
            Cell::Null => 4,
            Cell::Bool(true) => 4,
            Cell::Bool(false) => 5,
            Cell::Plain(t) => t.len() as u64,
            Cell::Text(t) => escaped_len(t),
            Cell::Base64(b) => (b.len().div_ceil(3) * 4) as u64 + 2,
        }
    }

    fn write(&self, line: &mut String) {
        let before = line.len();
        self.write_cell(line);
        note_built(line.len() - before);
    }

    fn write_cell(&self, line: &mut String) {
        match self {
            Cell::Null => line.push_str("null"),
            Cell::Bool(b) => line.push_str(if *b { "true" } else { "false" }),
            Cell::Plain(t) => line.push_str(t),
            Cell::Text(t) => write_json_string(line, t),
            Cell::Base64(b) => write_json_string(line, &base64_encode(b)),
        }
    }
}

/// The count of one row: 64 bytes, and for each cell its length plus 1.
pub(crate) fn row_cost(cells: &[Cell<'_>]) -> u64 {
    ROW_OVERHEAD_BYTES + cells.iter().map(|c| c.len() + 1).sum::<u64>()
}

/// The rows of a frame, with the check of the rows and of the bytes before each row is made.
pub(crate) struct Rows {
    caps: FrameCaps,
    lines: Vec<String>,
    bytes: u64,
}

impl Rows {
    pub(crate) fn new(caps: FrameCaps) -> Rows {
        Rows { caps, lines: Vec::new(), bytes: 0 }
    }

    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    /// Adds one row. The row `R + 1` is [`BuildFault::RowLimit`]. A row that takes the count above
    /// `max_result_bytes` is [`BuildFault::ByteLimit`]. The check runs before the text of the row exists.
    pub(crate) fn push(&mut self, cells: &[Cell<'_>]) -> Result<(), BuildFault> {
        if self.lines.len() as u64 >= self.caps.max_rows {
            return Err(BuildFault::rows(&self.caps));
        }
        let cost = row_cost(cells);
        if self.bytes.saturating_add(cost) > self.caps.max_result_bytes {
            return Err(BuildFault::ByteLimit);
        }
        let text: u64 = cells.iter().map(|c| c.len() + 1).sum();
        let mut line = String::with_capacity(text as usize + 2);
        line.push('[');
        for (i, c) in cells.iter().enumerate() {
            if i > 0 {
                line.push(',');
            }
            c.write(&mut line);
        }
        line.push(']');
        self.lines.push(line);
        self.bytes += cost;
        Ok(())
    }

    fn finish(
        self,
        names: Vec<String>,
        types: &[Ty],
        query_id: String,
        stats: FrameStats,
    ) -> Result<Frame, BuildFault> {
        make_frame(names, types, &self.lines, self.bytes, query_id, stats)
    }
}

/// A value of the server in its mode (7.88). `None` for a text that is not valid UTF-8.
pub(crate) fn decode(bytes: &[u8], mode: ValueMode) -> Option<Cell<'_>> {
    match mode {
        ValueMode::Text => std::str::from_utf8(bytes).ok().map(Cell::Text),
        ValueMode::Base64 => Some(Cell::Base64(bytes)),
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// A text that goes into a message: the names of the author or of a key, cut when it is long. Each character
/// outside printable ASCII (a control, a bidi mark, any other character) becomes `?`.
pub(crate) fn name_in_message(text: &str) -> Cow<'_, str> {
    if text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return shown(text);
    }
    // `shown` cuts a text of more than 200 characters: the characters after the first 201 never matter.
    let printable: String =
        text.chars().take(MESSAGE_CHARS).map(|c| if (' '..='~').contains(&c) { c } else { '?' }).collect();
    Cow::Owned(shown(&printable).into_owned())
}

/// The most characters of a name that a message reads: one more than the cut of `shown`.
const MESSAGE_CHARS: usize = 201;

pub(crate) fn key_text(key: &Key) -> Cow<'_, str> {
    match std::str::from_utf8(key.as_bytes()) {
        Ok(t) => name_in_message(t),
        Err(_) => Cow::Borrowed("(a key that is not UTF-8)"),
    }
}

// ---- The queries dbsize, count and slowlog (7.84, 7.85) ----

fn keys_frame(n: u64, query_id: String, stats: FrameStats, caps: FrameCaps) -> Result<Frame, BuildFault> {
    let n = i64::try_from(n).map_err(|_| BuildFault::bad_reply("the number of keys is out of range"))?;
    let mut rows = Rows::new(caps);
    let cell = integer_cell(n);
    rows.push(&[Cell::Plain(Cow::Borrowed(&cell))])?;
    rows.finish(names(&["keys"]), &[Ty::Number], query_id, stats)
}

/// The frame of a query `dbsize` (7.84): one row, one column `keys`. `n` is the integer of the reply of DBSIZE.
///
/// # Errors
///
/// [`BuildFault::BadReply`] for a negative number. A cap of the rows or of the bytes gives its fault.
pub fn dbsize_frame(n: i64, caps: FrameCaps, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
    let n = u64::try_from(n).map_err(|_| BuildFault::bad_reply("the reply of DBSIZE is a negative number"))?;
    keys_frame(n, query_id, stats, caps)
}

/// The frame of a query `count` (7.85): one row, one column `keys`. `n` is the number of different keys of the
/// walk (`CountSet::count`).
///
/// # Errors
///
/// A cap of the rows or of the bytes gives its fault.
pub fn count_frame(n: u64, caps: FrameCaps, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
    keys_frame(n, query_id, stats, caps)
}

/// One entry of the slow log (7.84): the first four items of the reply, with the first argument only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlowlogEntry {
    id: i64,
    time: i64,
    duration_us: i64,
    command: String,
}

impl SlowlogEntry {
    /// Makes an entry from the first three integers and the first argument of one entry of the reply of
    /// SLOWLOG GET. The caller decodes the entry, calls this function, and drops the other items at once:
    /// the arguments after the first, the address and the name of the client never enter a frame, a log or
    /// an error (7.84). `first_argument` is `None` for an array of arguments with no item.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] for an array with no item, a name of a command that is not valid UTF-8, and a
    /// time outside 0 to 253402300799.
    pub fn from_reply(
        id: i64,
        time: i64,
        duration_us: i64,
        first_argument: Option<&[u8]>,
    ) -> Result<SlowlogEntry, BuildFault> {
        let Some(arg) = first_argument else {
            return Err(BuildFault::bad_reply("an entry of the slow log has no argument"));
        };
        let Ok(command) = std::str::from_utf8(arg) else {
            return Err(BuildFault::bad_reply("the name of a command of the slow log is not valid UTF-8"));
        };
        if !(0..=MAX_TIME_S).contains(&time) {
            return Err(BuildFault::bad_reply("the time of an entry of the slow log is out of range"));
        }
        Ok(SlowlogEntry { id, time, duration_us, command: command.to_owned() })
    }
}

/// Builds the frame of a query `slowlog` (7.84), one entry at a time, in the order of the reply.
#[derive(Debug)]
pub struct SlowlogBuilder {
    rows: Rows,
}

impl std::fmt::Debug for Rows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rows").field("rows", &self.lines.len()).field("bytes", &self.bytes).finish()
    }
}

impl SlowlogBuilder {
    /// Makes a builder.
    pub fn new(caps: FrameCaps) -> SlowlogBuilder {
        SlowlogBuilder { rows: Rows::new(caps) }
    }

    /// Adds one entry.
    ///
    /// # Errors
    ///
    /// A cap of the rows or of the bytes gives its fault.
    pub fn push(&mut self, e: &SlowlogEntry) -> Result<(), BuildFault> {
        let (id, duration) = (integer_cell(e.id), integer_cell(e.duration_us));
        let time = e.time.to_string();
        self.rows.push(&[
            Cell::Plain(Cow::Borrowed(&id)),
            Cell::Plain(Cow::Borrowed(&time)),
            Cell::Plain(Cow::Borrowed(&duration)),
            Cell::Text(&e.command),
        ])
    }

    /// Makes the frame.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] when the frame check refuses a cell. The builder makes each cell itself, so this
    /// is a guard.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        self.rows.finish(
            names(&["id", "time", "duration_us", "command"]),
            &[Ty::Number, Ty::Time, Ty::Number, Ty::Text],
            query_id,
            stats,
        )
    }
}

/// The frame of a query `slowlog` from the entries of the reply, in their order.
///
/// # Errors
///
/// A cap of the rows or of the bytes gives its fault.
pub fn slowlog_frame(
    entries: &[SlowlogEntry],
    caps: FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    let mut b = SlowlogBuilder::new(caps);
    for e in entries {
        b.push(e)?;
    }
    b.finish(query_id, stats)
}

// ---- The rows of get and scan (7.85) ----

/// The replies for one key of a row of `get` or `scan` (7.85). The source sends TYPE when the frame needs
/// [`KeyRowsBuilder::needs_type`], PTTL when it needs [`KeyRowsBuilder::needs_ttl`], and GETRANGE when
/// [`KeyRowsBuilder::reads_value`] is true.
#[derive(Debug, Clone, Copy)]
pub struct KeyReplies<'a> {
    /// The key.
    pub key: &'a Key,
    /// The bulk string of the reply of TYPE.
    pub type_reply: Option<&'a [u8]>,
    /// The integer of the reply of PTTL.
    pub pttl: Option<i64>,
    /// The bytes of the reply of GETRANGE.
    pub value: Option<&'a [u8]>,
}

/// Builds the frame of a query `get` or `scan` (7.85): one row for each key, in the order of the calls.
#[derive(Debug)]
pub struct KeyRowsBuilder {
    columns: Vec<KeyColumn>,
    value: Option<ValueMode>,
    query: &'static str,
    /// The text of the pattern of a query `scan`, for the messages. A key of a scan comes from the server: a
    /// message names the pattern, never the key.
    pattern: Option<String>,
    rows: Rows,
}

impl KeyRowsBuilder {
    /// Makes a builder. `scan` is true for a query `scan` (the messages name it). `value` MUST be `Some`
    /// exactly when `columns` holds `Value`.
    pub fn new(columns: &[KeyColumn], value: Option<ValueMode>, scan: bool, caps: FrameCaps) -> KeyRowsBuilder {
        KeyRowsBuilder {
            columns: columns.to_vec(),
            value,
            query: if scan { "scan" } else { "get" },
            pattern: None,
            rows: Rows::new(caps),
        }
    }

    /// Makes a builder for a query `scan` with its pattern. A message names the pattern, never a key of the walk.
    pub fn for_scan(
        columns: &[KeyColumn],
        value: Option<ValueMode>,
        pattern: &KeyPattern,
        caps: FrameCaps,
    ) -> KeyRowsBuilder {
        KeyRowsBuilder {
            pattern: Some(name_in_message(pattern.as_str()).into_owned()),
            ..KeyRowsBuilder::new(columns, value, true, caps)
        }
    }

    /// The part of a message that names the key of a row: the key of a query `get`, or the pattern of a query
    /// `scan`.
    fn key_in_message(&self, key: &str) -> String {
        match (self.query, &self.pattern) {
            ("get", _) => format!("the key {}", name_in_message(key)),
            (_, Some(p)) => format!("a key of the pattern {p}"),
            (_, None) => "a key".to_owned(),
        }
    }

    /// True when the frame needs the reply of TYPE: the columns `type` and `value` (7.85).
    pub fn needs_type(&self) -> bool {
        self.columns.iter().any(|c| matches!(c, KeyColumn::Type | KeyColumn::Value))
    }

    /// True when the frame needs the reply of PTTL: the column `ttl_ms`.
    pub fn needs_ttl(&self) -> bool {
        self.columns.contains(&KeyColumn::TtlMs)
    }

    /// True when the source sends GETRANGE for the key: the frame has the column `value`, the reply of TYPE is
    /// `string` and the key is not redacted (7.85).
    pub fn reads_value(&self, type_reply: &[u8], key: &Key) -> bool {
        self.value.is_some() && type_reply == b"string" && !key.is_redacted()
    }

    fn fault_bad(&self, what: &str) -> BuildFault {
        BuildFault::bad_reply(format!("the {what} of a key of the query {} is missing or invalid", self.query))
    }

    /// Adds the row of one key.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] for a reply of TYPE that is not 1 to 64 bytes of `[A-Za-z0-9_-]`, a reply of
    /// PTTL below -2, and a reply that the columns need and the call does not give.
    /// [`BuildFault::DecodeFault`] for a value that is not valid UTF-8 in the mode `text`.
    /// A cap of the rows or of the bytes gives its fault.
    pub fn push(&mut self, r: KeyReplies<'_>) -> Result<(), BuildFault> {
        let key_bytes = r.key.as_bytes();
        let key_str = std::str::from_utf8(key_bytes)
            .map_err(|_| BuildFault::decode(format!("A key of the query {} is not valid UTF-8.", self.query)))?;
        let type_text = match r.type_reply {
            Some(t) => {
                let valid = (1..=64).contains(&t.len())
                    && t.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'));
                if !valid {
                    return Err(self.fault_bad("reply of TYPE"));
                }
                // The check holds only ASCII bytes.
                std::str::from_utf8(t).ok()
            }
            None => None,
        };
        let ttl_cell: Option<String> = if self.columns.contains(&KeyColumn::TtlMs) {
            match r.pttl {
                Some(-2 | -1) => None,
                Some(n) if n >= 0 => Some(integer_cell(n)),
                _ => return Err(self.fault_bad("reply of PTTL")),
            }
        } else {
            None
        };
        let mut cells: Vec<Cell<'_>> = Vec::with_capacity(self.columns.len());
        for c in &self.columns {
            cells.push(match c {
                KeyColumn::Key => Cell::Text(key_str),
                KeyColumn::Type => Cell::Text(type_text.ok_or_else(|| self.fault_bad("reply of TYPE"))?),
                KeyColumn::TtlMs => ttl_cell.as_deref().map_or(Cell::Null, |t| Cell::Plain(Cow::Borrowed(t))),
                KeyColumn::Value => {
                    let t = type_text.ok_or_else(|| self.fault_bad("reply of TYPE"))?;
                    if r.key.is_redacted() || t != "string" {
                        Cell::Null
                    } else {
                        let bytes = r.value.ok_or_else(|| self.fault_bad("reply of GETRANGE"))?;
                        let mode = self.value.unwrap_or(ValueMode::Text);
                        decode(bytes, mode).ok_or_else(|| {
                            BuildFault::decode(format!(
                                "A value of {} is not valid UTF-8 in the query {}; use the mode base64.",
                                self.key_in_message(key_str),
                                self.query
                            ))
                        })?
                    }
                }
                KeyColumn::Redacted => Cell::Bool(r.key.is_redacted()),
            });
        }
        self.rows.push(&cells)
    }

    /// Makes the frame.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] when the frame check refuses a cell. The builder makes each cell itself, so this
    /// is a guard.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        let mode_ty = Ty::of_mode(self.value.unwrap_or(ValueMode::Text));
        let (names, types): (Vec<String>, Vec<Ty>) = self
            .columns
            .iter()
            .map(|c| match c {
                KeyColumn::Key => ("key".to_owned(), Ty::Text),
                KeyColumn::Type => ("type".to_owned(), Ty::Text),
                KeyColumn::TtlMs => ("ttl_ms".to_owned(), Ty::Number),
                KeyColumn::Value => ("value".to_owned(), mode_ty),
                KeyColumn::Redacted => ("redacted".to_owned(), Ty::Bool),
            })
            .unzip();
        self.rows.finish(names, &types, query_id, stats)
    }
}

// ---- hash with fields (7.86) ----

/// The frame of a query `hash` with `fields` (7.86): one row, one column for each field object, in the order
/// of `fields`. `replies` holds the reply of HMGET: one item for each field, `None` for a field that the hash
/// does not hold.
///
/// # Errors
///
/// [`BuildFault::BadReply`] when `replies` and `fields` differ in length. [`BuildFault::FieldType`] for a
/// value that does not fit its type. A cap of the rows or of the bytes gives its fault.
pub fn hash_fields_frame(
    key: &Key,
    fields: &[HashField],
    replies: &[Option<&[u8]>],
    caps: FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    if fields.len() != replies.len() {
        return Err(BuildFault::bad_reply("the reply of HMGET has a wrong number of items"));
    }
    let mut cells: Vec<Cell<'_>> = Vec::with_capacity(fields.len());
    let mut texts: Vec<String> = Vec::with_capacity(fields.len());
    let mut types = Vec::with_capacity(fields.len());
    for (f, reply) in fields.iter().zip(replies) {
        let (ty, type_name) = match f.field_type {
            HashFieldType::Text => (Ty::Text, "text"),
            HashFieldType::Base64 => (Ty::Base64, "base64"),
            HashFieldType::Number => (Ty::Number, "number"),
            HashFieldType::TimeMs => (Ty::Time, "time_ms"),
            HashFieldType::TimeS => (Ty::Time, "time_s"),
        };
        types.push(ty);
        let fail = || BuildFault::FieldType {
            message: format!(
                "The field {} of the key {} does not fit its type {type_name} in the query hash.",
                name_in_message(&f.field),
                key_text(key)
            ),
        };
        let Some(bytes) = reply else {
            texts.push(String::new());
            continue;
        };
        // Cells that hold a text of their own are made below; the others borrow from `texts`.
        texts.push(match f.field_type {
            HashFieldType::Text | HashFieldType::Base64 => String::new(),
            HashFieldType::Number => number_cell(bytes).ok_or_else(fail)?,
            HashFieldType::TimeMs => time_ms_cell(bytes).ok_or_else(fail)?,
            HashFieldType::TimeS => time_s_cell(bytes).ok_or_else(fail)?,
        });
        if f.field_type == HashFieldType::Text && std::str::from_utf8(bytes).is_err() {
            return Err(fail());
        }
    }
    for ((f, reply), text) in fields.iter().zip(replies).zip(&texts) {
        cells.push(match reply {
            None => Cell::Null,
            Some(bytes) => match f.field_type {
                HashFieldType::Text => Cell::Text(std::str::from_utf8(bytes).unwrap_or("")),
                HashFieldType::Base64 => Cell::Base64(bytes),
                _ => Cell::Plain(Cow::Borrowed(text)),
            },
        });
    }
    let mut rows = Rows::new(caps);
    rows.push(&cells)?;
    rows.finish(fields.iter().map(|f| f.field.clone()).collect(), &types, query_id, stats)
}

// ---- list and zset (7.86) ----

/// Builds the frame of a query `list` (7.86): one row for each item, from the head to the tail.
#[derive(Debug)]
pub struct ListBuilder {
    mode: ValueMode,
    range: ListRange,
    total: usize,
    key: String,
    rows: Rows,
}

impl ListBuilder {
    /// Makes a builder. `total` is the number of items of the reply of LRANGE: the index of an item for `last`
    /// counts from the tail, so the builder needs it before the first item.
    pub fn new(key: &Key, range: ListRange, mode: ValueMode, total: usize, caps: FrameCaps) -> ListBuilder {
        ListBuilder { mode, range, total, key: key_text(key).into_owned(), rows: Rows::new(caps) }
    }

    /// Adds the next item of the reply.
    ///
    /// # Errors
    ///
    /// [`BuildFault::DecodeFault`] for an item that is not valid UTF-8 in the mode `text`. The row `R + 1` and
    /// the count of bytes give their faults.
    pub fn push(&mut self, item: &[u8]) -> Result<(), BuildFault> {
        let pos = self.rows.len();
        let cell = decode(item, self.mode).ok_or_else(|| {
            BuildFault::decode(format!(
                "An item of the key {} is not valid UTF-8 in the query list; use the mode base64.",
                self.key
            ))
        })?;
        let index: i64 = match self.range {
            ListRange::First(_) => pos as i64,
            ListRange::Last(_) => pos as i64 - self.total as i64,
        };
        let index = integer_cell(index);
        self.rows.push(&[Cell::Plain(Cow::Borrowed(&index)), cell])
    }

    /// Makes the frame.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] when the builder got a number of items other than `total`.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        if self.rows.len() != self.total {
            return Err(BuildFault::bad_reply("the reply of LRANGE has a wrong number of items"));
        }
        let ty = Ty::of_mode(self.mode);
        self.rows.finish(names(&["index", "value"]), &[Ty::Number, ty], query_id, stats)
    }
}

/// Builds the frame of a query `zset` (7.86): one row for each member, in the order of the reply.
#[derive(Debug)]
pub struct ZSetBuilder {
    mode: ValueMode,
    key: String,
    rows: Rows,
}

impl ZSetBuilder {
    /// Makes a builder.
    pub fn new(key: &Key, mode: ValueMode, caps: FrameCaps) -> ZSetBuilder {
        ZSetBuilder { mode, key: key_text(key).into_owned(), rows: Rows::new(caps) }
    }

    /// Adds the next member and its score, in the order of the reply of ZRANGE.
    ///
    /// # Errors
    ///
    /// [`BuildFault::DecodeFault`] for a member that is not valid UTF-8 in the mode `text`.
    /// [`BuildFault::BadReply`] for a score that does not follow the number rule. The row `R + 1` and the
    /// count of bytes give their faults.
    pub fn push(&mut self, member: &[u8], score: &[u8]) -> Result<(), BuildFault> {
        let cell = decode(member, self.mode).ok_or_else(|| {
            BuildFault::decode(format!(
                "A member of the key {} is not valid UTF-8 in the query zset; use the mode base64.",
                self.key
            ))
        })?;
        let score = number_cell(score).ok_or_else(|| BuildFault::bad_reply("a score of ZRANGE is not a number"))?;
        let rank = (self.rows.len() as u64 + 1).to_string();
        self.rows.push(&[Cell::Plain(Cow::Borrowed(&rank)), cell, Cell::Plain(Cow::Borrowed(&score))])
    }

    /// Makes the frame.
    ///
    /// # Errors
    ///
    /// [`BuildFault::BadReply`] when the frame check refuses a cell. This is a guard.
    pub fn finish(self, query_id: String, stats: FrameStats) -> Result<Frame, BuildFault> {
        let ty = Ty::of_mode(self.mode);
        self.rows.finish(names(&["rank", "member", "score"]), &[Ty::Number, ty, Ty::Number], query_id, stats)
    }
}

// ---- The value column (7.88) ----

/// The value column of the frame of a plan (7.88): the column that a reader of the frame uses as the value
/// of a frame of one row. `None` for a query type whose frame has no scalar.
pub fn value_column(plan: &RedisPlan) -> Option<&str> {
    use crate::redis::plan::HashPlan;
    match plan {
        RedisPlan::Info(i) => Some(match &i.fields {
            Some(f) => f.first()?.field.as_str(),
            None => "value",
        }),
        RedisPlan::DbSize | RedisPlan::Count(_) => Some("keys"),
        RedisPlan::Hash(HashPlan::Fields { fields, .. }) => Some(fields.first()?.field.as_str()),
        RedisPlan::ZSet(_) => Some("score"),
        RedisPlan::Slowlog { .. }
        | RedisPlan::Get(_)
        | RedisPlan::Scan(_)
        | RedisPlan::Hash(HashPlan::Scan { .. })
        | RedisPlan::List(_)
        | RedisPlan::Set(_) => None,
    }
}

/// The column type of a field of `info` (7.84).
pub(crate) fn info_ty(t: InfoFieldType) -> (Ty, &'static str) {
    match t {
        InfoFieldType::Number => (Ty::Number, "number"),
        InfoFieldType::Text => (Ty::Text, "text"),
        InfoFieldType::TimeS => (Ty::Time, "time_s"),
    }
}

pub(crate) fn finish_rows(
    rows: Rows,
    names: Vec<String>,
    types: &[Ty],
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    rows.finish(names, types, query_id, stats)
}

pub(crate) fn mode_ty(mode: ValueMode) -> Ty {
    Ty::of_mode(mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// The bytes of cell text that the builders wrote on this thread. The tests read it.
        pub(super) static BUILT_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    fn caps(bytes: u64) -> FrameCaps {
        FrameCaps { max_rows: 10, max_result_bytes: bytes, rows_from_ceiling: false }
    }

    /// The length of a cell is known before its text exists: a cell that does not fit makes no text.
    #[test]
    fn a_cell_that_does_not_fit_makes_no_text() {
        let big = "a\"".repeat(1 << 20);
        let bytes = vec![7u8; 3 << 20];
        let before = BUILT_BYTES.with(std::cell::Cell::get);
        let mut rows = Rows::new(caps(1_000));
        assert_eq!(rows.push(&[Cell::Text(&big)]), Err(BuildFault::ByteLimit));
        assert_eq!(rows.push(&[Cell::Base64(&bytes)]), Err(BuildFault::ByteLimit));
        assert_eq!(rows.push(&[Cell::Null, Cell::Text(&big)]), Err(BuildFault::ByteLimit));
        assert_eq!(BUILT_BYTES.with(std::cell::Cell::get), before, "a cell was written");
        // A row that fits writes its cells.
        let mut rows = Rows::new(caps(1_000));
        rows.push(&[Cell::Text("ab"), Cell::Null]).unwrap();
        assert_eq!(BUILT_BYTES.with(std::cell::Cell::get) - before, 4 + 4);
    }

    /// The length of each kind of cell is the length of its text.
    #[test]
    fn the_length_of_a_cell_is_the_length_of_its_text() {
        let samples: Vec<Cell<'_>> = vec![
            Cell::Null,
            Cell::Bool(true),
            Cell::Bool(false),
            Cell::Plain(Cow::Borrowed("12.5")),
            Cell::Text(""),
            Cell::Text("a\"b\\c\n\r\t\u{1}\u{1f}\u{7f}\u{e9}\u{1f600}"),
            Cell::Base64(b""),
            Cell::Base64(b"a"),
            Cell::Base64(b"ab"),
            Cell::Base64(b"abc"),
            Cell::Base64(b"abcd"),
        ];
        for c in samples {
            let mut out = String::new();
            c.write(&mut out);
            assert_eq!(c.len(), out.len() as u64, "{out}");
        }
    }
}

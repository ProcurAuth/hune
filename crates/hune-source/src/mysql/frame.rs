// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frame of a MySQL result (7.16, 7.67, 7.68, 8e.7).
//!
//! [`classify`] reads the column definitions of the answer of `COM_STMT_PREPARE` and refuses a type that
//! 7.67 refuses, before the query runs. [`MyFrameBuilder`] decodes each binary row, writes the JSON text
//! of each value, counts the rows and the bytes (the JSON text of each value plus 1) and stops at a cap.
//! It reuses the `FrameBuilder` of `hune-core` with a ClickHouse type text of the same kind, so the frame of
//! each kind has one writer and one set of value checks. [`apply_time_series_rule`] is the rule of 7.68.
//!
//! The functions do no I/O and read no clock.

use hune_core::frame::{Frame, FrameBuilder, FrameStats, FrameValue, Kind, write_json_string};

use crate::mysql::wire::{CHARSET_BINARY, Column, DateTime, Time, Value, colflag, ty};

/// The decode class of a column (7.67).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// An integer of 1 to 4 bytes, or `YEAR`: a JSON number.
    Int,
    /// `BIGINT`: the text of the digits.
    BigInt,
    /// `FLOAT`.
    Float,
    /// `DOUBLE`.
    Double,
    /// `DECIMAL`: the exact text.
    Decimal,
    /// `BIT` of 1 to 53 bits: a JSON number.
    BitNumber,
    /// `BIT` of 54 to 64 bits: the text of the digits.
    BitText,
    /// `DATE`: Unix seconds of the day.
    Date,
    /// `DATETIME` and `TIMESTAMP`: Unix seconds with up to 6 decimals.
    DateTime,
    /// `TIME`: a text.
    Time,
    /// A text, `ENUM`, `SET` or `JSON`.
    Text,
    /// The type `NULL`.
    Null,
}

/// One column of the frame: its name, its class and the name of 7.67 for the member `type`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ColType {
    /// The name of the column.
    pub name: String,
    /// The decode class.
    pub class: Class,
    /// The type name of 7.67.
    pub type_name: String,
}

/// A column of a type that 7.67 refuses: `422 query_error` with `mysql_code` null.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unsupported {
    /// The name of the column.
    pub column: String,
    /// The name of the type.
    pub type_name: String,
}

fn is_string_type(code: u8) -> bool {
    matches!(
        code,
        ty::VARCHAR | ty::VAR_STRING | ty::STRING | ty::TINY_BLOB | ty::MEDIUM_BLOB | ty::LONG_BLOB | ty::BLOB
    )
}

/// Gives the class and the name of one column (7.67).
///
/// # Errors
///
/// A binary string, a geometry, a vector or a type that the table does not list.
pub(crate) fn classify_column(c: &Column) -> Result<ColType, Unsupported> {
    let uns = if c.flags & colflag::UNSIGNED != 0 { " unsigned" } else { "" };
    let ok = |class: Class, name: String| Ok(ColType { name: c.name.clone(), class, type_name: name });
    let no = |name: &str| Err(Unsupported { column: c.name.clone(), type_name: name.to_owned() });
    match c.type_code {
        ty::TINY => ok(Class::Int, format!("tinyint{uns}")),
        ty::SHORT => ok(Class::Int, format!("smallint{uns}")),
        ty::INT24 => ok(Class::Int, format!("mediumint{uns}")),
        ty::LONG => ok(Class::Int, format!("int{uns}")),
        ty::YEAR => ok(Class::Int, "year".to_owned()),
        ty::LONGLONG => ok(Class::BigInt, format!("bigint{uns}")),
        ty::FLOAT => ok(Class::Float, "float".to_owned()),
        ty::DOUBLE => ok(Class::Double, "double".to_owned()),
        ty::NEWDECIMAL | ty::DECIMAL => ok(Class::Decimal, "decimal".to_owned()),
        ty::BIT if c.length <= 53 => ok(Class::BitNumber, "bit".to_owned()),
        ty::BIT if c.length <= 64 => ok(Class::BitText, "bit".to_owned()),
        ty::DATE | ty::NEWDATE => ok(Class::Date, "date".to_owned()),
        ty::DATETIME => ok(Class::DateTime, "datetime".to_owned()),
        ty::TIMESTAMP => ok(Class::DateTime, "timestamp".to_owned()),
        ty::TIME => ok(Class::Time, "time".to_owned()),
        // MySQL sends a JSON column with the character set 63: the type decides (7.67).
        ty::JSON => ok(Class::Text, "json".to_owned()),
        ty::NULL => ok(Class::Null, "null".to_owned()),
        ty::ENUM => ok(Class::Text, "enum".to_owned()),
        ty::SET => ok(Class::Text, "set".to_owned()),
        code if is_string_type(code) && c.flags & colflag::ENUM != 0 => ok(Class::Text, "enum".to_owned()),
        code if is_string_type(code) && c.flags & colflag::SET != 0 => ok(Class::Text, "set".to_owned()),
        code if is_string_type(code) && c.charset != CHARSET_BINARY => {
            let name = match code {
                ty::STRING => "char",
                ty::VARCHAR | ty::VAR_STRING => "varchar",
                _ => "text",
            };
            ok(Class::Text, name.to_owned())
        }
        ty::STRING => no("binary"),
        ty::VARCHAR | ty::VAR_STRING => no("varbinary"),
        ty::TINY_BLOB | ty::MEDIUM_BLOB | ty::LONG_BLOB | ty::BLOB => no("blob"),
        ty::GEOMETRY => no("geometry"),
        ty::VECTOR => no("vector"),
        ty::BIT => no("bit"),
        other => no(&format!("type {other}")),
    }
}

/// Gives the class of each column, in order.
///
/// # Errors
///
/// The first column of a refused type.
pub(crate) fn classify(columns: &[Column]) -> Result<Vec<ColType>, Unsupported> {
    columns.iter().map(classify_column).collect()
}

/// The ClickHouse type text that gives the kind and the value checks of a class.
fn proxy_type(class: Class) -> &'static str {
    match class {
        Class::Int | Class::BitNumber => "Int32",
        Class::BigInt | Class::BitText => "Int64",
        Class::Float | Class::Double => "Float64",
        Class::Decimal => "Decimal(76, 0)",
        Class::Date | Class::DateTime => "DateTime64(6)",
        Class::Time | Class::Text => "String",
        Class::Null => "Nothing",
    }
}

/// The caps of one query (8e.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Caps {
    /// The effective `max_result_rows`.
    pub max_rows: u64,
    /// The key `max_result_bytes`.
    pub max_bytes: u64,
}

/// Why a row cannot join the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The row is above `max_result_rows`.
    Rows,
    /// The count of bytes is above `max_result_bytes`.
    Bytes,
    /// A value does not decode. The text never holds a value.
    BadResponse(String),
}

/// The days since 1970-01-01 of a civil date (the algorithm of H. Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The Unix seconds of a date and time read as UTC, or `None` for a zero date or a date with a zero month or day.
fn unix_seconds(d: &DateTime) -> Option<i64> {
    if d.month == 0 || d.day == 0 {
        return None;
    }
    let days = days_from_civil(i64::from(d.year), i64::from(d.month), i64::from(d.day));
    Some(days * 86_400 + i64::from(d.hour) * 3600 + i64::from(d.minute) * 60 + i64::from(d.second))
}

/// Writes the fraction of `micro` with no trailing zero, after a `.`, or nothing for 0.
fn push_fraction(out: &mut String, micro: u32) {
    if micro == 0 {
        return;
    }
    let digits = format!("{micro:06}");
    out.push('.');
    out.push_str(digits.trim_end_matches('0'));
}

fn time_text(t: &Time) -> String {
    let hours = u64::from(t.days) * 24 + u64::from(t.hour);
    let mut s = String::new();
    if t.negative {
        s.push('-');
    }
    s.push_str(&format!("{hours:02}:{:02}:{:02}", t.minute, t.second));
    push_fraction(&mut s, t.micro);
    s
}

fn is_decimal_text(b: &[u8]) -> bool {
    let body = b.strip_prefix(b"-").unwrap_or(b);
    let mut parts = body.splitn(2, |c| *c == b'.');
    let int = parts.next().unwrap_or(&[]);
    let digits = |p: &[u8]| !p.is_empty() && p.iter().all(u8::is_ascii_digit);
    digits(int) && parts.next().is_none_or(digits)
}

fn bad(what: &str) -> Fault {
    Fault::BadResponse(format!("The server sent a value that does not decode as {what}."))
}

fn push_float(out: &mut String, finite: bool, text: String, v_is_nan: bool, v_pos: bool) {
    if finite {
        out.push_str(&text);
    } else if v_is_nan {
        out.push_str("\"nan\"");
    } else if v_pos {
        out.push_str("\"inf\"");
    } else {
        out.push_str("\"-inf\"");
    }
}

/// Writes the JSON text of one value of `class` to `out` (7.67).
///
/// # Errors
///
/// The value does not fit its class.
pub(crate) fn write_value(out: &mut String, class: Class, v: &Value<'_>) -> Result<(), Fault> {
    match (class, v) {
        (_, Value::Null) | (Class::Null, _) => out.push_str("null"),
        (Class::Int, Value::Int(i)) => out.push_str(&i.to_string()),
        (Class::Int, Value::UInt(u)) => out.push_str(&u.to_string()),
        (Class::Int, Value::Year(y)) => out.push_str(&y.to_string()),
        (Class::BigInt, Value::Int(i)) => {
            out.push('"');
            out.push_str(&i.to_string());
            out.push('"');
        }
        (Class::BigInt, Value::UInt(u)) => {
            out.push('"');
            out.push_str(&u.to_string());
            out.push('"');
        }
        (Class::Float, Value::Float(f)) => {
            let text = serde_json::to_string(f).unwrap_or_default();
            push_float(out, f.is_finite(), text, f.is_nan(), f.is_sign_positive());
        }
        (Class::Double, Value::Double(f)) => {
            let text = serde_json::to_string(f).unwrap_or_default();
            push_float(out, f.is_finite(), text, f.is_nan(), f.is_sign_positive());
        }
        (Class::Decimal, Value::Bytes(b)) => {
            if !is_decimal_text(b) {
                return Err(bad("a decimal"));
            }
            out.push('"');
            out.push_str(std::str::from_utf8(b).map_err(|_| bad("a decimal"))?);
            out.push('"');
        }
        (Class::BitNumber | Class::BitText, Value::Bytes(b)) => {
            if b.len() > 8 {
                return Err(bad("a bit value"));
            }
            let n = b.iter().fold(0u64, |acc, x| (acc << 8) | u64::from(*x));
            if class == Class::BitNumber {
                if n > (1u64 << 53) {
                    return Err(bad("a bit value"));
                }
                out.push_str(&n.to_string());
            } else {
                out.push('"');
                out.push_str(&n.to_string());
                out.push('"');
            }
        }
        (Class::Date, Value::Date(d) | Value::DateTime(d)) => match unix_seconds(d) {
            Some(s) => out.push_str(&s.to_string()),
            None => out.push_str("null"),
        },
        (Class::DateTime, Value::DateTime(d) | Value::Date(d)) => match unix_seconds(d) {
            Some(s) => {
                out.push_str(&s.to_string());
                push_fraction(out, d.micro);
            }
            None => out.push_str("null"),
        },
        (Class::Time, Value::Time(t)) => write_json_string(out, &time_text(t)),
        (Class::Text, Value::Bytes(b)) => {
            let s = std::str::from_utf8(b).map_err(|_| bad("a UTF-8 text"))?;
            write_json_string(out, s);
        }
        _ => return Err(bad("the type of its column")),
    }
    Ok(())
}

/// Gives the length of the JSON string that `write_json_string` writes for `s`, with no allocation.
pub(crate) fn json_string_len(s: &str) -> u64 {
    let body: u64 = s
        .chars()
        .map(|c| match c {
            '"' | '\\' | '\n' | '\r' | '\t' => 2,
            c if (c as u32) < 0x20 => 6,
            c => c.len_utf8() as u64,
        })
        .sum();
    body + 2
}

/// Gives the JSON length of a value whose text can be large (a text of the class `Text`), before any write. Other
/// values have at most a few dozen bytes and give `None`.
///
/// # Errors
///
/// A text that is not UTF-8.
fn large_value_len(class: Class, v: &Value<'_>) -> Result<Option<u64>, Fault> {
    match (class, v) {
        (Class::Text, Value::Bytes(b)) => {
            let s = std::str::from_utf8(b).map_err(|_| bad("a UTF-8 text"))?;
            Ok(Some(json_string_len(s)))
        }
        (Class::Decimal | Class::BitNumber | Class::BitText, Value::Bytes(b)) if b.len() > 128 => {
            Err(bad("its column type"))
        }
        _ => Ok(None),
    }
}

/// Builds the frame of one query, row by row, and counts rows and bytes (8e.7).
#[derive(Debug)]
pub(crate) struct MyFrameBuilder {
    types: Vec<ColType>,
    inner: FrameBuilder,
    caps: Caps,
    rows: u64,
    bytes: u64,
    line: String,
}

impl MyFrameBuilder {
    /// Makes a builder for the classified columns.
    ///
    /// # Errors
    ///
    /// The list has no column.
    pub(crate) fn new(types: Vec<ColType>, caps: Caps) -> Result<MyFrameBuilder, Fault> {
        let names = types.iter().map(|t| t.name.clone()).collect();
        let proxies = types.iter().map(|t| proxy_type(t.class).to_owned()).collect();
        let inner = FrameBuilder::new(names, proxies).map_err(|e| Fault::BadResponse(e.message().to_owned()))?;
        Ok(MyFrameBuilder { types, inner, caps, rows: 0, bytes: 0, line: String::new() })
    }

    /// Gives the count of bytes: for each value, its JSON length plus 1.
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Adds one decoded row. The row after `max_rows` rows gives [`Fault::Rows`]. The byte count is checked for
    /// each value. For a text, the check comes before Hune writes the JSON text of the value, so a value above the
    /// cap never takes the memory of its JSON text (8e.7). A builder that gave a fault MUST NOT be used again.
    ///
    /// # Errors
    ///
    /// A cap, a value that does not decode, or a row of a wrong shape.
    pub(crate) fn push_row(&mut self, values: &[Value<'_>]) -> Result<(), Fault> {
        if self.rows >= self.caps.max_rows {
            return Err(Fault::Rows);
        }
        if values.len() != self.types.len() {
            return Err(Fault::BadResponse("A row has another number of values than the columns.".to_owned()));
        }
        let mut line = std::mem::take(&mut self.line);
        line.clear();
        line.push('[');
        let mut bytes = self.bytes;
        for (i, (t, v)) in self.types.iter().zip(values).enumerate() {
            let known = match large_value_len(t.class, v) {
                Ok(n) => n,
                Err(f) => {
                    self.line = line;
                    return Err(f);
                }
            };
            if let Some(n) = known
                && bytes.saturating_add(n + 1) > self.caps.max_bytes
            {
                self.line = line;
                return Err(Fault::Bytes);
            }
            if i > 0 {
                line.push(',');
            }
            let at = line.len();
            if let Err(f) = write_value(&mut line, t.class, v) {
                self.line = line;
                return Err(f);
            }
            let written = (line.len() - at) as u64;
            debug_assert!(known.is_none_or(|n| n == written), "the JSON length of a text is its written length");
            bytes = bytes.saturating_add(written + 1);
            if bytes > self.caps.max_bytes {
                self.line = line;
                return Err(Fault::Bytes);
            }
        }
        line.push(']');
        let pushed = self.inner.push_row(&line);
        self.line = line;
        pushed.map_err(|e| Fault::BadResponse(e.message().to_owned()))?;
        self.rows += 1;
        self.bytes = bytes;
        Ok(())
    }

    /// Ends the frame. The member `type` of each column is the name of 7.67.
    pub(crate) fn finish(self, query_id: String, elapsed_ms: u64) -> Frame {
        let stats = FrameStats { elapsed_ms, read_rows: None, read_bytes: None, result_bytes: Some(self.bytes) };
        let mut frame = self.inner.finish(query_id, stats);
        for (col, t) in frame.columns.iter_mut().zip(&self.types) {
            col.type_text = t.type_name.clone();
        }
        frame
    }
}

/// Tells if `s` matches `^-?[0-9]+(\.[0-9]{1,9})?$` with no leading zero in the integer part.
fn is_time_text(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    digits(int) && (int.len() == 1 || !int.starts_with('0')) && frac.is_none_or(|f| digits(f) && f.len() <= 9)
}

/// Applies the rule of 7.68 to the frame of a `time_series` query of a `mysql` source. Gives true when it
/// changed the frame. It is the rule of 7.16b, with the names `time` and `time_sec`.
pub fn apply_time_series_rule(frame: &mut Frame) -> bool {
    if frame.columns.iter().any(|c| c.kind == Kind::Time) {
        return false;
    }
    let Some(first) = frame.columns.first() else {
        return false;
    };
    if !matches!(first.name.as_str(), "time" | "time_sec") || !matches!(first.kind, Kind::Number | Kind::NumberText) {
        return false;
    }
    let ok = first.values().all(|v| match (first.kind, v) {
        (_, FrameValue::Null) => true,
        (Kind::Number, FrameValue::Number(_)) => true,
        (Kind::NumberText, FrameValue::Text(s)) => is_time_text(s),
        _ => false,
    });
    if ok {
        frame.columns[0].kind = Kind::Time;
    }
    ok
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;

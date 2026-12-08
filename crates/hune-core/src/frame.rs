// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frame of 7.16: the one columnar JSON answer of a query.
//!
//! A data source reads its rows and builds a [`Frame`] with a [`FrameBuilder`]. The builder
//! maps each ClickHouse type text to a [`Kind`] with [`map_type`]. It checks each value against
//! the table of 7.16 and stores it in a compact column. The frame writes the JSON of 7.16 with
//! [`Frame::write_json`].
//!
//! This module does no I/O. It does not read a clock or a random source.
//!
//! Storage. A column keeps its values as text in one buffer with one `u32` end offset for each
//! cell. A `bool` column keeps one byte for each cell. Thus a frame takes about the size of
//! the rows that a source reads, and the memory budget of 8.4 holds. A value of the kinds
//! `number` and `time` keeps its exact digits, and the JSON output writes them as they are.

use crate::time::{days_from_civil, days_in_month};
use std::borrow::Cow;
use std::fmt;

/// The kind of a column (7.16): the form that the browser reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Unix seconds, with a fraction for `DateTime64`.
    Time,
    /// A JSON number, or the text `nan`, `inf` or `-inf`.
    Number,
    /// A text with the exact integer or decimal.
    NumberText,
    /// A text.
    Text,
    /// `true` or `false`.
    Bool,
    /// Only `null`.
    Null,
}

impl Kind {
    /// Gives the kind as the text of the member `kind` of 7.16.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Time => "time",
            Kind::Number => "number",
            Kind::NumberText => "number_text",
            Kind::Text => "text",
            Kind::Bool => "bool",
            Kind::Null => "null",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The value check of a column: the kind and the accepted forms of 7.16 (second table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueForm {
    /// A JSON number, `"nan"`, `"inf"` or `"-inf"`. Kind `number`.
    Number,
    /// A text that matches `^-?[0-9]+$`. Kind `number_text`.
    Integer,
    /// A text that matches `^-?[0-9]+(\.[0-9]+)?$`. Kind `number_text`.
    Decimal,
    /// A text or a number that matches `^-?[0-9]+(\.[0-9]{1,9})?$`. Kind `time`.
    DateTime,
    /// A text `YYYY-MM-DD` that is a real date. Kind `time`.
    Date,
    /// `true` or `false`. Kind `bool`.
    Bool,
    /// Any JSON value. Kind `text`.
    Text,
    /// Only `null`. Kind `null`.
    Null,
}

impl ValueForm {
    /// Gives the kind of the columns that use this form.
    pub fn kind(self) -> Kind {
        match self {
            ValueForm::Number => Kind::Number,
            ValueForm::Integer | ValueForm::Decimal => Kind::NumberText,
            ValueForm::DateTime | ValueForm::Date => Kind::Time,
            ValueForm::Bool => Kind::Bool,
            ValueForm::Text => Kind::Text,
            ValueForm::Null => Kind::Null,
        }
    }
}

/// Tells if `s` has the form `name(...)`, with the last byte of `s` as the closing parenthesis.
/// Gives the text between the parentheses.
fn inner_of<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(name)?.strip_prefix('(')?;
    let inner = rest.strip_suffix(')')?;
    // The first parenthesis must close at the last byte: `inner` stays balanced.
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for &b in inner.as_bytes() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'`' => quote = Some(b),
            b'(' => depth += 1,
            b')' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    (depth == 0 && quote.is_none()).then_some(inner)
}

/// Gives the text after the first comma of `s` that is outside parentheses and quotes.
fn after_first_top_level_comma(s: &str) -> Option<&str> {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'`' => quote = Some(b),
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return Some(s[i + 1..].trim()),
            _ => {}
        }
    }
    None
}

/// Removes the wrappers `Nullable(...)`, `LowCardinality(...)` and `SimpleAggregateFunction(f, T)`
/// at any depth and in any order. Gives the type that remains.
pub fn strip_wrappers(type_text: &str) -> &str {
    let mut t = type_text.trim();
    loop {
        if let Some(inner) = inner_of(t, "Nullable").or_else(|| inner_of(t, "LowCardinality")) {
            t = inner.trim();
        } else if let Some(inner) = inner_of(t, "SimpleAggregateFunction") {
            match after_first_top_level_comma(inner) {
                Some(rest) => t = rest,
                None => return t,
            }
        } else {
            return t;
        }
    }
}

/// Maps a ClickHouse type text to its value form, with the table of 7.16.
///
/// The function never fails: a type that the table does not list maps to [`ValueForm::Text`].
pub fn map_type(type_text: &str) -> ValueForm {
    let t = strip_wrappers(type_text);
    let name = t.split('(').next().unwrap_or(t).trim();
    match name {
        "UInt8" | "UInt16" | "UInt32" | "Int8" | "Int16" | "Int32" | "Float32" | "Float64" | "BFloat16" => {
            ValueForm::Number
        }
        "UInt64" | "Int64" | "UInt128" | "Int128" | "UInt256" | "Int256" => ValueForm::Integer,
        "Decimal" | "Decimal32" | "Decimal64" | "Decimal128" | "Decimal256" => ValueForm::Decimal,
        "Bool" => ValueForm::Bool,
        "Date" | "Date32" => ValueForm::Date,
        "DateTime" | "DateTime64" => ValueForm::DateTime,
        "Nothing" => ValueForm::Null,
        // String, FixedString, UUID, IPv4, IPv6, Enum8, Enum16 and every other type.
        _ => ValueForm::Text,
    }
}

/// Gives the kind of a ClickHouse type text (7.16).
pub fn kind_of_type(type_text: &str) -> Kind {
    map_type(type_text).kind()
}

/// The error of a header, a row or a value that breaks 8.4 or 7.16.
///
/// The message names the column and the rule. It never holds a value of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameError {
    message: String,
}

impl FrameError {
    fn new(message: impl Into<String>) -> Self {
        FrameError { message: message.into() }
    }

    /// Gives the message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FrameError {}

/// A value of a frame cell. The text variants borrow from the column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameValue<'a> {
    /// A NULL.
    Null,
    /// A boolean.
    Bool(bool),
    /// A JSON number with its exact digits. The JSON output writes the digits as they are.
    Number(&'a str),
    /// A text. The JSON output writes it as a JSON string.
    Text(&'a str),
}

/// The values of one column.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Data {
    /// Text cells in one buffer. `ends[i]` is the end of cell `i`; `nulls[i]` marks a NULL.
    Text { buf: String, ends: Vec<u32>, nulls: Option<Vec<bool>> },
    /// One byte for each cell: 0 false, 1 true, 2 NULL.
    Bool(Vec<u8>),
    /// A column of the kind `null`: only the count of cells.
    Null(usize),
}

impl Data {
    fn len(&self) -> usize {
        match self {
            Data::Text { ends, .. } => ends.len(),
            Data::Bool(v) => v.len(),
            Data::Null(n) => *n,
        }
    }

    fn push_null(&mut self) {
        match self {
            Data::Text { buf, ends, nulls } => {
                let n = ends.len();
                nulls.get_or_insert_with(|| vec![false; n]).push(true);
                // A text column checks the size in `push_text`; a NULL adds no byte.
                ends.push(buf.len() as u32);
            }
            Data::Bool(v) => v.push(2),
            Data::Null(n) => *n += 1,
        }
    }

    /// Gives the text of the cell `row` of a text column, or `None` for a NULL, a cell out of range or another form.
    fn text_cell(&self, row: usize) -> Option<&str> {
        let Data::Text { buf, ends, nulls } = self else {
            return None;
        };
        let end = *ends.get(row)? as usize;
        if nulls.as_ref().is_some_and(|n| n[row]) {
            return None;
        }
        let start = if row == 0 { 0 } else { ends[row - 1] as usize };
        Some(&buf[start..end])
    }

    fn push_text(&mut self, text: &str) -> Result<(), FrameError> {
        if let Data::Text { buf, ends, nulls } = self {
            if buf.len().saturating_add(text.len()) > u32::MAX as usize {
                return Err(FrameError::new("a column holds more than 4 GiB of text"));
            }
            buf.push_str(text);
            ends.push(buf.len() as u32);
            if let Some(n) = nulls {
                n.push(false);
            }
        }
        Ok(())
    }

    /// A copy of the first `rows` cells.
    fn head(&self, rows: usize) -> Data {
        match self {
            Data::Text { buf, ends, nulls } => {
                let n = rows.min(ends.len());
                let end = if n == 0 { 0 } else { ends[n - 1] as usize };
                Data::Text {
                    buf: buf[..end].to_owned(),
                    ends: ends[..n].to_vec(),
                    nulls: nulls.as_ref().map(|v| v[..n].to_vec()),
                }
            }
            Data::Bool(v) => Data::Bool(v[..rows.min(v.len())].to_vec()),
            Data::Null(n) => Data::Null((*n).min(rows)),
        }
    }

    fn shrink(&mut self) {
        match self {
            Data::Text { buf, ends, nulls } => {
                buf.shrink_to_fit();
                ends.shrink_to_fit();
                if let Some(n) = nulls {
                    n.shrink_to_fit();
                }
            }
            Data::Bool(v) => v.shrink_to_fit(),
            Data::Null(_) => {}
        }
    }
}

/// One column of a frame: its name, its ClickHouse type text, its kind and its values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// The column name, exactly as the source gives it. Two columns can have the same name.
    pub name: String,
    /// The ClickHouse type text, exactly as the source gives it.
    pub type_text: String,
    /// The kind of 7.16.
    pub kind: Kind,
    form: ValueForm,
    data: Data,
}

impl Column {
    /// Makes an empty column and finds its kind from the type text.
    pub fn new(name: impl Into<String>, type_text: impl Into<String>) -> Self {
        let type_text = type_text.into();
        let form = map_type(&type_text);
        let data = match form {
            ValueForm::Bool => Data::Bool(Vec::new()),
            ValueForm::Null => Data::Null(0),
            _ => Data::Text { buf: String::new(), ends: Vec::new(), nulls: None },
        };
        Column { name: name.into(), type_text, kind: form.kind(), form, data }
    }

    /// Gives the number of values of the column.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Tells if the column has no value.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Gives the value at `row`, or `None` when `row` is outside the column.
    pub fn value(&self, row: usize) -> Option<FrameValue<'_>> {
        match &self.data {
            Data::Bool(v) => Some(match *v.get(row)? {
                0 => FrameValue::Bool(false),
                1 => FrameValue::Bool(true),
                _ => FrameValue::Null,
            }),
            Data::Null(n) => (row < *n).then_some(FrameValue::Null),
            Data::Text { buf, ends, nulls } => {
                let end = *ends.get(row)? as usize;
                if nulls.as_ref().is_some_and(|n| n[row]) {
                    return Some(FrameValue::Null);
                }
                let start = if row == 0 { 0 } else { ends[row - 1] as usize };
                let text = &buf[start..end];
                let raw_number = match self.kind {
                    Kind::Time => true,
                    // `nan`, `inf` and `-inf` are the only numbers that do not end with a digit.
                    Kind::Number => text.as_bytes().last().is_some_and(u8::is_ascii_digit),
                    _ => false,
                };
                Some(if raw_number { FrameValue::Number(text) } else { FrameValue::Text(text) })
            }
        }
    }

    /// Iterates over the values of the column.
    pub fn values(&self) -> impl Iterator<Item = FrameValue<'_>> + '_ {
        (0..self.len()).filter_map(|i| self.value(i))
    }

    /// A copy of the column with the first `rows` values only.
    pub fn head(&self, rows: usize) -> Column {
        Column {
            name: self.name.clone(),
            type_text: self.type_text.clone(),
            kind: self.kind,
            form: self.form,
            data: self.data.head(rows),
        }
    }

    /// Gives the heap memory of the values, in bytes.
    pub fn heap_bytes(&self) -> usize {
        match &self.data {
            Data::Text { buf, ends, nulls } => {
                buf.capacity() + ends.capacity() * 4 + nulls.as_ref().map_or(0, |n| n.capacity())
            }
            Data::Bool(v) => v.capacity(),
            Data::Null(_) => 0,
        }
    }

    /// Makes a column of the kind `null`, with `len` null cells (7.94). Its type text is `null`.
    ///
    /// The lookup join (7.94) uses it for a `fields` column that a MongoDB frame lacks (7.16c).
    pub(crate) fn null_column(name: impl Into<String>, len: usize) -> Self {
        Column {
            name: name.into(),
            type_text: "null".to_owned(),
            kind: Kind::Null,
            form: ValueForm::Null,
            data: Data::Null(len),
        }
    }

    /// Makes an empty column with the name, the type text, the kind and the form of `self`.
    ///
    /// The column reserves room for `rows` cells and `text_bytes` bytes of text, so a copy of
    /// cells does not grow the buffers by steps.
    pub(crate) fn empty_like(&self, rows: usize, text_bytes: usize) -> Self {
        let data = match &self.data {
            Data::Text { .. } => Data::Text {
                buf: String::with_capacity(text_bytes.min(u32::MAX as usize)),
                ends: Vec::with_capacity(rows),
                nulls: None,
            },
            Data::Bool(_) => Data::Bool(Vec::with_capacity(rows)),
            Data::Null(_) => Data::Null(0),
        };
        Column { name: self.name.clone(), type_text: self.type_text.clone(), kind: self.kind, form: self.form, data }
    }

    /// Adds a NULL cell at the end.
    pub(crate) fn push_null(&mut self) {
        self.data.push_null();
    }

    /// Adds a copy of the cell `row` of `from` at the end. A cell that is out of range copies as a NULL.
    ///
    /// # Errors
    /// The column holds more than 4 GiB of text, or `from` has a form other than the form of `self`.
    pub(crate) fn push_copy(&mut self, from: &Column, row: usize) -> Result<(), FrameError> {
        match (&mut self.data, &from.data) {
            (Data::Text { .. }, Data::Text { .. }) => match from.data.text_cell(row) {
                Some(text) => self.data.push_text(text),
                None => {
                    self.data.push_null();
                    Ok(())
                }
            },
            (Data::Bool(to), Data::Bool(src)) => {
                to.push(src.get(row).copied().unwrap_or(2));
                Ok(())
            }
            (Data::Null(n), Data::Null(_)) => {
                *n += 1;
                Ok(())
            }
            _ => Err(FrameError::new("a cell has the form of another column")),
        }
    }

    /// Gives the byte length of the raw text of the cell `row`: the digits or the text of a value, with no quote
    /// mark and no escape. It is 4 for `true`, 5 for `false`, and 0 for a NULL or a cell out of range.
    pub(crate) fn cell_len(&self, row: usize) -> usize {
        match &self.data {
            Data::Text { .. } => self.data.text_cell(row).map_or(0, str::len),
            Data::Bool(v) => match v.get(row) {
                Some(0) => 5,
                Some(1) => 4,
                _ => 0,
            },
            Data::Null(_) => 0,
        }
    }

    /// Gives the byte length of the JSON text of the cell `row`, as `Frame::write_json` writes it (7.96).
    ///
    /// A text has its quote marks and its escapes. A number or a time has its digits. A NULL is 4 (`null`),
    /// `true` is 4 and `false` is 5. A cell out of range is 0.
    pub(crate) fn json_cell_len(&self, row: usize) -> u64 {
        match self.value(row) {
            None => 0,
            Some(FrameValue::Null) => 4,
            Some(FrameValue::Bool(true)) => 4,
            Some(FrameValue::Bool(false)) => 5,
            Some(FrameValue::Number(digits)) => digits.len() as u64,
            Some(FrameValue::Text(text)) => json_string_len(text),
        }
    }

    /// Gives the sum of `json_cell_len` over each cell of the column. The cost is linear in the bytes of the column.
    pub(crate) fn json_bytes(&self) -> u64 {
        match &self.data {
            Data::Null(n) => (*n as u64).saturating_mul(4),
            Data::Bool(_) | Data::Text { .. } => {
                (0..self.len()).fold(0u64, |sum, row| sum.saturating_add(self.json_cell_len(row)))
            }
        }
    }

    /// Checks one raw JSON value against the form of the column and adds it.
    ///
    /// `raw` is one JSON value with no space around it. The error never holds the value.
    fn push_raw(&mut self, raw: &str) -> Result<(), String> {
        if raw == "null" {
            self.data.push_null();
            return Ok(());
        }
        let fail = |rule: &str| Err(format!("{rule}, found {}", json_type_name(raw)));
        match self.form {
            ValueForm::Null => fail("expected null"),
            ValueForm::Bool => match raw {
                "true" => self.push_bool(true),
                "false" => self.push_bool(false),
                _ => fail("expected true, false or null"),
            },
            ValueForm::Number => {
                if is_json_number(raw) {
                    return self.push_text_checked(raw);
                }
                match json_string_content(raw).as_deref() {
                    Some(s @ ("nan" | "inf" | "-inf")) => self.push_text_checked(s),
                    _ => fail("expected a number, \"nan\", \"inf\", \"-inf\" or null"),
                }
            }
            ValueForm::Integer => match json_string_content(raw) {
                Some(s) if is_integer_text(&s) => self.push_text_checked(&s),
                _ => fail("expected a text of digits or null"),
            },
            ValueForm::Decimal => match json_string_content(raw) {
                Some(s) if is_decimal_text(&s, usize::MAX) => self.push_text_checked(&s),
                _ => fail("expected a text of a decimal or null"),
            },
            ValueForm::DateTime => {
                let digits = if raw.starts_with('"') { json_string_content(raw) } else { Some(Cow::Borrowed(raw)) };
                match digits {
                    // The leading-zero rule keeps the JSON output valid: a JSON number has none.
                    Some(s) if is_decimal_text(&s, 9) && !has_leading_zero(&s) => self.push_text_checked(&s),
                    _ => fail("expected Unix seconds as a text or a number, or null"),
                }
            }
            ValueForm::Date => match json_string_content(raw).as_deref().and_then(parse_date) {
                Some(seconds) => self.push_text_checked(&seconds.to_string()),
                None => fail("expected a date YYYY-MM-DD or null"),
            },
            ValueForm::Text => {
                if raw.starts_with('"') {
                    match json_string_content(raw) {
                        Some(s) => self.push_text_checked(&s),
                        None => fail("expected valid JSON text"),
                    }
                } else {
                    self.push_text_checked(&compact_json(raw))
                }
            }
        }
    }

    fn push_bool(&mut self, v: bool) -> Result<(), String> {
        if let Data::Bool(bits) = &mut self.data {
            bits.push(u8::from(v));
        }
        Ok(())
    }

    fn push_text_checked(&mut self, s: &str) -> Result<(), String> {
        self.data.push_text(s).map_err(|e| e.message)
    }
}

/// Names the JSON type of a raw value, for an error message.
fn json_type_name(raw: &str) -> &'static str {
    match raw.as_bytes().first() {
        Some(b'"') => "a JSON string",
        Some(b'[') => "a JSON array",
        Some(b'{') => "a JSON object",
        Some(b't' | b'f') => "a JSON boolean",
        Some(b'n') => "null",
        _ => "a JSON number",
    }
}

/// Gives the content of a JSON string, or `None` when `raw` is not a JSON string.
fn json_string_content(raw: &str) -> Option<Cow<'_, str>> {
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    if !inner.contains('\\') {
        return Some(Cow::Borrowed(inner));
    }
    serde_json::from_str::<String>(raw).ok().map(Cow::Owned)
}

/// Tells if `s` is a JSON number (RFC 8259).
fn is_json_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if b.get(i) == Some(&b'-') {
        i += 1;
    }
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == b.len()
}

/// Tells if `s` matches `^-?[0-9]+$`.
fn is_integer_text(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())
}

/// Tells if `s` matches `^-?[0-9]+(\.[0-9]{1,max_fraction})?$`.
fn is_decimal_text(s: &str, max_fraction: usize) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    digits(int) && frac.is_none_or(|f| digits(f) && f.len() <= max_fraction)
}

/// Tells if the integer part of a decimal text has a zero followed by another digit.
fn has_leading_zero(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let int = body.split('.').next().unwrap_or(body);
    int.len() > 1 && int.starts_with('0')
}

/// Reads `YYYY-MM-DD`. Gives the Unix seconds of 00:00:00 UTC of that day, or `None` when the
/// text is not a real date.
pub fn parse_date(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = &b[r];
        part.iter().all(u8::is_ascii_digit).then(|| part.iter().fold(0i64, |a, d| a * 10 + i64::from(d - b'0')))
    };
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400)
}

/// Removes the insignificant white space of one valid JSON value.
fn compact_json(raw: &str) -> Cow<'_, str> {
    if !raw.bytes().any(|b| matches!(b, b' ' | b'\n' | b'\t' | b'\r')) {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut in_string = false;
    let mut escaped = false;
    for c in raw.chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if !matches!(c, ' ' | '\n' | '\t' | '\r') {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// Gives the raw text of each item of a JSON array that serde has checked.
struct ArrayItems<'a> {
    text: &'a str,
    pos: usize,
    done: bool,
}

impl<'a> ArrayItems<'a> {
    /// `text` MUST be a valid JSON array.
    fn new(text: &'a str) -> Self {
        let bytes = text.as_bytes();
        let mut pos = 0;
        while bytes.get(pos).is_some_and(|b| b.is_ascii_whitespace()) {
            pos += 1;
        }
        // Skip the opening bracket.
        pos += 1;
        ArrayItems { text, pos, done: false }
    }
}

impl<'a> Iterator for ArrayItems<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.done {
            return None;
        }
        let b = self.text.as_bytes();
        let skip_ws = |mut p: usize| {
            while b.get(p).is_some_and(|c| c.is_ascii_whitespace()) {
                p += 1;
            }
            p
        };
        let start = skip_ws(self.pos);
        if b.get(start) == Some(&b']') {
            self.done = true;
            return None;
        }
        // Scan one value: a string, a nested array or object, or a scalar word.
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        let mut end = start;
        while let Some(&c) = b.get(end) {
            if in_string {
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == b'"' {
                    in_string = false;
                    if depth == 0 {
                        end += 1;
                        break;
                    }
                }
            } else {
                match c {
                    b'"' => in_string = true,
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                        if depth == 0 {
                            end += 1;
                            break;
                        }
                    }
                    b',' | b' ' | b'\t' | b'\n' | b'\r' if depth == 0 => break,
                    _ => {}
                }
            }
            end += 1;
        }
        let item = &self.text[start..end];
        let after = skip_ws(end);
        match b.get(after) {
            Some(b',') => self.pos = after + 1,
            _ => {
                self.pos = after;
                self.done = true;
            }
        }
        Some(item)
    }
}

/// Reads the header lines of 8.4: a JSON array of texts.
pub fn parse_header_line(line: &str, what: &str) -> Result<Vec<String>, FrameError> {
    serde_json::from_str::<Vec<String>>(line)
        .map_err(|_| FrameError::new(format!("the line of the column {what} is not a JSON array of texts")))
}

/// Tells if `line` is one valid JSON array.
fn is_json_array(line: &str) -> bool {
    line.trim_start().starts_with('[') && serde_json::from_str::<serde::de::IgnoredAny>(line).is_ok()
}

/// The `stats` of a frame (7.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameStats {
    /// The time from the send of the request to the end of the answer, in milliseconds.
    pub elapsed_ms: u64,
    /// `read_rows` of `X-ClickHouse-Summary`, or `None`.
    pub read_rows: Option<u64>,
    /// `read_bytes` of `X-ClickHouse-Summary`, or `None`.
    pub read_bytes: Option<u64>,
    /// `result_bytes` of `X-ClickHouse-Summary`, or `None`.
    pub result_bytes: Option<u64>,
}

/// One frame (7.16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The etag of the request. The server sets it. `None` in a preview.
    pub etag: Option<String>,
    /// The query id of 8.10.
    pub query_id: String,
    /// `I` of 7.4. The server sets it. The JSON has no member when it is `None`.
    pub interval_ms: Option<u64>,
    /// The columns, in the order of the SQL.
    pub columns: Vec<Column>,
    /// The number of rows.
    pub rows: usize,
    /// The statistics.
    pub stats: FrameStats,
    /// `true`: the JSON writes each column that the delta codec makes smaller in the coded form (7.16a). The server sets it
    /// when the request asks for it. The default is `false`.
    pub delta: bool,
}

impl Frame {
    /// Gives the heap memory of the values and the names, in bytes.
    pub fn approx_bytes(&self) -> usize {
        self.columns.iter().map(|c| c.heap_bytes() + c.name.len() + c.type_text.len()).sum()
    }

    /// A copy of the frame with the first `rows` rows only. The statistics stay as they are, and `etag` is `None`.
    pub fn head(&self, rows: usize) -> Frame {
        Frame {
            etag: None,
            query_id: self.query_id.clone(),
            interval_ms: self.interval_ms,
            columns: self.columns.iter().map(|c| c.head(rows)).collect(),
            rows: self.rows.min(rows),
            stats: self.stats,
            delta: false,
        }
    }

    /// Writes the compact JSON of 7.16 at the end of `out`.
    pub fn write_json(&self, out: &mut String) {
        out.push('{');
        if let Some(etag) = &self.etag {
            out.push_str("\"etag\":");
            write_json_string(out, etag);
            out.push(',');
        }
        out.push_str("\"query_id\":");
        write_json_string(out, &self.query_id);
        if let Some(i) = self.interval_ms {
            out.push_str(",\"interval_ms\":");
            out.push_str(&i.to_string());
        }
        // The coded form of each column that the codec makes smaller (7.16a). Only a request that asks for it has them.
        let coded: Vec<Option<Vec<Option<String>>>> =
            self.columns.iter().map(|c| if self.delta { crate::frame_delta::encode_column(c) } else { None }).collect();
        out.push_str(",\"columns\":[");
        for (i, c) in self.columns.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"name\":");
            write_json_string(out, &c.name);
            out.push_str(",\"type\":");
            write_json_string(out, &c.type_text);
            out.push_str(",\"kind\":\"");
            out.push_str(c.kind.as_str());
            out.push('"');
            if coded[i].is_some() {
                out.push_str(",\"codec\":\"delta\"");
            }
            out.push('}');
        }
        out.push_str("],\"values\":[");
        for (i, c) in self.columns.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('[');
            if let Some(cells) = &coded[i] {
                for (j, cell) in cells.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    match cell {
                        Some(t) => write_json_string(out, t),
                        None => out.push_str("null"),
                    }
                }
                out.push(']');
                continue;
            }
            for (j, v) in c.values().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                match v {
                    FrameValue::Null => out.push_str("null"),
                    FrameValue::Bool(true) => out.push_str("true"),
                    FrameValue::Bool(false) => out.push_str("false"),
                    FrameValue::Number(digits) => out.push_str(digits),
                    FrameValue::Text(t) => write_json_string(out, t),
                }
            }
            out.push(']');
        }
        out.push_str("],\"rows\":");
        out.push_str(&self.rows.to_string());
        out.push_str(",\"stats\":{\"elapsed_ms\":");
        out.push_str(&self.stats.elapsed_ms.to_string());
        for (name, v) in [
            ("read_rows", self.stats.read_rows),
            ("read_bytes", self.stats.read_bytes),
            ("result_bytes", self.stats.result_bytes),
        ] {
            out.push_str(",\"");
            out.push_str(name);
            out.push_str("\":");
            match v {
                Some(n) => out.push_str(&n.to_string()),
                None => out.push_str("null"),
            }
        }
        out.push_str("}}");
    }

    /// Gives the compact JSON of 7.16.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(self.approx_bytes() + 256);
        self.write_json(&mut out);
        out
    }
}

/// Writes `s` as a JSON string. It escapes `"`, `\` and the control characters only.
pub fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                out.push(char::from_digit(c as u32 >> 4, 16).unwrap_or('0'));
                out.push(char::from_digit(c as u32 & 15, 16).unwrap_or('0'));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The bytes that `write_json_string` adds to a byte, by the value of the byte: 5 for a control character with
/// a 6-byte escape, 1 for `"`, `\`, the line end, the carriage return and the tab, and 0 for each other byte.
const ESCAPE_EXTRA: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < 0x20 {
        table[i] = 5;
        i += 1;
    }
    table[b'\n' as usize] = 1;
    table[b'\r' as usize] = 1;
    table[b'\t' as usize] = 1;
    table[b'"' as usize] = 1;
    table[b'\\' as usize] = 1;
    table
};

/// Tells if one of the 8 bytes of `x` is below 0x20, or is `"` or `\`.
fn has_escape_byte(x: u64) -> bool {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGHS: u64 = 0x8080_8080_8080_8080;
    let has_zero = |v: u64| v.wrapping_sub(ONES) & !v & HIGHS != 0;
    let below_0x20 = x.wrapping_sub(ONES * 0x20) & !x & HIGHS != 0;
    below_0x20 || has_zero(x ^ (ONES * u64::from(b'"'))) || has_zero(x ^ (ONES * u64::from(b'\\')))
}

/// Gives the byte length of `s` written as a JSON string by [`write_json_string`]: the two quote marks, and the
/// escapes of `"`, `\`, the line end, the carriage return, the tab (2 bytes) and the other control characters (6 bytes).
///
/// The cost is linear. A block of 8 bytes with no byte to escape takes one test. The server uses it to size the
/// buffer of the text of an answer (7.96).
pub fn json_string_len(s: &str) -> u64 {
    // Each byte of a multi-byte character is at least 0x80 and stays as it is.
    let bytes = s.as_bytes();
    let mut extra = 0u64;
    let (blocks, rest) = bytes.as_chunks::<8>();
    for block in blocks {
        if has_escape_byte(u64::from_le_bytes(*block)) {
            extra += block.iter().map(|b| u64::from(ESCAPE_EXTRA[usize::from(*b)])).sum::<u64>();
        }
    }
    extra += rest.iter().map(|b| u64::from(ESCAPE_EXTRA[usize::from(*b)])).sum::<u64>();
    bytes.len() as u64 + 2 + extra
}

/// Builds a frame row by row from the lines of 8.4.
#[derive(Debug)]
pub struct FrameBuilder {
    columns: Vec<Column>,
    rows: usize,
}

impl FrameBuilder {
    /// Makes a builder from the two header lines of 8.4: the column names and the type texts.
    ///
    /// # Errors
    /// The lists have no column, or they differ in length.
    pub fn new(names: Vec<String>, types: Vec<String>) -> Result<Self, FrameError> {
        if names.is_empty() {
            return Err(FrameError::new("the answer has no column"));
        }
        if names.len() != types.len() {
            return Err(FrameError::new("the list of names and the list of types differ in length"));
        }
        let columns = names.into_iter().zip(types).map(|(n, t)| Column::new(n, t)).collect();
        Ok(FrameBuilder { columns, rows: 0 })
    }

    /// Makes a builder from the text of the first two lines of 8.4.
    pub fn from_header_lines(names_line: &str, types_line: &str) -> Result<Self, FrameError> {
        FrameBuilder::new(parse_header_line(names_line, "names")?, parse_header_line(types_line, "types")?)
    }

    /// Gives the number of columns.
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// Gives the number of rows that the builder holds.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Checks one row line of 8.4 and adds it.
    ///
    /// # Errors
    /// The line is not a JSON array, or it has a wrong number of values.
    /// A value does not fit its kind (7.16). A builder that gave an error MUST NOT be used again.
    pub fn push_row(&mut self, line: &str) -> Result<(), FrameError> {
        if !is_json_array(line) {
            return Err(FrameError::new("a row is not a JSON array"));
        }
        let n = self.columns.len();
        let mut count = 0usize;
        for raw in ArrayItems::new(line) {
            let Some(col) = self.columns.get_mut(count) else {
                return Err(FrameError::new(format!("a row has more than {n} values")));
            };
            col.push_raw(raw).map_err(|m| FrameError::new(format!("column {} ({}): {m}", count + 1, col.type_text)))?;
            count += 1;
        }
        if count != n {
            return Err(FrameError::new(format!("a row has {count} values and the header has {n}")));
        }
        self.rows += 1;
        Ok(())
    }

    /// Adds one row of cells that the caller made, with no check of the value.
    ///
    /// A cell is `None` for a NULL, or the text of the value: the digits of a `number` or a `time` column, or the
    /// content of a `text` column. The caller MUST give valid digits, because the JSON output writes them as they
    /// are. The call works for the columns that keep text: the kinds `time`, `number`, `number_text` and `text`.
    ///
    /// # Errors
    /// The row has a wrong number of cells, or a column keeps no text. A builder that gave an error MUST NOT be
    /// used again.
    pub fn push_cells<'a>(&mut self, cells: impl IntoIterator<Item = Option<&'a str>>) -> Result<(), FrameError> {
        let mut cells = cells.into_iter();
        let n = self.columns.len();
        for col in &mut self.columns {
            let Some(cell) = cells.next() else {
                return Err(FrameError::new(format!("a row has fewer values than the {n} of the header")));
            };
            if !matches!(col.data, Data::Text { .. }) {
                return Err(FrameError::new("a column of this kind takes no cell of text"));
            }
            match cell {
                None => col.data.push_null(),
                Some(t) => col.data.push_text(t)?,
            }
        }
        if cells.next().is_some() {
            return Err(FrameError::new(format!("a row has more than {n} values")));
        }
        self.rows += 1;
        Ok(())
    }

    /// Ends the frame.
    pub fn finish(mut self, query_id: String, stats: FrameStats) -> Frame {
        for c in &mut self.columns {
            c.data.shrink();
        }
        Frame { etag: None, query_id, interval_ms: None, columns: self.columns, rows: self.rows, stats, delta: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_string_len_equals_the_length_that_write_json_string_writes() {
        let mut texts: Vec<String> = (0u32..0x80).filter_map(char::from_u32).map(String::from).collect();
        texts.extend(
            ["", "a\"b\\c\nd\re\tf\u{1}g\u{7f}h", "\u{e9}\u{20ac}\u{1f600}", "\u{0}\u{1f}\u{2028}"].map(String::from),
        );
        // A special character at each place of a block of 8 bytes, in texts of 0 to 40 bytes, with a multi-byte text.
        for len in 0..40usize {
            for special in ['"', '\\', '\n', '\u{1f}', '\u{7f}', '\u{e9}'] {
                for at in 0..len.max(1) {
                    let mut t: Vec<char> = vec!['x'; len];
                    if let Some(c) = t.get_mut(at) {
                        *c = special;
                    }
                    texts.push(t.into_iter().collect());
                }
            }
        }
        for t in texts {
            let mut out = String::new();
            write_json_string(&mut out, &t);
            assert_eq!(json_string_len(&t), out.len() as u64, "{t:?}");
        }
    }

    #[test]
    fn head_keeps_the_first_rows_of_a_frame() {
        let mut b = FrameBuilder::new(
            vec!["t".into(), "name".into(), "n".into()],
            vec!["DateTime".into(), "Nullable(String)".into(), "Nullable(Float64)".into()],
        )
        .unwrap();
        b.push_cells([Some("1700000000"), Some("a"), Some("1.5")]).unwrap();
        b.push_cells([Some("1700000060"), None, None]).unwrap();
        b.push_cells([Some("1700000120"), Some("c\"d"), Some("3")]).unwrap();
        let frame = b.finish("q".into(), FrameStats::default());
        assert_eq!(frame.rows, 3);
        let two = frame.head(2);
        assert_eq!(two.rows, 2);
        assert!(two.columns.iter().all(|c| c.len() == 2));
        let mut full = String::new();
        let mut cut = String::new();
        two.write_json(&mut cut);
        frame.write_json(&mut full);
        assert!(cut.contains("\"rows\":2"), "{cut}");
        assert!(cut.contains("[\"a\",null]"), "{cut}");
        assert!(!cut.contains("c\\\"d"), "{cut}");
        assert!(full.contains("c\\\"d"), "{full}");
        // A head past the end is the whole frame, and a head of 0 rows has the columns and no value.
        assert_eq!(frame.head(10).rows, 3);
        let none = frame.head(0);
        assert_eq!((none.rows, none.columns.len()), (0, 3));
        assert!(none.columns.iter().all(|c| c.is_empty()));
    }
}

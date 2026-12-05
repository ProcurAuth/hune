// SPDX-License-Identifier: MIT OR Apache-2.0
//! The key rule and the join of a lookup query (4.25b, 7.94 to 7.97).
//!
//! A panel query can have a lookup. The server runs query A and calls [`extract_keys`] on the frame of A.
//! The call gives the distinct keys of A. The server sends them to the lookup query B. Then the server
//! calls [`join_owned`] with the frame of A, the keys and the frame of B. The result is one frame (7.16).
//! [`join_owned`] drops the frame of B and the keys before the server builds the text of the answer (7.96).
//!
//! The key rule (7.94). A key and a match value each get a canonical key text ([`canonical_key`]). Two
//! values join when their texts are equal byte for byte.
//!
//! | Kind of the cell | Canonical key text |
//! |---|---|
//! | `text` | The text as it is: 1 to 1,024 bytes, no control character. |
//! | `number_text` | The text, when it is an integer: `^-?(0\|[1-9][0-9]*)$`. |
//! | `number` | The integer value, when its absolute value is below 2^53: 2^53 - 1 at most. |
//! | `number` of a 32-bit float type (`Float32`, `BFloat16`, `float4`) | A bad key. |
//! | `number` with `.`, `e` or `E`, of a type that is not `Float64`, `float8` or `double` | A bad key. |
//! | `time`, `bool` | A bad key. |
//! | a null cell | Not a key. |
//!
//! The result (7.95). The frame has the rows and the columns of A, in the order of A. The columns of
//! `fields` come in the order of `fields`, directly after the key column. A `fields` column keeps the
//! name, the type text and the kind of the column of B. A key that B does not have gives null cells.
//!
//! The caps (7.96). [`extract_keys`] stops at the first distinct key above `max_keys`. [`join`] computes
//! the size of the output before it builds any cell. It refuses a size above the cap.
//!
//! A fault never holds a key or a cell value (7.97). The module does no I/O. It reads no clock and no
//! random source. Its cost is linear: one hash set over the keys of A, one pass over the rows of B and
//! one pass over the cells of the output.

use crate::frame::{Column, Frame, FrameStats, FrameValue, Kind, strip_wrappers};
use std::borrow::Cow;
use std::collections::HashMap;

/// The longest key text, in bytes (7.94). It is the cap of a free text (7.7).
pub const MAX_KEY_BYTES: usize = 1024;

/// The largest integer that a `number` key holds: 2^53 - 1 (7.94). The id 2^53 + 1 rounds to the double 2^53 (ties to
/// even), so a double of 2^53 can be the value of two ids.
const MAX_NUMBER_KEY: u64 = (1 << 53) - 1;

/// The count of digits of `MAX_NUMBER_KEY`.
const MAX_NUMBER_DIGITS: usize = 16;

/// The size that a cell adds to the output, on top of the bytes of its JSON text (7.96).
const CELL_OVERHEAD: u64 = 8;

/// The names of the lookup that the join reads (4.25b).
#[derive(Debug, Clone, Copy)]
pub struct LookupSpec<'a> {
    /// The name of the key column in the frame of A.
    pub key: &'a str,
    /// The name of the column of B that holds the key.
    pub match_field: &'a str,
    /// The names of the columns of B that join, in the order of the output.
    pub fields: &'a [String],
    /// `true` for a source of the kind `mongodb` (7.16c): a `fields` name that B lacks is a null column (7.95, check 4).
    pub sparse_b: bool,
}

/// The reason of a `lookup_invalid` error: the closed list of 7.97.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// `key` does not name exactly one column of A (7.95, check 1).
    NoKeyColumn,
    /// A `fields` name is the name of a column of A (7.95, check 2).
    DuplicateColumn,
    /// `match` does not name exactly one column of B (7.95, check 3).
    NoMatchColumn,
    /// A `fields` name is not exactly one column of B, and B is not sparse (7.95, check 4).
    NoColumn,
    /// A key of A or a match value of B breaks the key rule (7.94).
    BadKey,
    /// Two rows of B have the same match value.
    DuplicateMatch,
    /// A row of B has a match value that is null or that is not a key of A.
    UnknownMatch,
}

impl Reason {
    /// Every reason, in the order of the table of 7.97.
    pub const ALL: [Reason; 7] = [
        Reason::NoKeyColumn,
        Reason::DuplicateColumn,
        Reason::NoMatchColumn,
        Reason::NoColumn,
        Reason::BadKey,
        Reason::DuplicateMatch,
        Reason::UnknownMatch,
    ];

    /// Gives the text of the member `reason` of the error (6.8).
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NoKeyColumn => "no_key_column",
            Reason::DuplicateColumn => "duplicate_column",
            Reason::NoMatchColumn => "no_match_column",
            Reason::NoColumn => "no_column",
            Reason::BadKey => "bad_key",
            Reason::DuplicateMatch => "duplicate_match",
            Reason::UnknownMatch => "unknown_match",
        }
    }

    /// Gives the fixed English sentence of the reason, as the table of 7.97 writes it. It never holds a value
    /// of a cell. Only `bad_key` has two sentences: `part` tells if the fault is a key of A ([`Part::Query`])
    /// or a match value of B ([`Part::Lookup`]). For each other reason, `part` has no effect.
    pub fn message(self, part: Part) -> &'static str {
        match (self, part) {
            (Reason::NoKeyColumn, _) => "The key of the lookup is not exactly one column of the query.",
            (Reason::DuplicateColumn, _) => "A field of the lookup has the name of a column of the query.",
            (Reason::NoMatchColumn, _) => "The match of the lookup is not exactly one column of the lookup result.",
            (Reason::NoColumn, _) => "A field of the lookup is not exactly one column of the lookup result.",
            (Reason::BadKey, Part::Query) => {
                "A key of the query is not a text, an integer text or an integer below 2^53."
            }
            (Reason::BadKey, Part::Lookup) => {
                "A match value of the lookup is not a text, an integer text or an integer below 2^53."
            }
            (Reason::DuplicateMatch, _) => "Two rows of the lookup have the same match value.",
            (Reason::UnknownMatch, _) => "A row of the lookup has a match value that is not a key of the query.",
        }
    }
}

/// The frame that holds a fault: A or B.
///
/// It picks the sentence of `bad_key` ([`Reason::message`]) and tells which frame the member `row` counts in.
/// It is not the member `part` of the HTTP error. That member is `lookup` for each fault of this module,
/// because the keys, the join and B all have `part` = `lookup` (7.97). See [`LookupFault::http_part`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Query A: a fault of a key or of a column of A.
    Query,
    /// The lookup B: a fault of a column or of a row of B.
    Lookup,
}

/// The fault of a key extraction or of a join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupFault {
    /// `422 lookup_invalid` (7.97). `row` counts from 1 in the frame of `part`. It is `None` for a fault of a column.
    Invalid {
        /// The frame that holds the fault.
        part: Part,
        /// The reason.
        reason: Reason,
        /// The row, or `None`.
        row: Option<u64>,
    },
    /// `422 query_limit` with `limit` = `lookup_max_keys`: A has more distinct keys than the cap (7.96).
    TooManyKeys {
        /// The cap.
        limit: u64,
    },
    /// `422 query_limit` with `limit` = `max_result_bytes`: the output is above the cap (7.96).
    TooLarge {
        /// The size of the output, as 7.96 counts it. It saturates at `u64::MAX`.
        size: u64,
        /// The cap that applies.
        limit: u64,
    },
}

impl LookupFault {
    /// Gives the member `part` of the HTTP error: `lookup` for each fault of this module (7.96, 7.97).
    pub fn http_part(&self) -> &'static str {
        match self {
            LookupFault::Invalid { .. } | LookupFault::TooManyKeys { .. } | LookupFault::TooLarge { .. } => "lookup",
        }
    }
}

/// The error of a key that breaks the key rule (7.94). It holds no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadKey;

fn invalid(part: Part, reason: Reason, row: Option<u64>) -> LookupFault {
    LookupFault::Invalid { part, reason, row }
}

/// Gives the canonical key text of one cell (7.94).
///
/// A null cell gives `Ok(None)`: it is not a key. A value that the key rule refuses gives `Err(BadKey)`.
/// The function reads the value of the cell, not the type text of the column. The join uses
/// [`canonical_cell_key`], which also applies the rule of the type.
///
/// # Errors
/// The cell is a `time`, a `bool`, a text of more than 1,024 bytes or a text with a control character.
/// A `number_text` is not an integer, or a `number` is not an integer below 2^53 in absolute value.
pub fn canonical_key(kind: Kind, value: FrameValue<'_>) -> Result<Option<Cow<'_, str>>, BadKey> {
    let text = match value {
        FrameValue::Null => return Ok(None),
        FrameValue::Bool(_) => return Err(BadKey),
        FrameValue::Text(t) | FrameValue::Number(t) => t,
    };
    match kind {
        Kind::Text => check_text(text).map(|()| Cow::Borrowed(text)),
        Kind::NumberText => integer_text_key(text).map(Cow::Borrowed),
        Kind::Number => number_key(text),
        // A `time` or a `bool` is never a key. A column of the kind `null` has no value but null.
        Kind::Time | Kind::Bool | Kind::Null => Err(BadKey),
    }
    .map(Some)
}

/// Tells if a column type is a 32-bit float (7.94): `Float32` and `BFloat16` of ClickHouse, `float4` of PostgreSQL.
/// The rule reads the type text after the wrappers `Nullable`, `LowCardinality` and `SimpleAggregateFunction`.
///
/// Above 2^24, the shortest text of a 32-bit float is not its value. Two values can then give one text, and a row of
/// A would get the fields of the user of another row. Thus each value of such a column is a bad key.
fn is_32_bit_float(type_text: &str) -> bool {
    matches!(strip_wrappers(type_text), "Float32" | "BFloat16" | "float4")
}

/// Tells if a column type is a known 64-bit float (7.94): `Float64` of ClickHouse, `float8` of PostgreSQL, and
/// `double` of MongoDB and Kafka. The rule reads the type text after the wrappers of 7.16.
///
/// The list is closed. A type that it does not name, for example a PostgreSQL domain over `real`, which keeps the name
/// of the domain, is not a 64-bit float.
fn is_64_bit_float(type_text: &str) -> bool {
    matches!(strip_wrappers(type_text), "Float64" | "float8" | "double")
}

/// Gives the canonical key text of one cell of a column with the type text `type_text` (7.94).
///
/// A null cell gives `Ok(None)`: it is not a key. A cell that is not null in a column of a 32-bit float type
/// (`Float32`, `BFloat16`, `float4`) gives `Err(BadKey)`. A `number` cell whose text is not a plain integer (it has
/// `.`, `e` or `E`) is a key only in a column of a known 64-bit float type (`Float64`, `float8`, `double`): else
/// `Err(BadKey)`. Each other cell gets the rule of [`canonical_key`], so a 64-bit float keeps the rule of `number`.
///
/// # Errors
/// The cell is a value of a 32-bit float type, a fraction or an exponent of another type than a known 64-bit float,
/// or [`canonical_key`] refuses it.
pub fn canonical_cell_key<'v>(
    type_text: &str,
    kind: Kind,
    value: FrameValue<'v>,
) -> Result<Option<Cow<'v, str>>, BadKey> {
    match value {
        FrameValue::Null => Ok(None),
        _ if is_32_bit_float(type_text) => Err(BadKey),
        FrameValue::Text(t) | FrameValue::Number(t)
            if kind == Kind::Number && !is_plain_integer(t) && !is_64_bit_float(type_text) =>
        {
            Err(BadKey)
        }
        _ => canonical_key(kind, value),
    }
}

/// The text rule: 1 to 1,024 bytes, and no control character U+0000 to U+001F or U+007F.
fn check_text(text: &str) -> Result<(), BadKey> {
    // A byte of a multi-byte character is at least 0x80, so a byte test finds each control character.
    let clean = !text.is_empty() && text.len() <= MAX_KEY_BYTES && !text.bytes().any(|b| b < 0x20 || b == 0x7f);
    if clean { Ok(()) } else { Err(BadKey) }
}

/// Tells if `s` matches `^-?(0|[1-9][0-9]*)$`.
fn is_plain_integer(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s).as_bytes();
    match digits {
        [] => false,
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    }
}

/// The rule of `number_text`: the text is an integer of the form `^-?(0|[1-9][0-9]*)$`, within the byte cap.
fn integer_text_key(text: &str) -> Result<&str, BadKey> {
    if text.len() <= MAX_KEY_BYTES && is_plain_integer(text) { Ok(text) } else { Err(BadKey) }
}

/// The rule of `number`: parse the value, not the text. The result is an integer below 2^53 in absolute value.
///
/// The parse is exact and uses no `f64`. Thus `123.0` and `1e3` give `123` and `1000`, a fraction gives a bad key,
/// and a text such as `9007199254740992.0` gives a bad key because its value is not below 2^53.
fn number_key(text: &str) -> Result<Cow<'_, str>, BadKey> {
    // The fast path: a plain integer of at most 16 digits.
    if is_plain_integer(text) {
        let digits = text.strip_prefix('-').unwrap_or(text);
        if digits.len() > MAX_NUMBER_DIGITS || digits.parse::<u64>().map_err(|_| BadKey)? > MAX_NUMBER_KEY {
            return Err(BadKey);
        }
        return Ok(if text == "-0" { Cow::Borrowed("0") } else { Cow::Borrowed(text) });
    }
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(at) => (&body[..at], Some(&body[at + 1..])),
        None => (body, None),
    };
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((i, f)) => (i, f),
        None => (mantissa, ""),
    };
    let all_digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    let has_dot = mantissa.contains('.');
    if int_part.is_empty() || !all_digits(int_part) || !all_digits(frac_part) || (has_dot && frac_part.is_empty()) {
        return Err(BadKey);
    }
    let mut exp10 = match exponent {
        Some(e) => parse_exponent(e)?,
        None => 0,
    };
    exp10 -= frac_part.len() as i64;
    // The value is `digits` times 10^exp10. Remove the zeros at both ends of `digits`.
    let all: String = int_part.chars().chain(frac_part.chars()).collect();
    let trimmed = all.trim_start_matches('0');
    if trimmed.is_empty() {
        return Ok(Cow::Borrowed("0"));
    }
    let significant = trimmed.trim_end_matches('0');
    exp10 += (trimmed.len() - significant.len()) as i64;
    if exp10 < 0 || significant.len() as i64 + exp10 > MAX_NUMBER_DIGITS as i64 {
        return Err(BadKey);
    }
    let mut canonical = String::with_capacity(significant.len() + exp10 as usize + 1);
    if negative {
        canonical.push('-');
    }
    canonical.push_str(significant);
    canonical.extend(std::iter::repeat_n('0', exp10 as usize));
    let digits = canonical.strip_prefix('-').unwrap_or(&canonical);
    if digits.parse::<u64>().map_err(|_| BadKey)? > MAX_NUMBER_KEY {
        return Err(BadKey);
    }
    Ok(Cow::Owned(canonical))
}

/// Reads the exponent of a number: an optional sign and one or more digits. A huge value saturates.
fn parse_exponent(text: &str) -> Result<i64, BadKey> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BadKey);
    }
    let mut value = 0i64;
    for b in digits.bytes() {
        value = (value * 10 + i64::from(b - b'0')).min(1_000_000);
    }
    Ok(if negative { -value } else { value })
}

/// The distinct keys of A and the key of each row of A (7.94, 7.96).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
    /// The distinct canonical key texts, in the order of their first row.
    texts: Vec<String>,
    /// The index of each text in `texts`.
    index: HashMap<String, u32>,
    /// For each row of A, the index of its key, or `None` for a null key.
    row_key: Vec<Option<u32>>,
}

impl Keys {
    /// Gives the distinct canonical key texts, in the order of their first row in A.
    pub fn texts(&self) -> &[String] {
        &self.texts
    }

    /// Gives the count of distinct keys.
    pub fn len(&self) -> usize {
        self.texts.len()
    }

    /// Tells if A has no key: no row, or only null keys. B does not run then (7.93, 7.95).
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

/// Gives the index of the only column of `frame` that has `name`, or `None` for no column or for two.
fn unique_column(frame: &Frame, name: &str) -> Option<usize> {
    let mut found = None;
    for (i, c) in frame.columns.iter().enumerate() {
        if c.name == name {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

/// Checks the names of A: `key` is one column, and no `fields` name is a column of A. Gives the index of the key column.
fn check_query_names(a: &Frame, spec: &LookupSpec<'_>) -> Result<usize, LookupFault> {
    let key_index = unique_column(a, spec.key).ok_or(invalid(Part::Query, Reason::NoKeyColumn, None))?;
    if spec.fields.iter().any(|f| a.columns.iter().any(|c| c.name == *f)) {
        return Err(invalid(Part::Query, Reason::DuplicateColumn, None));
    }
    Ok(key_index)
}

/// Step 5 of 7.93: reads the key column of A and makes the keys. B has not run.
///
/// - A frame of A with no column (a `mongodb` A with no document, 7.16c) has no key. The function gives no key and
///   makes no other check.
/// - `key` MUST name exactly one column of A: else `no_key_column` (7.95, check 1).
/// - A `fields` name that is a column name of A gives `duplicate_column` (check 2).
/// - A bad key gives `bad_key` with its row, counted from 1. A null cell gives no key for its row.
/// - Duplicate keys are permitted. The distinct keys keep the order of their first row.
/// - The first distinct key above `max_keys` gives [`LookupFault::TooManyKeys`] at once. The function reads no more.
///
/// The cost is O(rows of A) with one hash set. The memory is O(bytes of the distinct keys).
///
/// # Errors
/// A [`LookupFault`], as the list above says.
pub fn extract_keys(a: &Frame, spec: &LookupSpec<'_>, max_keys: usize) -> Result<Keys, LookupFault> {
    if a.columns.is_empty() {
        return Ok(Keys { texts: Vec::new(), index: HashMap::new(), row_key: vec![None; a.rows] });
    }
    let key_index = check_query_names(a, spec)?;
    let column = &a.columns[key_index];
    let cap = max_keys.min(u32::MAX as usize);
    let mut texts: Vec<String> = Vec::new();
    let mut index: HashMap<String, u32> = HashMap::new();
    let mut row_key: Vec<Option<u32>> = Vec::with_capacity(a.rows);
    for row in 0..a.rows {
        let value = column.value(row).unwrap_or(FrameValue::Null);
        let key = canonical_cell_key(&column.type_text, column.kind, value)
            .map_err(|BadKey| invalid(Part::Query, Reason::BadKey, Some(row as u64 + 1)))?;
        let Some(key) = key else {
            row_key.push(None);
            continue;
        };
        if let Some(&known) = index.get(key.as_ref()) {
            row_key.push(Some(known));
            continue;
        }
        if texts.len() >= cap {
            return Err(LookupFault::TooManyKeys { limit: max_keys as u64 });
        }
        let id = texts.len() as u32;
        texts.push(key.to_string());
        index.insert(key.into_owned(), id);
        row_key.push(Some(id));
    }
    Ok(Keys { texts, index, row_key })
}

/// The size of the columns of A in the output (7.96): for each cell, the bytes of its JSON text plus 8.
fn query_columns_size(a: &Frame) -> u64 {
    let rows = a.rows as u64;
    a.columns.iter().fold(0u64, |size, column| {
        size.saturating_add(column.json_bytes()).saturating_add(rows.saturating_mul(CELL_OVERHEAD))
    })
}

/// The size of one `fields` column of null cells (7.96): `null` (4 bytes) plus 8 for each row.
fn null_field_size(rows: u64) -> u64 {
    rows.saturating_mul(4 + CELL_OVERHEAD)
}

/// Step 5 of 7.93, zero keys: the size of the output of [`without_b`] (7.95, 7.96), as [`output_size`] counts it.
/// The function builds no cell. The server compares it with the lower `max_result_bytes` and reserves it before
/// the build.
///
/// A frame of A with no column, or with no column `key`, gets no `fields` column, as in [`without_b`].
pub fn output_size_without_b(a: &Frame, spec: &LookupSpec<'_>) -> u64 {
    let fields = if a.columns.iter().any(|c| c.name == spec.key) { spec.fields.len() as u64 } else { 0 };
    query_columns_size(a).saturating_add(fields.saturating_mul(null_field_size(a.rows as u64)))
}

/// Step 5 of 7.93, zero keys (7.95): A has no key. Gives A with a null column (type text `null`, kind `null`)
/// for each `fields` name, directly after the key column. Call it only after [`extract_keys`] passed, and after the
/// size check of [`output_size_without_b`].
///
/// A frame of A with no column stays as it is (7.95). A frame with columns but no key column also stays as
/// it is: [`extract_keys`] refuses it before this call.
pub fn without_b(a: Frame, spec: &LookupSpec<'_>) -> Frame {
    let Frame { etag, query_id, interval_ms, columns, rows, stats, delta } = a;
    let key_index = columns.iter().position(|c| c.name == spec.key);
    let mut out = Vec::with_capacity(columns.len() + spec.fields.len());
    for (i, column) in columns.into_iter().enumerate() {
        out.push(column);
        if Some(i) == key_index {
            out.extend(spec.fields.iter().map(|f| Column::null_column(f.clone(), rows)));
        }
    }
    Frame { etag, query_id, interval_ms, columns: out, rows, stats, delta }
}

/// The source of one `fields` column of the output.
enum FieldSource<'b> {
    /// A column of B.
    Column(&'b Column),
    /// A name that a sparse B lacks: a null column (7.16c).
    Missing(&'b str),
}

/// The checks and the size of a join, before any cell of the output exists (steps 1 to 3 of [`join`]).
struct Plan<'b> {
    /// The index of the key column of A.
    key_index: usize,
    /// The source of each `fields` column, in the order of `fields`.
    sources: Vec<FieldSource<'b>>,
    /// For each distinct key, the row of B that has it, or `None`.
    b_row_of_key: Vec<Option<usize>>,
    /// The text bytes of each `fields` column: they size the buffer of the column.
    field_bytes: Vec<u64>,
    /// The size of the output, as 7.96 counts it. It saturates at `u64::MAX`.
    size: u64,
}

/// Steps 1 to 3 of [`join`]: the names, the match values and the size. It reads each row of A and each cell of B one
/// time, and it copies no cell.
fn plan<'b>(a: &Frame, keys: &Keys, b: &'b Frame, spec: &LookupSpec<'b>) -> Result<Plan<'b>, LookupFault> {
    let key_index = check_query_names(a, spec)?;
    let no_document = spec.sparse_b && b.columns.is_empty();

    // Step 1: the names of B.
    let match_index = if no_document {
        None
    } else {
        Some(unique_column(b, spec.match_field).ok_or(invalid(Part::Lookup, Reason::NoMatchColumn, None))?)
    };
    let mut sources = Vec::with_capacity(spec.fields.len());
    for name in spec.fields {
        let mut found = b.columns.iter().filter(|c| c.name == *name);
        sources.push(match (found.next(), found.next(), spec.sparse_b) {
            (Some(column), None, _) => FieldSource::Column(column),
            (None, _, true) => FieldSource::Missing(name),
            _ => return Err(invalid(Part::Lookup, Reason::NoColumn, None)),
        });
    }

    // Step 2: the row of B for each key.
    let mut b_row_of_key: Vec<Option<usize>> = vec![None; keys.texts.len()];
    if let Some(m) = match_index {
        let column = &b.columns[m];
        for row in 0..b.rows {
            let number = Some(row as u64 + 1);
            let value = column.value(row).unwrap_or(FrameValue::Null);
            let key = canonical_cell_key(&column.type_text, column.kind, value)
                .map_err(|BadKey| invalid(Part::Lookup, Reason::BadKey, number))?;
            let id = key.and_then(|k| keys.index.get(k.as_ref()).copied()).ok_or(invalid(
                Part::Lookup,
                Reason::UnknownMatch,
                number,
            ))?;
            let slot = &mut b_row_of_key[id as usize];
            if slot.is_some() {
                return Err(invalid(Part::Lookup, Reason::DuplicateMatch, number));
            }
            *slot = Some(row);
        }
    }

    // Step 3: the size, before any cell is built (7.96). A cell counts the bytes of its JSON text plus 8.
    let rows = a.rows as u64;
    let mut size = query_columns_size(a);
    // The count of the rows of A for each key, so each cell of B is read one time and not for each row of A.
    let mut rows_of_key = vec![0u64; keys.texts.len()];
    for id in keys.row_key.iter().take(a.rows).flatten() {
        rows_of_key[*id as usize] += 1;
    }
    let matched: u64 = rows_of_key.iter().zip(&b_row_of_key).filter(|(_, r)| r.is_some()).map(|(n, _)| *n).sum();
    let unmatched = rows.saturating_sub(matched);
    let mut field_bytes = vec![0u64; sources.len()];
    for (source, bytes) in sources.iter().zip(&mut field_bytes) {
        let column = match source {
            FieldSource::Column(column) => column,
            FieldSource::Missing(_) => {
                size = size.saturating_add(null_field_size(rows));
                continue;
            }
        };
        let mut json = unmatched.saturating_mul(4);
        for (n, row) in rows_of_key.iter().zip(&b_row_of_key) {
            if let Some(r) = *row {
                json = json.saturating_add(n.saturating_mul(column.json_cell_len(r)));
                *bytes = bytes.saturating_add(n.saturating_mul(column.cell_len(r) as u64));
            }
        }
        size = size.saturating_add(json).saturating_add(rows.saturating_mul(CELL_OVERHEAD));
    }
    Ok(Plan { key_index, sources, b_row_of_key, field_bytes, size })
}

/// Step 8 of 7.93, before the build: the checks of [`join`] and the size of its output (7.96). The server reserves this
/// size in its memory budget before it calls [`join`]. The function builds no cell, so its memory is O(distinct keys).
///
/// # Errors
/// The [`LookupFault`] of the checks 1 and 2 of [`join`]. It never gives [`LookupFault::TooLarge`].
pub fn output_size(a: &Frame, keys: &Keys, b: &Frame, spec: &LookupSpec<'_>) -> Result<u64, LookupFault> {
    plan(a, keys, b, spec).map(|p| p.size)
}

/// Step 8 of 7.93 (7.95, 7.96): the left join of A and B.
///
/// 1. It checks the names. `match` MUST name exactly one column of B, else `no_match_column`. A B with no column
///    at all and `sparse_b` (a MongoDB result with no document) gives null columns and checks no match.
///    A `fields` name MUST name exactly one column of B, else `no_column`. When `sparse_b` is true, a name that
///    B lacks is a null column. A name that B has two times gives `no_column`.
/// 2. It reads each row of B, from 1. A bad match value gives `bad_key`. A null, or a text that is not a key of
///    `keys`, gives `unknown_match`. A key that B already gave gives `duplicate_match`.
/// 3. It computes the size of the output (7.96): the sum, over each cell, of the byte length of the JSON text of
///    its value plus 8. A text counts its quote marks and its escapes, as `Frame::write_json` writes them. A null
///    cell counts 4 + 8, `true` 4 + 8, `false` 5 + 8, and a number its digits + 8. A size above `max_output_bytes`
///    gives [`LookupFault::TooLarge`]. Nothing is built then. [`output_size`] gives this size with no build.
/// 4. It builds the output. A row of A keeps its place. It gets the cells of the row of B that has its key, or
///    null cells when its key is null or B has no row for it. A keeps `query_id`, `interval_ms`, `etag`,
///    `rows` and `stats`.
///
/// The cost is linear. The function copies no cell of B before the size check passes.
///
/// # Errors
/// A [`LookupFault`], as the list above says. A column that would hold 4 GiB of text also gives `TooLarge`.
pub fn join(
    a: Frame,
    keys: &Keys,
    b: &Frame,
    spec: &LookupSpec<'_>,
    max_output_bytes: u64,
) -> Result<Frame, LookupFault> {
    let Plan { key_index, sources, b_row_of_key, field_bytes, size } = plan(&a, keys, b, spec)?;
    if size > max_output_bytes {
        return Err(LookupFault::TooLarge { size, limit: max_output_bytes });
    }
    let b_row = |a_row: usize| -> Option<usize> {
        keys.row_key.get(a_row).copied().flatten().and_then(|k| b_row_of_key[k as usize])
    };

    // Step 4: the build.
    let too_large = || LookupFault::TooLarge { size, limit: max_output_bytes.min(u64::from(u32::MAX)) };
    let mut fields = Vec::with_capacity(sources.len());
    for (source, bytes) in sources.iter().zip(&field_bytes) {
        fields.push(match source {
            FieldSource::Missing(name) => Column::null_column(*name, a.rows),
            FieldSource::Column(from) => {
                let mut column = from.empty_like(a.rows, usize::try_from(*bytes).unwrap_or(usize::MAX));
                for a_row in 0..a.rows {
                    match b_row(a_row) {
                        Some(r) => column.push_copy(from, r).map_err(|_| too_large())?,
                        None => column.push_null(),
                    }
                }
                column
            }
        });
    }
    let Frame { etag, query_id, interval_ms, columns, rows, stats, delta } = a;
    let mut out = Vec::with_capacity(columns.len() + fields.len());
    let mut fields = Some(fields);
    for (i, column) in columns.into_iter().enumerate() {
        out.push(column);
        if i == key_index {
            out.extend(fields.take().unwrap_or_default());
        }
    }
    Ok(Frame { etag, query_id, interval_ms, columns: out, rows, stats, delta })
}

/// What the answer keeps of the frame of B after the join: the members of the member `lookup` (7.95).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookupSummary {
    /// The query id of B (8.10).
    pub query_id: String,
    /// The count of the rows of B: the keys that matched.
    pub rows: usize,
    /// The stats of B (7.16).
    pub stats: FrameStats,
}

/// Step 8 of 7.93: [`join`], with the keys and the frame of B by value (7.96).
///
/// The function drops the frame of B and the keys before it returns, also after a fault. The frame of B can hold
/// columns that `fields` does not name, so it can be near `max_result_bytes` of S(B). The server then builds the text
/// of the answer with no frame of B in memory: the output and the text fit in the reservation of the lookup.
///
/// # Errors
/// The [`LookupFault`] of [`join`].
pub fn join_owned(
    a: Frame,
    keys: Keys,
    b: Frame,
    spec: &LookupSpec<'_>,
    max_output_bytes: u64,
) -> Result<(Frame, LookupSummary), LookupFault> {
    let out = join(a, &keys, &b, spec, max_output_bytes);
    drop(keys);
    let Frame { query_id, rows, stats, columns, .. } = b;
    drop(columns);
    out.map(|frame| (frame, LookupSummary { query_id, rows, stats }))
}

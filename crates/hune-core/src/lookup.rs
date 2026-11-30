// SPDX-License-Identifier: MIT OR Apache-2.0
//! The key rule and the join of a lookup query (4.25b, 7.92 to 7.96).
//!
//! A panel query can have a lookup. The server runs query A and calls [`extract_keys`] on the frame of A.
//! The call gives the distinct keys of A. The server sends them to the lookup query B. Then the server
//! calls [`join`] with the frame of A and the frame of B. The result is one frame (7.16).
//!
//! The key rule (7.92). A key and a match value each get a canonical key text ([`canonical_key`]). Two
//! values join when their texts are equal byte for byte.
//!
//! | Kind of the cell | Canonical key text |
//! |---|---|
//! | `text` | The text as it is: 1 to 1,024 bytes, no control character. |
//! | `number_text` | The text, when it is an integer: `^-?(0\|[1-9][0-9]*)$`. |
//! | `number` | The integer value, when its absolute value is at most 2^53. |
//! | `time`, `bool` | A bad key. |
//! | a null cell | Not a key. |
//!
//! The result (7.94). The frame has the rows and the columns of A, in the order of A. The columns of
//! `fields` come in the order of `fields`, directly after the key column. A `fields` column keeps the
//! name, the type text and the kind of the column of B. A key that B does not have gives null cells.
//!
//! The caps (7.95). [`extract_keys`] stops at the first distinct key above `max_keys`. [`join`] computes
//! the size of the output before it builds any cell. It refuses a size above the cap.
//!
//! A fault never holds a key or a cell value (7.96). The module does no I/O. It reads no clock and no
//! random source. Its cost is linear: one hash set over the keys of A, one pass over the rows of B and
//! one pass over the cells of the output.

use crate::frame::{Column, Frame, FrameValue, Kind};
use std::borrow::Cow;
use std::collections::HashMap;

/// The longest key text, in bytes (7.92). It is the cap of a free text (7.7).
pub const MAX_KEY_BYTES: usize = 1024;

/// The largest integer that a `number` key holds: 2^53 (7.92).
const MAX_NUMBER_KEY: u64 = 1 << 53;

/// The count of digits of `MAX_NUMBER_KEY`.
const MAX_NUMBER_DIGITS: usize = 16;

/// The size that a cell adds to the output, on top of its text (7.95).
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
    /// `true` for a source of the kind `mongodb` (7.16c): a `fields` name that B lacks is a null column.
    pub sparse_b: bool,
}

/// The reason of a `lookup_invalid` error: the closed list of 7.97.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// `key` does not name exactly one column of A.
    NoKeyColumn,
    /// `match` does not name exactly one column of B.
    NoMatchColumn,
    /// A `fields` name is not exactly one column of B, and B is not sparse.
    NoColumn,
    /// A `fields` name is equal to the name of a column of A, or B has the name two times.
    DuplicateColumn,
    /// A key or a match value breaks the key rule (7.92).
    BadKey,
    /// Two rows of B have the same match value.
    DuplicateMatch,
    /// A row of B has a match value that is null or that is not a key of A.
    UnknownMatch,
}

impl Reason {
    /// Every reason, in the order of 7.97.
    pub const ALL: [Reason; 7] = [
        Reason::NoKeyColumn,
        Reason::NoMatchColumn,
        Reason::NoColumn,
        Reason::DuplicateColumn,
        Reason::BadKey,
        Reason::DuplicateMatch,
        Reason::UnknownMatch,
    ];

    /// Gives the text of the member `reason` of the error (6.8).
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NoKeyColumn => "no_key_column",
            Reason::NoMatchColumn => "no_match_column",
            Reason::NoColumn => "no_column",
            Reason::DuplicateColumn => "duplicate_column",
            Reason::BadKey => "bad_key",
            Reason::DuplicateMatch => "duplicate_match",
            Reason::UnknownMatch => "unknown_match",
        }
    }

    /// Gives the fixed English sentence of the reason. It never holds a value of a cell.
    pub fn message(self) -> &'static str {
        match self {
            Reason::NoKeyColumn => "The key does not name exactly one column of the query.",
            Reason::NoMatchColumn => "The match does not name exactly one column of the lookup.",
            Reason::NoColumn => "A name of fields is not exactly one column of the lookup.",
            Reason::DuplicateColumn => "A name of fields is the name of a column of the query or of two columns.",
            Reason::BadKey => "A key or a match value is not an integer or a text that the key rule accepts.",
            Reason::DuplicateMatch => "Two rows of the lookup have the same match value.",
            Reason::UnknownMatch => "A row of the lookup has a match value that is null or is not a key of the query.",
        }
    }
}

/// The part of the request that holds a fault (7.97).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Query A.
    Query,
    /// The lookup B, the keys or the join.
    Lookup,
}

impl Part {
    /// Gives the text of the member `part` of the error (6.8).
    pub fn as_str(self) -> &'static str {
        match self {
            Part::Query => "query",
            Part::Lookup => "lookup",
        }
    }
}

/// The fault of a key extraction or of a join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupFault {
    /// `422 lookup_invalid`. `row` counts from 1 in the frame of `part`. It is `None` for a fault of a column.
    Invalid {
        /// The frame that holds the fault.
        part: Part,
        /// The reason.
        reason: Reason,
        /// The row, or `None`.
        row: Option<u64>,
    },
    /// `422 query_limit` with `limit` = `lookup_max_keys`: A has more distinct keys than the cap (7.95).
    TooManyKeys {
        /// The cap.
        limit: u64,
    },
    /// `422 query_limit` with `limit` = `max_result_bytes`: the output is above the cap (7.95).
    TooLarge {
        /// The size of the output, as 7.95 counts it. It saturates at `u64::MAX`.
        size: u64,
        /// The cap that applies.
        limit: u64,
    },
}

/// The error of a key that breaks the key rule (7.92). It holds no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadKey;

fn invalid(part: Part, reason: Reason, row: Option<u64>) -> LookupFault {
    LookupFault::Invalid { part, reason, row }
}

/// Gives the canonical key text of one cell (7.92).
///
/// A null cell gives `Ok(None)`: it is not a key. A value that the key rule refuses gives `Err(BadKey)`.
/// The function reads the value of the cell, not the type text of the column.
///
/// # Errors
/// The cell is a `time`, a `bool`, a text of more than 1,024 bytes or a text with a control character.
/// A `number_text` is not an integer, or a `number` is not an integer of at most 2^53 in absolute value.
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

/// The rule of `number`: parse the value, not the text. The result is an integer of at most 2^53 in absolute value.
///
/// The parse is exact and uses no `f64`. Thus `123.0` and `1e3` give `123` and `1000`, a fraction gives a bad key,
/// and a text such as `9007199254740993.0` gives a bad key because its value is above 2^53.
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

/// The distinct keys of A and the key of each row of A (7.92, 7.95).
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

    /// Tells if A has no key: no row, or only null keys. B does not run then (7.93).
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

/// Step 1 of 7.93: reads the key column of A and makes the keys. B has not run.
///
/// - `key` MUST name exactly one column of A: else `no_key_column`.
/// - A `fields` name that is a column name of A gives `duplicate_column`.
/// - A bad key gives `bad_key` with its row, counted from 1. A null cell gives no key for its row.
/// - Duplicate keys are permitted. The distinct keys keep the order of their first row.
/// - The first distinct key above `max_keys` gives [`LookupFault::TooManyKeys`] at once. The function reads no more.
///
/// The cost is O(rows of A) with one hash set. The memory is O(bytes of the distinct keys).
///
/// # Errors
/// A [`LookupFault`], as the list above says.
pub fn extract_keys(a: &Frame, spec: &LookupSpec<'_>, max_keys: usize) -> Result<Keys, LookupFault> {
    let key_index = check_query_names(a, spec)?;
    let column = &a.columns[key_index];
    let cap = max_keys.min(u32::MAX as usize);
    let mut texts: Vec<String> = Vec::new();
    let mut index: HashMap<String, u32> = HashMap::new();
    let mut row_key: Vec<Option<u32>> = Vec::with_capacity(a.rows);
    for row in 0..a.rows {
        let value = column.value(row).unwrap_or(FrameValue::Null);
        let key = canonical_key(column.kind, value)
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

/// Makes a null column of the type text `null` for each `fields` name and puts them after the key column of `a`.
fn with_null_fields(a: Frame, spec: &LookupSpec<'_>) -> Frame {
    let Frame { etag, query_id, interval_ms, columns, rows, stats } = a;
    let key_index = columns.iter().position(|c| c.name == spec.key);
    let mut out = Vec::with_capacity(columns.len() + spec.fields.len());
    for (i, column) in columns.into_iter().enumerate() {
        out.push(column);
        if Some(i) == key_index {
            out.extend(spec.fields.iter().map(|f| Column::null_column(f.clone(), rows)));
        }
    }
    if key_index.is_none() {
        out.extend(spec.fields.iter().map(|f| Column::null_column(f.clone(), rows)));
    }
    Frame { etag, query_id, interval_ms, columns: out, rows, stats }
}

/// Step 2a of 7.93, 7.94: A has no key. Gives A with a null column (type text `null`, kind `null`) for each
/// `fields` name, directly after the key column. Call it only after [`extract_keys`] passed.
pub fn without_b(a: Frame, spec: &LookupSpec<'_>) -> Frame {
    with_null_fields(a, spec)
}

/// The source of one `fields` column of the output.
enum FieldSource<'b> {
    /// A column of B.
    Column(&'b Column),
    /// A name that a sparse B lacks: a null column (7.16c).
    Missing(&'b str),
}

/// Step 2b of 7.93, 7.94: the left join of A and B.
///
/// 1. It checks the names. `match` MUST name exactly one column of B, else `no_match_column`. A B with no column
///    at all and `sparse_b` (a MongoDB result with no document) gives null columns and checks no match.
///    A `fields` name MUST name exactly one column of B, else `no_column`. When `sparse_b` is true, a name that
///    B lacks is a null column. A name that B has two times gives `no_column`.
/// 2. It reads each row of B, from 1. A bad match value gives `bad_key`. A null, or a text that is not a key of
///    `keys`, gives `unknown_match`. A key that B already gave gives `duplicate_match`.
/// 3. It computes the size of the output: the sum, over each cell, of the byte length of its text plus 8. A null
///    cell counts 8. A size above `max_output_bytes` gives [`LookupFault::TooLarge`]. Nothing is built then.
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
    let key_index = check_query_names(&a, spec)?;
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
            let key =
                canonical_key(column.kind, value).map_err(|BadKey| invalid(Part::Lookup, Reason::BadKey, number))?;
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
    let b_row = |a_row: usize| -> Option<usize> {
        keys.row_key.get(a_row).copied().flatten().and_then(|k| b_row_of_key[k as usize])
    };

    // Step 3: the size, before any cell is built.
    let rows = a.rows as u64;
    let mut size: u64 = 0;
    for column in &a.columns {
        size = size.saturating_add(column.text_bytes()).saturating_add(rows.saturating_mul(CELL_OVERHEAD));
    }
    let mut field_bytes = vec![0u64; sources.len()];
    for (source, bytes) in sources.iter().zip(&mut field_bytes) {
        if let FieldSource::Column(column) = source {
            for a_row in 0..a.rows {
                if let Some(r) = b_row(a_row) {
                    *bytes = bytes.saturating_add(column.cell_len(r) as u64);
                }
            }
        }
        size = size.saturating_add(*bytes).saturating_add(rows.saturating_mul(CELL_OVERHEAD));
    }
    if size > max_output_bytes {
        return Err(LookupFault::TooLarge { size, limit: max_output_bytes });
    }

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
    let Frame { etag, query_id, interval_ms, columns, rows, stats } = a;
    let mut out = Vec::with_capacity(columns.len() + fields.len());
    let mut fields = Some(fields);
    for (i, column) in columns.into_iter().enumerate() {
        out.push(column);
        if i == key_index {
            out.extend(fields.take().unwrap_or_default());
        }
    }
    Ok(Frame { etag, query_id, interval_ms, columns: out, rows, stats })
}

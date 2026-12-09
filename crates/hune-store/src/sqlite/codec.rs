// SPDX-License-Identifier: MIT OR Apache-2.0
//! The form of the values in the state file, and the decoding of the rows that the two sides read.
//!
//! A time is an integer: microseconds since 1970-01-01T00:00:00Z. A `UtcMillis` has the millisecond, so the write
//! multiplies by 1,000 and the read rounds down. A retention cut-off is a `SystemTime` and keeps its microsecond. An
//! id is the lower-case text of 36 characters. A boolean is the integer 0 or 1. A list of text for an `IN` filter is
//! a JSON array that `json_each` reads, so each statement has a fixed text and a fixed count of parameters.

use std::time::{SystemTime, UNIX_EPOCH};

use hune_core::alert::Severity;
use hune_core::alert::state::{Incident, IncidentKind, Leave, LeaveReason, Member, OutboxRow, Pair, RowId};
use hune_core::alert::state::{RowKind, RowStatus, RunFailure, SeriesRow, SeriesState, Word};
use hune_core::document::TextEnum;
use hune_core::etag::Etag;
use hune_core::time::UtcMillis;
use rusqlite::types::FromSql;
use rusqlite::{Connection, Row};

use super::error::Fail;
use crate::state::types::{id_text, parse_id};

/// A time of the state file from a `UtcMillis`.
pub(super) fn us(t: UtcMillis) -> i64 {
    t.as_millis().saturating_mul(1000)
}

/// A `UtcMillis` from a time of the state file.
pub(super) fn from_us(v: i64) -> UtcMillis {
    UtcMillis::from_millis(v.div_euclid(1000))
}

/// A time of the state file from a `SystemTime`, with the microsecond.
pub(super) fn system_us(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_micros()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_micros()).unwrap_or(i64::MAX),
    }
}

/// The text of a list for a `json_each` filter.
pub(super) fn json_list<S: AsRef<str>>(items: &[S]) -> String {
    let list: Vec<&str> = items.iter().map(AsRef::as_ref).collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
}

/// The text of the id of a row.
pub(super) fn id_of(id: RowId) -> String {
    id_text(id)
}

/// A column of a row, or a decode failure that names the column.
pub(super) fn get<T: FromSql>(row: &Row<'_>, i: usize) -> Result<T, Fail> {
    row.get(i).map_err(|e| Fail::Decode(format!("column {i}: {e}")))
}

pub(super) fn time(row: &Row<'_>, i: usize) -> Result<UtcMillis, Fail> {
    Ok(from_us(get(row, i)?))
}

pub(super) fn opt_time(row: &Row<'_>, i: usize) -> Result<Option<UtcMillis>, Fail> {
    Ok(get::<Option<i64>>(row, i)?.map(from_us))
}

/// A count in the range of `u32`.
pub(super) fn uint(row: &Row<'_>, i: usize) -> Result<u32, Fail> {
    let n: i64 = get(row, i)?;
    u32::try_from(n).map_err(|_| Fail::Decode(format!("column {i}: out of range")))
}

/// A small count in the range of `u8`.
pub(super) fn small(row: &Row<'_>, i: usize) -> Result<u8, Fail> {
    let n: i64 = get(row, i)?;
    u8::try_from(n).map_err(|_| Fail::Decode(format!("column {i}: out of range")))
}

pub(super) fn flag(row: &Row<'_>, i: usize) -> Result<bool, Fail> {
    Ok(get::<i64>(row, i)? != 0)
}

pub(super) fn text_enum<T: TextEnum>(row: &Row<'_>, i: usize) -> Result<T, Fail> {
    let s: String = get(row, i)?;
    T::parse(&s).ok_or_else(|| Fail::Decode(format!("column {i}: the value is not in the list")))
}

pub(super) fn opt_enum<T: TextEnum>(row: &Row<'_>, i: usize) -> Result<Option<T>, Fail> {
    let s: Option<String> = get(row, i)?;
    s.map(|s| T::parse(&s).ok_or_else(|| Fail::Decode(format!("column {i}: the value is not in the list")))).transpose()
}

pub(super) fn etag(s: &str) -> Result<Etag, Fail> {
    Etag::parse_hex(s).map_err(|_| Fail::Decode("an etag is not 64 hex characters".to_owned()))
}

pub(super) fn row_id(row: &Row<'_>, i: usize) -> Result<RowId, Fail> {
    let s: String = get(row, i)?;
    parse_id(&s).ok_or_else(|| Fail::Decode(format!("column {i}: not a UUID")))
}

/// The columns of a failure of a run: the code, the reference and the reason.
pub(super) fn failure_columns(f: Option<&RunFailure>) -> (Option<&str>, Option<&str>, Option<&str>) {
    match f {
        Some(f) => (Some(f.code.as_str()), f.fault_ref.as_deref(), Some(f.reason.as_str())),
        None => (None, None, None),
    }
}

pub(super) fn failure_of(row: &Row<'_>, code: usize) -> Result<Option<RunFailure>, Fail> {
    let c: Option<String> = get(row, code)?;
    let r: Option<String> = get(row, code + 1)?;
    let reason: Option<String> = get(row, code + 2)?;
    Ok(match (c, reason) {
        (Some(code), Some(reason)) => Some(RunFailure { code, fault_ref: r, reason }),
        _ => None,
    })
}

pub(super) fn series_row(row: &Row<'_>) -> Result<SeriesRow, Fail> {
    Ok(SeriesRow {
        kind: text_enum::<IncidentKind>(row, 0)?,
        key: get(row, 1)?,
        state: text_enum::<SeriesState>(row, 2)?,
        level: text_enum::<Severity>(row, 3)?,
        breach_since: time(row, 4)?,
        clear_since: opt_time(row, 5)?,
        last_value: get(row, 6)?,
        failure: failure_of(row, 7)?,
    })
}

pub(super) fn incident_row(row: &Row<'_>) -> Result<Incident, Fail> {
    Ok(Incident {
        id: row_id(row, 0)?,
        kind: text_enum::<IncidentKind>(row, 1)?,
        level: text_enum::<Severity>(row, 2)?,
        opened_at: time(row, 3)?,
        closed_at: None,
    })
}

pub(super) fn closed_incident_row(row: &Row<'_>) -> Result<Incident, Fail> {
    Ok(Incident { closed_at: opt_time(row, 4)?, ..incident_row(row)? })
}

pub(super) fn member_row(row: &Row<'_>) -> Result<Member, Fail> {
    let left = match (opt_time(row, 8)?, opt_enum::<LeaveReason>(row, 9)?) {
        (Some(at), Some(reason)) => Some(Leave { at, reason }),
        _ => None,
    };
    Ok(Member {
        incident: row_id(row, 0)?,
        key: get(row, 1)?,
        level: text_enum::<Severity>(row, 2)?,
        last_value: get(row, 3)?,
        failure: failure_of(row, 4)?,
        joined_at: time(row, 7)?,
        left,
    })
}

pub(super) fn pair_row(row: &Row<'_>) -> Result<Pair, Fail> {
    Ok(Pair {
        incident: row_id(row, 0)?,
        channel: get(row, 1)?,
        step: small(row, 2)?,
        created_at: time(row, 3)?,
        repeat_from: opt_time(row, 4)?,
        next_seq: uint(row, 5)?,
        dest: get(row, 6)?,
        dest_label: get(row, 7)?,
    })
}

pub(super) fn outbox_row(row: &Row<'_>) -> Result<OutboxRow, Fail> {
    Ok(OutboxRow {
        id: row_id(row, 0)?,
        incident: row_id(row, 1)?,
        channel: get(row, 2)?,
        seq: uint(row, 3)?,
        kind: text_enum::<RowKind>(row, 4)?,
        step: small(row, 5)?,
        level: text_enum::<Severity>(row, 6)?,
        word: opt_enum::<Word>(row, 7)?,
        status: text_enum::<RowStatus>(row, 8)?,
        created_at: time(row, 9)?,
        due_at: time(row, 10)?,
        attempts: small(row, 11)?,
        first_attempt_at: opt_time(row, 12)?,
        last_attempt_at: opt_time(row, 13)?,
        final_failure: flag(row, 14)?,
        detail: get(row, 15)?,
        finished_at: opt_time(row, 16)?,
        dest: named(row, "dest")?,
    })
}

/// A column of a row by its name. The queries of the outbox put `dest` after their other columns.
fn named<T: FromSql>(row: &Row<'_>, name: &str) -> Result<T, Fail> {
    row.get(name).map_err(|e| Fail::Decode(format!("column {name}: {e}")))
}

/// Runs a query and decodes each row with `f`.
pub(super) fn query_all<T>(
    c: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    mut f: impl FnMut(&Row<'_>) -> Result<T, Fail>,
) -> Result<Vec<T>, Fail> {
    let mut stmt = c.prepare_cached(sql)?;
    let mut rows = stmt.query(params)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(f(row)?);
    }
    Ok(out)
}

/// Runs a statement and gives the count of the rows that it changed.
pub(super) fn execute(c: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Result<usize, Fail> {
    Ok(c.prepare_cached(sql)?.execute(params)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_keeps_the_millisecond_and_rounds_a_microsecond_down() {
        let t = UtcMillis::from_millis(1_796_126_700_123);
        assert_eq!(us(t), 1_796_126_700_123_000);
        assert_eq!(from_us(us(t)), t);
        assert_eq!(from_us(1_796_126_700_123_999), t);
        assert_eq!(from_us(-1), UtcMillis::from_millis(-1));
        assert_eq!(system_us(UNIX_EPOCH + std::time::Duration::from_micros(1_500_007)), 1_500_007);
    }

    #[test]
    fn a_list_is_a_json_array_of_text() {
        assert_eq!(json_list::<&str>(&[]), "[]");
        assert_eq!(json_list(&["a", "b\"c"]), r#"["a","b\"c"]"#);
    }
}

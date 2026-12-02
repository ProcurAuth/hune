// SPDX-License-Identifier: MIT OR Apache-2.0
//! The range of an alert query (23.5): `to_ms` is the start time `t` of the run, and `from_ms` comes from `time_from`
//! and `time_shift`, with the date math of 9.9 in UTC.
//!
//! - `-<count><unit>` subtracts. `s`, `m`, `h`, `d` and `w` are fixed lengths. `M` and `y` are calendar months and
//!   years: a day that the target month does not have becomes the last day of that month.
//! - `/<unit>` goes to the start of the unit in UTC. A week starts on Monday at 00:00.
//! - `time_shift` moves both ends back with the rule of the subtraction, after `time_from`.
//!
//! The caller gives `t`: this module reads no clock. The arithmetic uses `i128`, so no count of 4.4 can overflow.

use super::RunCode;
use crate::document::{Offset, TimeText, TimeUnit, parse_time_from, parse_time_shift};
use crate::sql::{MAX_TIME_MS, TimeRange, check_time_range};
use crate::time::{civil_from_days, days_from_civil, days_in_month};

const SECOND: i128 = 1_000;
const MINUTE: i128 = 60 * SECOND;
const HOUR: i128 = 60 * MINUTE;
const DAY: i128 = 24 * HOUR;
const WEEK: i128 = 7 * DAY;

/// The civil date and the milliseconds in the day of a time. `None` for a time whose day is outside `i64`.
fn split(ms: i128) -> Option<((i64, i64, i64), i128)> {
    let days = i64::try_from(ms.div_euclid(DAY)).ok()?;
    Some((civil_from_days(days), ms.rem_euclid(DAY)))
}

/// The time of a civil date and the milliseconds in the day.
fn join(y: i64, m: i64, d: i64, in_day: i128) -> i128 {
    i128::from(days_from_civil(y, m, d)) * DAY + in_day
}

/// Moves a time by a count of calendar months. A day that the target month does not have becomes its last day.
fn add_months(ms: i128, months: i128) -> Option<i128> {
    let ((y, m, d), in_day) = split(ms)?;
    let total = i128::from(y) * 12 + i128::from(m - 1) + months;
    let year = i64::try_from(total.div_euclid(12)).ok()?;
    let month = i64::try_from(total.rem_euclid(12)).ok()? + 1;
    Some(join(year, month, d.min(days_in_month(year, month)), in_day))
}

/// `t - <count><unit>` (23.5, step 2).
fn subtract(ms: i128, offset: Offset) -> Option<i128> {
    let n = i128::from(offset.count);
    match offset.unit {
        TimeUnit::Second => Some(ms - n * SECOND),
        TimeUnit::Minute => Some(ms - n * MINUTE),
        TimeUnit::Hour => Some(ms - n * HOUR),
        TimeUnit::Day => Some(ms - n * DAY),
        TimeUnit::Week => Some(ms - n * WEEK),
        TimeUnit::Month => add_months(ms, -n),
        TimeUnit::Year => add_months(ms, -12 * n),
    }
}

/// The start of the unit that holds a time, in UTC (23.5, step 2).
fn round_down(ms: i128, unit: TimeUnit) -> Option<i128> {
    let floor = |len: i128| ms - ms.rem_euclid(len);
    Some(match unit {
        TimeUnit::Second => floor(SECOND),
        TimeUnit::Minute => floor(MINUTE),
        TimeUnit::Hour => floor(HOUR),
        TimeUnit::Day => floor(DAY),
        // 1970-01-01 is a Thursday: 3 days after a Monday.
        TimeUnit::Week => {
            let days = ms.div_euclid(DAY);
            (days - (days + 3).rem_euclid(7)) * DAY
        }
        TimeUnit::Month => {
            let ((y, m, _), _) = split(ms)?;
            join(y, m, 1, 0)
        }
        TimeUnit::Year => {
            let ((y, _, _), _) = split(ms)?;
            join(y, 1, 1, 0)
        }
    })
}

/// Resolves a relative time text with `now` equal to `t`.
fn resolve(t: i128, text: TimeText) -> Option<i128> {
    match text {
        TimeText::Relative { offset, round } => {
            let shifted = match offset {
                Some(o) => subtract(t, o)?,
                None => t,
            };
            match round {
                Some(unit) => round_down(shifted, unit),
                None => Some(shifted),
            }
        }
        TimeText::Absolute(ms) => Some(i128::from(ms)),
    }
}

/// The range of an alert query from the start time `t` of the run, in epoch milliseconds (23.5).
///
/// `time_from` and `time_shift` are the members of the query (23.3). The steps 1 to 5 of 23.5 apply: when the two
/// ends are equal, `to_ms` is `from_ms` plus 1.
///
/// # Errors
/// `invalid_time_range` when an end is outside 0 to 4294967295999, or when `from_ms` is after `to_ms` (7.3). Hune
/// then sends nothing to the source. `internal_error` for a text that the checks at save refuse: a valid alert
/// never gives it.
pub fn query_range(t: i64, time_from: &str, time_shift: Option<&str>) -> Result<TimeRange, RunCode> {
    let from_text = parse_time_from(time_from).ok_or(RunCode::InternalError)?;
    let shift = match time_shift {
        Some(text) => Some(parse_time_shift(text).ok_or(RunCode::InternalError)?),
        None => None,
    };
    let t = i128::from(t);
    // Steps 1 to 3. A time whose day is outside the range of the calendar functions is out of range (step 5).
    let ends = (|| {
        let from = resolve(t, from_text)?;
        match shift {
            Some(s) => Some((subtract(from, s)?, subtract(t, s)?)),
            None => Some((from, t)),
        }
    })();
    let (from, mut to) = ends.ok_or(RunCode::InvalidTimeRange)?;
    // Step 4.
    if from == to {
        to = from + 1;
    }
    // Step 5, and the order of the two ends of 7.3.
    let bound = 0..=i128::from(MAX_TIME_MS);
    if !bound.contains(&from) || !bound.contains(&to) {
        return Err(RunCode::InvalidTimeRange);
    }
    let from = i64::try_from(from).map_err(|_| RunCode::InvalidTimeRange)?;
    let to = i64::try_from(to).map_err(|_| RunCode::InvalidTimeRange)?;
    check_time_range(from, to).map_err(|_| RunCode::InvalidTimeRange)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(t: i64, from: &str, shift: Option<&str>) -> (i64, i64) {
        let r = query_range(t, from, shift).unwrap_or_else(|e| panic!("{from}: {e}"));
        (r.from_ms(), r.to_ms())
    }

    #[test]
    fn the_table_of_23_5() {
        let t = 1_796_206_650_000; // 2026-12-02T10:17:30.000Z, a Wednesday
        assert_eq!(range(t, "now-10m", None), (1_796_206_050_000, t));
        assert_eq!(range(t, "now-1h", Some("1d")), (1_796_116_650_000, 1_796_120_250_000));
        assert_eq!(range(t, "now/d", None), (1_796_169_600_000, t));
        assert_eq!(range(t, "now-1d/d", None), (1_796_083_200_000, t));
        assert_eq!(range(t, "now/w", None), (1_795_996_800_000, t));
        assert_eq!(range(1_806_480_000_000, "now-1M", None), (1_803_801_600_000, 1_806_480_000_000));
        assert_eq!(range(1_796_169_600_000, "now/d", None), (1_796_169_600_000, 1_796_169_600_001));
    }

    #[test]
    fn the_example_of_24_2() {
        assert_eq!(range(1_796_126_700_000, "now-5m", None), (1_796_126_400_000, 1_796_126_700_000));
    }

    #[test]
    fn calendar_units_and_the_last_day_of_a_month() {
        // 2024-02-29T12:00:00Z minus 1y is 2023-02-28T12:00:00Z.
        let leap = 1_709_208_000_000;
        assert_eq!(range(leap, "now-1y", None).0, 1_677_585_600_000);
        // 2026-12-02T10:17:30Z: /M is 2026-12-01T00:00:00Z, /y is 2026-01-01T00:00:00Z, /h, /m, /s.
        let t = 1_796_206_650_000;
        assert_eq!(range(t, "now/M", None).0, 1_796_083_200_000);
        assert_eq!(range(t, "now/y", None).0, 1_767_225_600_000);
        assert_eq!(range(t, "now/h", None).0, 1_796_205_600_000);
        assert_eq!(range(t, "now-1s/m", None).0, 1_796_206_620_000);
        assert_eq!(range(t + 999, "now/s", None).0, t);
        // 1970-01-05 is the first Monday after the epoch.
        assert_eq!(range(5 * 86_400_000 + 1, "now/w", None).0, 4 * 86_400_000);
    }

    #[test]
    fn an_end_out_of_range_is_invalid_time_range() {
        assert_eq!(query_range(1_000, "now-1h", None), Err(RunCode::InvalidTimeRange));
        assert_eq!(query_range(1_796_206_650_000, "now-999999999y", None), Err(RunCode::InvalidTimeRange));
        assert_eq!(query_range(1_796_206_650_000, "now-1h", Some("999999999w")), Err(RunCode::InvalidTimeRange));
        let max = 4_294_967_295_999;
        assert_eq!(range(max, "now-1s", None), (max - 1_000, max));
        assert_eq!(range(max - 999, "now/s", None), (max - 999, max - 998));
        assert_eq!(query_range(max + 1, "now-1s", None), Err(RunCode::InvalidTimeRange));
        assert_eq!(query_range(-1, "now/s", None), Err(RunCode::InvalidTimeRange));
    }

    #[test]
    fn a_shift_by_months_can_put_from_after_to() {
        // t = 2027-03-31T08:00:00Z. now-20h is 2027-03-30T12:00:00Z. A shift of 1M gives 2027-02-28T12:00:00Z for
        // from_ms and 2027-02-28T08:00:00Z for to_ms: from_ms is after to_ms, which 7.3 refuses.
        let t = 1_806_480_000_000;
        assert_eq!(query_range(t, "now-20h", Some("1M")), Err(RunCode::InvalidTimeRange));
        assert_eq!(range(t, "now-1d", Some("1M")), (1_803_801_600_000, 1_803_801_600_001));
    }

    #[test]
    fn a_text_that_the_save_refuses_is_internal() {
        assert_eq!(query_range(0, "now", None), Err(RunCode::InternalError));
        assert_eq!(query_range(0, "now-1h", Some("-1d")), Err(RunCode::InternalError));
    }
}

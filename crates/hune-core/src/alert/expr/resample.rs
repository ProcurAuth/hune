// SPDX-License-Identifier: MIT OR Apache-2.0
//! Resample (23.18): the points of each item of a `series` ref, grouped in windows of a fixed length.
//!
//! The window `k` holds the times from `k × w` to `(k + 1) × w`, the first included (S1). The window of a point is
//! `k = floor(floor(time) / w)`, in whole milliseconds (S2). Each window that holds a sample gives one point at the
//! start of the window, with the function of 23.14 in the mode `strict` (S3). A window with no sample gives no point
//! (S4). The points of an item are in time order, so one pass over the points is enough (S6).

use super::reduce::reduce_values;
use crate::alert::document::{ReduceFunction, ReduceMode};
use crate::alert::frame::{Point, SeriesItem};

/// The window of a time (S2): `floor(floor(time) / w)`, with a division that rounds to negative infinity.
///
/// The computation is exact for each time of a frame. The conversion to `i128` saturates for a time outside its
/// range, which is far beyond the dates of a frame (9.12).
fn window_of(time_ms: f64, window_ms: u64) -> i128 {
    // `as` from f64 to i128 rounds toward zero and saturates: the value is already a whole number.
    let whole = time_ms.floor() as i128;
    whole.div_euclid(i128::from(window_ms.max(1)))
}

/// The start of the window `k` in epoch milliseconds: `k × w`, as the nearest double.
fn window_start(k: i128, window_ms: u64) -> f64 {
    k.saturating_mul(i128::from(window_ms.max(1))) as f64
}

/// Resamples the points of one item (S1 to S5). `window_ms` is the window `w` in milliseconds: 1s to 1d (23.18).
pub fn resample_points(points: &[Point], window_ms: u64, function: ReduceFunction) -> Vec<Point> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < points.len() {
        let k = window_of(points[start].time_ms, window_ms);
        let mut end = start + 1;
        while end < points.len() && window_of(points[end].time_ms, window_ms) == k {
            end += 1;
        }
        let values = points[start..end].iter().map(|p| p.value);
        // A window with one sample or more has a value: Reduce gives `null` only with no sample (R5).
        if let Some(value) = reduce_values(values, function, ReduceMode::Strict) {
            out.push(Point { time_ms: window_start(k, window_ms), value });
        }
        start = end;
    }
    out
}

/// The number of points that [`resample_points`] gives for one item: the windows that hold a sample. The run budget
/// of 23.23 reads it before the build.
pub fn window_count(points: &[Point], window_ms: u64) -> usize {
    let mut n = 0;
    let mut last = None;
    for p in points {
        let k = window_of(p.time_ms, window_ms);
        if last != Some(k) {
            n += 1;
            last = Some(k);
        }
    }
    n
}

/// Resamples each item of a `series` ref (S5): the output item has the label set of the input item, and the items
/// keep the order of the input.
pub fn resample_ref(items: &[SeriesItem], window_ms: u64, function: ReduceFunction) -> Vec<SeriesItem> {
    items
        .iter()
        .map(|item| SeriesItem {
            labels: item.labels.clone(),
            points: resample_points(&item.points, window_ms, function),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(list: &[(f64, f64)]) -> Vec<Point> {
        list.iter().map(|&(time_ms, value)| Point { time_ms, value }).collect()
    }

    #[test]
    fn the_example_of_23_18() {
        // window = 1m, function = mean: 1@0, 3@30, 5@60, 7@200 gives 2@0, 5@60, 7@180.
        let input = pts(&[(0.0, 1.0), (30_000.0, 3.0), (60_000.0, 5.0), (200_000.0, 7.0)]);
        let out = resample_points(&input, 60_000, ReduceFunction::Mean);
        assert_eq!(out, pts(&[(0.0, 2.0), (60_000.0, 5.0), (180_000.0, 7.0)]));
        assert_eq!(window_count(&input, 60_000), 3);
    }

    #[test]
    fn a_window_starts_at_a_multiple_of_w_also_before_the_epoch() {
        // -1 ms is in the window -1, which starts at -60000. A fraction of a millisecond goes to one window (S2).
        let input = pts(&[(-1.0, 1.0), (-0.5, 2.0), (0.0, 3.0), (59_999.9, 4.0)]);
        let out = resample_points(&input, 60_000, ReduceFunction::Total);
        assert_eq!(out, pts(&[(-60_000.0, 3.0), (0.0, 7.0)]));
    }

    #[test]
    fn the_mode_is_strict() {
        let input = pts(&[(0.0, 1.0), (30_000.0, f64::NAN), (60_000.0, 4.0)]);
        let out = resample_points(&input, 60_000, ReduceFunction::Count);
        assert!(out[0].value.is_nan());
        assert_eq!(out[1], Point { time_ms: 60_000.0, value: 1.0 });
    }

    #[test]
    fn an_item_with_no_point_stays_with_no_point() {
        let items = vec![SeriesItem { labels: Default::default(), points: Vec::new() }];
        assert_eq!(resample_ref(&items, 1_000, ReduceFunction::Last), items);
    }
}

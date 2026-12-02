// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reduce (23.14): one value from the samples of each item of a `series` ref.
//!
//! The rules R1 to R6 of 23.14. A `null` cell of the frame is no sample, so the input has no `null` value (23.8, rule
//! 4). The order of the additions is fixed: the sum starts from the first sample and adds the samples in time order,
//! so each copy of Hune gives the same bits.

use crate::alert::document::{ReduceFunction, ReduceMode};
use crate::alert::frame::{NumbersItem, SeriesItem};

/// The value of `function` on the samples `values`, in time order (R1 to R5). `None` is the value `null`.
///
/// A sample is non-numeric when it is NaN, +Inf or -Inf (R2). With `strict`, one non-numeric sample makes the result
/// NaN for each function (R3). With `drop_non_numeric`, the function first removes the non-numeric samples (R4).
/// With no sample left, the result is `null`, and `count` gives 0 (R5).
///
/// `min` and `max` keep the first of two equal values, so `-0` and `0` keep their order.
pub fn reduce_values(values: impl IntoIterator<Item = f64>, function: ReduceFunction, mode: ReduceMode) -> Option<f64> {
    let mut count: u64 = 0;
    let mut non_numeric = false;
    let mut total = 0.0_f64;
    let mut low = 0.0_f64;
    let mut high = 0.0_f64;
    let mut last = 0.0_f64;
    for v in values {
        if !v.is_finite() {
            match mode {
                ReduceMode::Strict => non_numeric = true,
                ReduceMode::DropNonNumeric => continue,
            }
        }
        if count == 0 {
            total = v;
            low = v;
            high = v;
        } else {
            total += v;
            if v < low {
                low = v;
            }
            if v > high {
                high = v;
            }
        }
        last = v;
        count += 1;
    }
    if count == 0 {
        return match function {
            ReduceFunction::Count => Some(0.0),
            _ => None,
        };
    }
    if non_numeric {
        return Some(f64::NAN);
    }
    // A count of samples is far below 2^53, so the conversion is exact.
    let n = count as f64;
    Some(match function {
        ReduceFunction::Last => last,
        ReduceFunction::Mean => total / n,
        ReduceFunction::Min => low,
        ReduceFunction::Max => high,
        ReduceFunction::Total => total,
        ReduceFunction::Count => n,
    })
}

/// Reduces each item of a `series` ref to one value (R6): the output item has the label set of the input item, and
/// the items keep the order of the input.
pub fn reduce_ref(items: &[SeriesItem], function: ReduceFunction, mode: ReduceMode) -> Vec<NumbersItem> {
    items
        .iter()
        .map(|item| NumbersItem {
            labels: item.labels.clone(),
            value: reduce_values(item.points.iter().map(|p| p.value), function, mode),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ReduceFunction::{Count, Last, Max, Mean, Min, Total};
    use ReduceMode::{DropNonNumeric, Strict};

    fn r(values: &[f64], f: ReduceFunction, m: ReduceMode) -> Option<f64> {
        reduce_values(values.iter().copied(), f, m)
    }

    #[test]
    fn the_six_functions() {
        let v = [1.0, 2.0, 4.0];
        assert_eq!(r(&v, Last, Strict), Some(4.0));
        assert_eq!(r(&v, Mean, Strict), Some(7.0 / 3.0));
        assert_eq!(r(&v, Min, Strict), Some(1.0));
        assert_eq!(r(&v, Max, Strict), Some(4.0));
        assert_eq!(r(&v, Total, Strict), Some(7.0));
        assert_eq!(r(&v, Count, Strict), Some(3.0));
    }

    #[test]
    fn strict_gives_nan_for_each_function_and_drop_removes_first() {
        let v = [1.0, f64::INFINITY, 4.0];
        for f in ReduceFunction::ALL {
            assert!(r(&v, *f, Strict).unwrap().is_nan(), "{f}");
        }
        assert_eq!(r(&v, Total, DropNonNumeric), Some(5.0));
        assert_eq!(r(&v, Count, DropNonNumeric), Some(2.0));
        assert_eq!(r(&[f64::NAN, f64::NEG_INFINITY], Min, DropNonNumeric), None);
        assert_eq!(r(&[f64::NAN, f64::NEG_INFINITY], Count, DropNonNumeric), Some(0.0));
    }

    #[test]
    fn no_sample_gives_null_and_count_gives_0() {
        for f in ReduceFunction::ALL {
            for m in ReduceMode::ALL {
                let want = if *f == Count { Some(0.0) } else { None };
                assert_eq!(r(&[], *f, *m), want, "{f} {m}");
            }
        }
    }

    #[test]
    fn the_sum_starts_from_the_first_sample_in_time_order() {
        // -0 alone stays -0: the sum does not start from +0.
        assert_eq!(r(&[-0.0], Total, Strict).map(f64::to_bits), Some((-0.0_f64).to_bits()));
        // The order of the additions is fixed: 1e16 + 1 + 1 differs from 1 + 1 + 1e16.
        assert_eq!(r(&[1e16, 1.0, 1.0], Total, Strict), Some(1e16));
        assert_eq!(r(&[1.0, 1.0, 1e16], Total, Strict), Some(1e16 + 2.0));
        // A sum of finite values can give +Inf.
        assert_eq!(r(&[f64::MAX, f64::MAX], Total, Strict), Some(f64::INFINITY));
        assert_eq!(r(&[f64::MAX, f64::MAX], Mean, Strict), Some(f64::INFINITY));
    }

    #[test]
    fn min_and_max_keep_the_first_of_two_equal_values() {
        assert_eq!(r(&[0.0, -0.0], Min, Strict).map(f64::to_bits), Some(0.0_f64.to_bits()));
        assert_eq!(r(&[-0.0, 0.0], Max, Strict).map(f64::to_bits), Some((-0.0_f64).to_bits()));
    }
}

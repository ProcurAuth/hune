// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Threshold and its levels (23.19), the condition (23.20) and the series key (24.6).
//!
//! The Threshold is always the condition (23.20, rule 2). For each item of its input, in order, the condition checks
//! the series key and the value in the order of 24.6 rule 6. The first fault stops the run. Each item then has its
//! key, its value, its breach and its level.

use super::RunCode;
use crate::alert::document::{Level, LevelIs, Severity};
use crate::alert::frame::{LabelSet, NumbersItem};
use std::collections::HashSet;

/// The most bytes of one series key (26.2, 24.6 rule 3).
pub const MAX_SERIES_KEY_BYTES: usize = 512;

/// Tells if a finite value breaches a level (the table of 23.19). The bounds are strict.
pub fn breaches(level: &Level, v: f64) -> bool {
    match (level.is, level.values.as_slice()) {
        (LevelIs::Above, [x]) => v > *x,
        (LevelIs::Below, [x]) => v < *x,
        (LevelIs::Within, [x0, x1]) => *x0 < v && v < *x1,
        (LevelIs::Outside, [x0, x1]) => v < *x0 || v > *x1,
        // A valid level has 1 value for `above` and `below`, 2 for `within` and `outside` (23.19).
        _ => false,
    }
}

/// The verdict of a finite value (23.19): the breach of the first level, and the severity of the highest level that
/// the value breaches. A value that does not breach the first level is clear and has no level.
pub fn verdict(steps: &[Level], v: f64) -> (bool, Option<Severity>) {
    let breach = steps.first().is_some_and(|first| breaches(first, v));
    if !breach {
        return (false, None);
    }
    let level = steps.iter().filter(|l| breaches(l, v)).map(|l| l.severity).max_by_key(|s| s.rank());
    (true, level)
}

/// The series key of a label set (24.6): the labels in byte order of the names, each as `name=value`, joined with a
/// comma and one space, with no escape. An item with no label has the empty key.
pub fn series_key(labels: &LabelSet) -> String {
    let mut key = String::new();
    for (i, (name, value)) in labels.labels().iter().enumerate() {
        if i > 0 {
            key.push_str(", ");
        }
        key.push_str(name);
        key.push('=');
        key.push_str(value);
    }
    key
}

/// Tells if a series key holds a character that 24.6 rule 4 refuses: a control character (U+0009 and U+000A
/// included), U+007F to U+009F, a bidirectional control, U+061C, U+200B to U+200F, U+2028, U+2029 or U+FEFF. This is
/// the one list of the refused characters of a key: the form of an HTML tag is not a character, so a key keeps it.
pub fn is_bad_key(key: &str) -> bool {
    key.chars().any(|c| {
        matches!(
            c,
            '\u{0}'..='\u{1f}'
                | '\u{7f}'..='\u{9f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{61c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{feff}'
        )
    })
}

/// One item of the condition (23.20, rule 5): a series of the run.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionItem {
    /// The series key (24.6). The Threshold ref of the run holds the label set.
    pub key: String,
    /// The input value of the Threshold: a finite number. It is the value of the series (24.9).
    pub value: f64,
    /// `true` when the value breaches the first level: the output 1 of the Threshold.
    pub breach: bool,
    /// The severity of the highest level that the value breaches. `None` for a clear item.
    pub level: Option<Severity>,
}

/// The checks of 23.20 rule 4 and 24.6 rule 6 on the input items of the Threshold, in item order: the characters
/// of the key (rule 4), its length (rule 3), a second item with the same key (rule 5), then the value. The first
/// fault stops the check.
///
/// # Errors
/// `bad_series_key`, `series_key_too_long`, `duplicate_series` or `not_finite`.
pub fn condition(input: &[NumbersItem], steps: &[Level]) -> Result<Vec<ConditionItem>, RunCode> {
    let mut keys: HashSet<String> = HashSet::with_capacity(input.len());
    let mut out = Vec::with_capacity(input.len());
    for item in input {
        let key = series_key(&item.labels);
        if is_bad_key(&key) {
            return Err(RunCode::BadSeriesKey);
        }
        if key.len() > MAX_SERIES_KEY_BYTES {
            return Err(RunCode::SeriesKeyTooLong);
        }
        // Two keys compare byte for byte, with no trim, no case fold and no normalisation (rule 7).
        if !keys.insert(key.clone()) {
            return Err(RunCode::DuplicateSeries);
        }
        let value = match item.value {
            Some(v) if v.is_finite() => v,
            _ => return Err(RunCode::NotFinite),
        };
        let (breach, level) = verdict(steps, value);
        out.push(ConditionItem { key, value, breach, level });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(severity: Severity, is: LevelIs, values: &[f64]) -> Level {
        Level { severity, is, values: values.to_vec() }
    }

    fn item(pairs: &[(&str, &str)], value: Option<f64>) -> NumbersItem {
        let labels = LabelSet::from_pairs(pairs.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))).unwrap();
        NumbersItem { labels, value }
    }

    #[test]
    fn the_breach_table_of_23_19() {
        use LevelIs::{Above, Below, Outside, Within};
        use Severity::Warning;
        assert!(breaches(&level(Warning, Above, &[20.0]), 20.000000000000004));
        assert!(!breaches(&level(Warning, Above, &[20.0]), 20.0));
        assert!(breaches(&level(Warning, Below, &[5.0]), 4.0));
        assert!(!breaches(&level(Warning, Below, &[5.0]), 5.0));
        assert!(breaches(&level(Warning, Within, &[0.0, 100.0]), 50.0));
        assert!(!breaches(&level(Warning, Within, &[0.0, 100.0]), 0.0));
        assert!(breaches(&level(Warning, Outside, &[10.0, 90.0]), 9.0));
        assert!(!breaches(&level(Warning, Outside, &[10.0, 90.0]), 90.0));
        assert!(!breaches(&level(Warning, Above, &[1.0, 2.0]), 5.0));
    }

    #[test]
    fn the_level_is_the_highest_level_that_the_value_breaches() {
        use LevelIs::Above;
        use Severity::{Critical, Info, Warning};
        let steps = [level(Info, Above, &[1.0]), level(Warning, Above, &[2.0]), level(Critical, Above, &[3.0])];
        assert_eq!(verdict(&steps, 1.0), (false, None));
        assert_eq!(verdict(&steps, 1.5), (true, Some(Info)));
        assert_eq!(verdict(&steps, 2.5), (true, Some(Warning)));
        assert_eq!(verdict(&steps, 9.0), (true, Some(Critical)));
    }

    #[test]
    fn the_series_key_of_24_6() {
        let set = item(&[("host", "x"), ("Host", "y")], None).labels;
        assert_eq!(series_key(&set), "Host=y, host=x");
        assert_eq!(series_key(&LabelSet::default()), "");
        // No escape: the form of an HTML tag stays, a tab or a line end is a fault.
        assert!(!is_bad_key("path=</api>"));
        for bad in ["a=\t", "a=\n", "a=\u{7f}", "a=\u{85}", "a=\u{202e}", "a=\u{2066}", "a=\u{61c}", "a=\u{200b}"] {
            assert!(is_bad_key(bad), "{bad:?}");
        }
        assert!(is_bad_key("a=\u{2028}") && is_bad_key("a=\u{2029}") && is_bad_key("a=\u{feff}"));
        assert!(!is_bad_key("a=é, b=\u{1f600}"));
    }

    #[test]
    fn the_condition_checks_each_item_in_the_order_of_24_6_rule_6() {
        let steps = [level(Severity::Warning, LevelIs::Above, &[0.0])];
        // Rule 4 of the second item comes after the value of the first item: the first fault in item order.
        let input = [item(&[("k", "a")], None), item(&[("k", "\t")], Some(1.0))];
        assert_eq!(condition(&input, &steps), Err(RunCode::NotFinite));
        // In one item, the key comes before the value.
        let input = [item(&[("k", "\t")], None)];
        assert_eq!(condition(&input, &steps), Err(RunCode::BadSeriesKey));
        let long = "x".repeat(510);
        assert_eq!(condition(&[item(&[("k", &long)], Some(1.0))], &steps).unwrap()[0].key.len(), 512);
        let long = "x".repeat(511);
        assert_eq!(condition(&[item(&[("k", &long)], None)], &steps), Err(RunCode::SeriesKeyTooLong));
        // AL-G41: two label sets give one key.
        let input = [item(&[("a", "x, b=y")], Some(1.0)), item(&[("a", "x"), ("b", "y")], Some(2.0))];
        assert_eq!(condition(&input, &steps), Err(RunCode::DuplicateSeries));
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(condition(&[item(&[], Some(v))], &steps), Err(RunCode::NotFinite));
        }
        assert_eq!(condition(&[], &steps), Ok(Vec::new()));
    }
}

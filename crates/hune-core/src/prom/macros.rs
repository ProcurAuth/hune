// SPDX-License-Identifier: MIT OR Apache-2.0
//! The macros of PromQL (7.54) and the text of a duration.

/// A macro of 7.54. A macro expands only in code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromMacro {
    /// `$__interval`: the duration text of `I`.
    Interval,
    /// `$__interval_ms`: `I`.
    IntervalMs,
    /// `$__rate_interval`: the duration text of `max(I + C, 4 * C)`.
    RateInterval,
    /// `$__rate_interval_ms`: `max(I + C, 4 * C)`.
    RateIntervalMs,
    /// `$__range`: `round(W / 1000)` and `s`.
    Range,
    /// `$__range_s`: `round(W / 1000)`.
    RangeS,
    /// `$__range_ms`: `W`.
    RangeMs,
}

/// The names of the macros, with the first `__`, in the order of the table of 7.54.
pub const MACRO_NAMES: [&str; 7] = [
    "__interval",
    "__interval_ms",
    "__rate_interval",
    "__rate_interval_ms",
    "__range",
    "__range_s",
    "__range_ms",
];

/// The three numbers that the macros use (7.54): `I`, `C` and `W`, all in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroValues {
    /// `I`: the interval of 7.51 or 7.58.
    pub interval_ms: u64,
    /// `C`: the key `scrape_interval` of the source.
    pub scrape_ms: u64,
    /// `W`: `to_ms - from_ms`.
    pub range_ms: u64,
}

impl PromMacro {
    /// Reads a name with the first `__`, for example `__interval`.
    pub fn from_name(name: &str) -> Option<PromMacro> {
        Some(match name {
            "__interval" => PromMacro::Interval,
            "__interval_ms" => PromMacro::IntervalMs,
            "__rate_interval" => PromMacro::RateInterval,
            "__rate_interval_ms" => PromMacro::RateIntervalMs,
            "__range" => PromMacro::Range,
            "__range_s" => PromMacro::RangeS,
            "__range_ms" => PromMacro::RangeMs,
            _ => return None,
        })
    }

    /// The text that the macro gives (7.54).
    pub fn text(self, v: &MacroValues) -> String {
        let rate = v.interval_ms.saturating_add(v.scrape_ms).max(v.scrape_ms.saturating_mul(4));
        let range_s = v.range_ms.saturating_add(500) / 1000;
        match self {
            PromMacro::Interval => duration_text(v.interval_ms),
            PromMacro::IntervalMs => v.interval_ms.to_string(),
            PromMacro::RateInterval => duration_text(rate),
            PromMacro::RateIntervalMs => rate.to_string(),
            PromMacro::Range => format!("{range_s}s"),
            PromMacro::RangeS => range_s.to_string(),
            PromMacro::RangeMs => v.range_ms.to_string(),
        }
    }
}

/// The duration text of a number of milliseconds: `<n/1000>s` when 1,000 divides `n`, else `<n>ms`.
/// Examples: 20,000 gives `20s`, 90,000 gives `90s` and 200 gives `200ms`.
pub fn duration_text(ms: u64) -> String {
    if ms % 1000 == 0 { format!("{}s", ms / 1000) } else { format!("{ms}ms") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_texts() {
        assert_eq!(duration_text(20_000), "20s");
        assert_eq!(duration_text(90_000), "90s");
        assert_eq!(duration_text(3_600_000), "3600s");
        assert_eq!(duration_text(200), "200ms");
        assert_eq!(duration_text(1), "1ms");
    }

    #[test]
    fn names_round_trip() {
        for n in MACRO_NAMES {
            assert!(PromMacro::from_name(n).is_some(), "{n}");
        }
        assert_eq!(PromMacro::from_name("__from"), None);
        assert_eq!(PromMacro::from_name("interval"), None);
    }
}

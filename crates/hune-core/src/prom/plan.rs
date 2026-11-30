// SPDX-License-Identifier: MIT OR Apache-2.0
//! The plan of one request to a Prometheus source (7.51, 7.56, 7.58, 8d.5). The expansion of `hune-core` makes
//! it, and the client of `hune-source` sends it. The plan holds no limit: the source adds `limit` and `timeout`
//! from its keys and from the effective limits (8d.5, 8d.6).

/// The plan of one request. Each variant is one request of the closed list of 8d.5, or two for an annotation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromPlan {
    /// A range query (7.51): the request `query_range`. With `marks`, the source makes the marks of 7.58.
    Range(RangePlan),
    /// An instant query (7.51): the request `query`.
    Instant(InstantPlan),
    /// `label_names()` (7.56): the request `labels`.
    LabelNames(LabelsPlan),
    /// `label_values(...)` (7.56): the request `label_values`.
    LabelValues(LabelValuesPlan),
}

/// A range query (7.51) or the query of an annotation (7.58).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangePlan {
    /// The final PromQL text (7.55).
    pub query: String,
    /// `start`: the largest multiple of the step at or below `from_ms`, in epoch milliseconds.
    pub start_ms: i64,
    /// `end`: the largest multiple of the step at or below `to_ms`, in epoch milliseconds.
    pub end_ms: i64,
    /// The step `I` of 7.51 (or of 7.58), in milliseconds. It is also the member `interval_ms` of the frame.
    pub step_ms: u64,
    /// True for an annotation: the frame is the frame of the marks of 7.58.
    pub marks: bool,
}

/// An instant query (7.51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstantPlan {
    /// The final PromQL text (7.55).
    pub query: String,
    /// `time`: `to_ms` of the request, with no alignment.
    pub time_ms: i64,
    /// The interval `I` of 7.51: the member `interval_ms` of the frame. The request does not send it.
    pub interval_ms: u64,
}

/// `label_names()` (7.56).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelsPlan {
    /// `start`: `from_ms` of the request.
    pub start_ms: i64,
    /// `end`: `to_ms` of the request.
    pub end_ms: i64,
}

/// `label_values(<label>)` or `label_values(<selector>, <label>)` (7.56).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelValuesPlan {
    /// The label: it matches `^[A-Za-z_][A-Za-z0-9_]{0,1023}$`, so it is a path segment as it is.
    pub label: String,
    /// The expanded selector, sent as `match[]`, or `None`.
    pub selector: Option<String>,
    /// `start`: `from_ms` of the request.
    pub start_ms: i64,
    /// `end`: `to_ms` of the request.
    pub end_ms: i64,
}

impl PromPlan {
    /// The text of the inspect member (6.20) and the input of `sql_sha256` (8d.10): the final PromQL text, or
    /// `label_names()`, `label_values(<label>)` or `label_values(<selector>, <label>)` after the expansion.
    pub fn text(&self) -> String {
        match self {
            PromPlan::Range(p) => p.query.clone(),
            PromPlan::Instant(p) => p.query.clone(),
            PromPlan::LabelNames(_) => "label_names()".to_string(),
            PromPlan::LabelValues(p) => match &p.selector {
                Some(s) => format!("label_values({}, {})", s, p.label),
                None => format!("label_values({})", p.label),
            },
        }
    }

    /// The member `interval_ms` of the frame (7.16, 7.51): the step or the interval, or `None` for a variable query.
    pub fn interval_ms(&self) -> Option<u64> {
        match self {
            PromPlan::Range(p) => Some(p.step_ms),
            PromPlan::Instant(p) => Some(p.interval_ms),
            PromPlan::LabelNames(_) | PromPlan::LabelValues(_) => None,
        }
    }
}

/// Writes epoch milliseconds as Unix seconds with 3 decimals at most and no zero at the end (7.51).
/// Examples: 1794211200000 gives `1794211200`, 1794211200125 gives `1794211200.125`, 1794211200500 gives
/// `1794211200.5`. A negative value keeps its sign.
pub fn seconds_text(ms: i64) -> String {
    let neg = ms < 0;
    let abs = ms.unsigned_abs();
    let (s, frac) = (abs / 1000, abs % 1000);
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&s.to_string());
    if frac != 0 {
        let f = format!("{frac:03}");
        out.push('.');
        out.push_str(f.trim_end_matches('0'));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_text_has_no_zero_at_the_end() {
        assert_eq!(seconds_text(1_794_211_200_000), "1794211200");
        assert_eq!(seconds_text(1_794_211_200_125), "1794211200.125");
        assert_eq!(seconds_text(1_794_211_200_500), "1794211200.5");
        assert_eq!(seconds_text(1_794_211_198_647), "1794211198.647");
        assert_eq!(seconds_text(200), "0.2");
        assert_eq!(seconds_text(20_000), "20");
        assert_eq!(seconds_text(0), "0");
        assert_eq!(seconds_text(-1_500), "-1.5");
    }

    #[test]
    fn plan_text_is_the_inspect_text() {
        let lv = PromPlan::LabelValues(LabelValuesPlan {
            label: "instance".into(),
            selector: Some("up{job=~\"api\"}".into()),
            start_ms: 0,
            end_ms: 1,
        });
        assert_eq!(lv.text(), "label_values(up{job=~\"api\"}, instance)");
        assert_eq!(lv.interval_ms(), None);
        let r = PromPlan::Range(RangePlan {
            query: "up".into(),
            start_ms: 0,
            end_ms: 20_000,
            step_ms: 20_000,
            marks: false,
        });
        assert_eq!(r.text(), "up");
        assert_eq!(r.interval_ms(), Some(20_000));
    }
}

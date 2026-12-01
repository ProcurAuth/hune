// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a matcher value (7.53): the table of the operators, the formats and the escape of the string.

use crate::prom::lexer::MatcherOp;
use crate::sql::formats::{self, Subject};
use crate::sql::placeholders::Format;
use crate::sql::values::{Resolved, Selection};

/// The reason of `variable_value_refused` for a backslash or a backtick in a value of a raw string (7.53).
pub const RAW_STRING_REASON: &str = "The value holds a backslash or a backtick, and a raw string cannot hold it.";

/// Tells if a text cannot go into a raw string (7.53): it holds a backtick, or a backslash. VictoriaMetrics reads a
/// backslash before a backtick in a raw string as an escape, so a backslash could move the end of the string.
pub fn raw_string_refuses(text: &str) -> bool {
    text.contains(['`', '\\'])
}

/// Tells if a value of the selection of `r` cannot go into a raw string ([`raw_string_refuses`]). The check reads
/// the values before the format: the backslashes that a format adds, as `regex` does, always come before a byte of
/// the value, and thus never before a backtick.
pub fn selection_refuses_raw(r: &Resolved) -> bool {
    match &r.selection {
        Selection::Single { value, .. } => raw_string_refuses(value),
        Selection::AllValue(t) => raw_string_refuses(t),
        Selection::Empty => false,
        Selection::List { values, .. } => values.iter().any(|v| raw_string_refuses(v)),
    }
}

/// Tells why the table of 7.53 refuses a format for an operator and a selection (item PR4), or `None` when it
/// accepts it. `list` tells if the selection is a list: at save, a variable that can be a list.
pub fn format_refusal(op: MatcherOp, format: Option<Format>, list: bool) -> Option<&'static str> {
    match format {
        Some(Format::SingleQuote | Format::SqlString) => {
            Some("the formats singlequote and sqlstring write SQL quote marks: a matcher value does not take them")
        }
        None | Some(Format::Raw) if list && (!op.is_regex() || format == Some(Format::Raw)) => {
            Some("a list needs a format of a list in a matcher value: use csv, pipe, regex or another one")
        }
        _ => None,
    }
}

/// Tells why the table of 7.53 refuses the format for the operator and the selection of `r` (item PR4), or `None`
/// when it accepts it. It builds no text: its cost does not depend on the number of values.
pub fn matcher_refusal(op: MatcherOp, r: &Resolved, format: Option<Format>) -> Option<&'static str> {
    format_refusal(op, format, matches!(r.selection, Selection::List { .. }))
}

/// The text of a placeholder in a matcher value before the escape of the string (7.53), and `true` when the
/// text holds a free value (7.7). The error is the reason of a document fault (item PR4).
pub fn matcher_text(op: MatcherOp, name: &str, r: &Resolved, format: Option<Format>) -> Result<(String, bool), String> {
    if let Some(reason) = matcher_refusal(op, r, format) {
        return Err(reason.to_owned());
    }
    let (subject, free) = match &r.selection {
        Selection::Single { value, author } => (Subject::One(value), !author),
        Selection::AllValue(t) => (Subject::AllValue(t), false),
        Selection::Empty => (Subject::One(""), true),
        Selection::List { values, author } => (Subject::List { values, all: r.all }, !author || values.is_empty()),
    };
    let format = match (format, op.is_regex()) {
        (None, true) => Some(Format::Regex),
        (f, _) => f,
    };
    let text = match format {
        None | Some(Format::Raw) => match subject {
            Subject::One(v) | Subject::AllValue(v) => v.to_owned(),
            // The refusal above covers a list.
            Subject::List { values, .. } => values.join(","),
        },
        Some(Format::Csv) => match subject {
            Subject::One(v) | Subject::AllValue(v) => v.to_owned(),
            Subject::List { values, .. } => values.join(","),
        },
        Some(f) => formats::render(f, name, subject).unwrap_or_default(),
    };
    Ok((text, free))
}

/// Writes `text` with the escape of a string whose quote mark is `quote` (`"` or `'`): `\` becomes `\\`, and the
/// quote mark gets a `\` before it (7.53).
pub fn push_escaped(out: &mut String, text: &str, quote: char) {
    for c in text.chars() {
        if c == '\\' || c == quote {
            out.push('\\');
        }
        out.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_follow_the_quote_mark() {
        let mut s = String::new();
        push_escaped(&mut s, r#"a\b"c'd"#, '"');
        assert_eq!(s, r#"a\\b\"c'd"#);
        let mut s = String::new();
        push_escaped(&mut s, r#"a\b"c'd"#, '\'');
        assert_eq!(s, r#"a\\b"c\'d"#);
    }

    #[test]
    fn refusals_of_the_table() {
        use MatcherOp::*;
        assert!(format_refusal(Eq, None, true).is_some());
        assert!(format_refusal(Eq, Some(Format::Raw), true).is_some());
        assert!(format_refusal(Eq, None, false).is_none());
        assert!(format_refusal(Eq, Some(Format::Csv), true).is_none());
        assert!(format_refusal(Re, None, true).is_none());
        assert!(format_refusal(Re, Some(Format::Raw), true).is_some());
        assert!(format_refusal(Nre, Some(Format::Raw), false).is_none());
        assert!(format_refusal(Re, Some(Format::SqlString), false).is_some());
        assert!(format_refusal(Ne, Some(Format::SingleQuote), false).is_some());
    }
}

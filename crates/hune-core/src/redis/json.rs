// SPDX-License-Identifier: MIT OR Apache-2.0
//! The strict JSON parser of a Redis query text (7.81).
//!
//! The text follows the profile of 7.39: the parser, the spans, the pointers and the writer of the
//! compact text T1 are those of the Kafka source. Only the limits differ. They are the constants of
//! [`crate::redis::limits`].

use crate::redis::limits::{MAX_QUERY_DEPTH, MAX_QUERY_NODES, MAX_QUERY_STRING_BYTES};

pub use crate::kafka::json::{
    JsonError, JsonErrorKind, KValue, ParseLimits, Parsed, Seg, Span, locate, pointer, to_query_json,
};

/// The limits of 7.81.
pub const LIMITS: ParseLimits =
    ParseLimits { depth: MAX_QUERY_DEPTH, nodes: MAX_QUERY_NODES, string_bytes: MAX_QUERY_STRING_BYTES };

/// Reads a query text with the profile of 7.39 and the limits of 7.81.
///
/// # Errors
///
/// A fault of the profile or a limit of 7.81 gives a [`JsonError`] with the byte offset.
pub fn parse_text(text: &str) -> Result<Parsed, JsonError> {
    crate::kafka::json::parse_text_with(text, LIMITS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_of_7_81() {
        let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse_text(&nest(8)).is_ok());
        assert_eq!(parse_text(&nest(9)).unwrap_err().kind, JsonErrorKind::TooDeep);
        let nodes = |n: usize| format!("[{}]", vec!["0"; n - 1].join(","));
        assert!(parse_text(&nodes(1_000)).is_ok());
        assert_eq!(parse_text(&nodes(1_001)).unwrap_err().kind, JsonErrorKind::TooLarge);
        assert!(parse_text(&format!("\"{}\"", "a".repeat(1_024))).is_ok());
        assert_eq!(parse_text(&format!("\"{}\"", "a".repeat(1_025))).unwrap_err().kind, JsonErrorKind::TooLarge);
        // A member name counts as a string.
        assert_eq!(parse_text(&format!("{{\"{}\":1}}", "a".repeat(1_025))).unwrap_err().kind, JsonErrorKind::TooLarge);
    }

    #[test]
    fn profile_of_7_39_holds() {
        assert!(parse_text(r#"{"a":1,"a":2}"#).is_err());
        assert!(parse_text(r#"{"$a":1}"#).is_err());
        assert!(parse_text("\"a\\u0000b\"").is_err());
        assert!(parse_text("9223372036854775808").is_err());
        assert!(parse_text("[1,]").is_err());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The limits of the Kafka query parser and grammar (7.39). They are constants, not keys of the
//! configuration.
//!
//! A text is valid on every instance. A breach gives `422 sql_invalid` at run time and
//! `422 invalid_document` at save, with the code `too_deep` or `too_large` of 4.37.

/// The depth of objects and arrays. The top object has depth 1.
pub const MAX_QUERY_DEPTH: usize = 16;
/// The values of the tree.
pub const MAX_QUERY_NODES: usize = 10_000;
/// The conditions and the logic objects of one filter (7.42).
pub const MAX_FILTER_NODES: usize = 64;
/// The levels of `and`, `or` and `not` in one filter.
pub const MAX_FILTER_DEPTH: usize = 8;
/// One string value, in bytes.
pub const MAX_QUERY_STRING_BYTES: usize = 4_096;
/// The items of one `in`, before and after the expansion.
pub const MAX_IN_ITEMS: usize = 1_000;
/// One JSON pointer (7.42), in bytes.
pub const MAX_POINTER_BYTES: usize = 256;
/// The items of `fields` (7.41).
pub const MAX_FIELDS: usize = 64;
/// The items of `groups` and `topics` of one query.
pub const MAX_QUERY_NAMES: usize = 64;

/// The items of `partitions` (7.41): 1 to this value.
pub const MAX_PARTITION_ITEMS: usize = 1_024;
/// The steps of one JSON pointer (7.42): 1 to this value.
pub const MAX_POINTER_STEPS: usize = 16;
/// The items of `and` and `or` (7.42): 1 to this value.
pub const MAX_LOGIC_ITEMS: usize = 32;
/// The bytes of the member `name` of `header` (7.42): 1 to this value.
pub const MAX_HEADER_NAME_BYTES: usize = 256;
/// The depth of a JSON value of a record (7.16f).
pub const MAX_VALUE_DEPTH: usize = 64;
/// The largest `limit` and `last` of a query `messages` (7.41).
pub const MAX_LIMIT: u64 = 1_000_000_000;
/// The largest time in epoch milliseconds (7.41): the end of the year 9999.
pub const MAX_TIME_MS: i64 = 253_402_300_799_999;
/// The largest time in epoch seconds of a field of the type `time_s` (7.41).
pub const MAX_TIME_S: i64 = 253_402_300_799;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_follow_the_table_of_7_39() {
        assert_eq!(MAX_QUERY_DEPTH, 16);
        assert_eq!(MAX_QUERY_NODES, 10_000);
        assert_eq!(MAX_FILTER_NODES, 64);
        assert_eq!(MAX_FILTER_DEPTH, 8);
        assert_eq!(MAX_QUERY_STRING_BYTES, 4_096);
        assert_eq!(MAX_IN_ITEMS, 1_000);
        assert_eq!(MAX_POINTER_BYTES, 256);
        assert_eq!(MAX_FIELDS, 64);
        assert_eq!(MAX_QUERY_NAMES, 64);
    }

    #[test]
    fn values_follow_the_rows_of_7_41_and_7_42() {
        assert_eq!(MAX_PARTITION_ITEMS, 1_024);
        assert_eq!(MAX_POINTER_STEPS, 16);
        assert_eq!(MAX_LOGIC_ITEMS, 32);
        assert_eq!(MAX_HEADER_NAME_BYTES, 256);
        assert_eq!(MAX_VALUE_DEPTH, 64);
        assert_eq!(MAX_LIMIT, 1_000_000_000);
        assert_eq!(MAX_TIME_MS, 253_402_300_799_999);
        assert_eq!(MAX_TIME_S, 253_402_300_799);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The limits of the Redis query parser and grammar (7.81) and the fixed caps of the client (8f.5, 8f.7).
//! They are constants, not keys of the configuration.
//!
//! A text is valid on every instance. A breach of a limit of the parser gives `422 sql_invalid` at run time
//! and `422 invalid_document` at save, with the code `too_deep` or `too_large` of 4.37.

/// The depth of objects and arrays. The top object has depth 1.
pub const MAX_QUERY_DEPTH: usize = 8;
/// The values of the tree.
pub const MAX_QUERY_NODES: usize = 1_000;
/// One string value, in bytes.
pub const MAX_QUERY_STRING_BYTES: usize = 1_024;
/// The items of `keys` of a query `get`, before and after the expansion.
pub const MAX_QUERY_KEYS: usize = 64;
/// The items of `fields` of a query `info` or `hash`.
pub const MAX_FIELDS: usize = 64;
/// One key of a query, after the expansion, in bytes.
pub const MAX_KEY_BYTES: usize = 1_024;
/// The bytes of the member `field` of a field object of `hash` (7.86).
pub const MAX_HASH_FIELD_BYTES: usize = 256;
/// The largest `limit`, `first` and `last` (7.85, 7.86).
pub const MAX_LIMIT: u64 = 1_000_000_000;
/// The largest `count` of a query `slowlog` (7.84).
pub const MAX_SLOWLOG_COUNT: u8 = 128;
/// The most commands of one pipeline (8f.5).
pub const MAX_PIPELINE: usize = 64;
/// The largest reply of AUTH, INFO, DBSIZE, SLOWLOG GET and ACL GETUSER (8f.7).
pub const MAX_CONTROL_REPLY_BYTES: usize = 4 * 1024 * 1024;
/// The largest reply of TYPE and of PTTL (8f.7).
pub const MAX_SMALL_REPLY_BYTES: usize = 128;
/// The bytes that the decoder counts for each item of a reply, above its bytes on the wire (8f.7). A decoded
/// item takes about this memory, so a cap bounds the memory of a reply and not only its bytes.
pub const REPLY_ITEM_BYTES: usize = 48;
/// The margin of a reply of a query above `max_result_bytes` (8f.7).
pub const REPLY_MARGIN_BYTES: usize = 65_536;
/// The longest line of a simple string, an error or an integer of RESP (8f.7).
pub const MAX_RESP_LINE_BYTES: usize = 4_096;
/// The most levels of arrays in one reply (8f.7).
pub const MAX_RESP_DEPTH: usize = 4;
/// The most items that the decoder reserves for one array before it reads them (8f.7).
pub const MAX_RESP_RESERVE: usize = 1_024;
/// The bytes that a row counts in the result, above its cells (8f.7).
pub const ROW_OVERHEAD_BYTES: u64 = 64;
/// The bytes that one key of the set of `count` counts, above its length (7.85).
pub const COUNT_KEY_OVERHEAD_BYTES: u64 = 64;
/// The longest name of a line of the reply of INFO (7.84).
pub const MAX_INFO_NAME_BYTES: usize = 128;
/// The bytes that one field of the reply of INFO counts, above its name and its value (7.84).
pub const INFO_FIELD_OVERHEAD_BYTES: u64 = 64;
/// The largest time in Unix seconds (7.84, 7.86): the end of the year 9999.
pub const MAX_TIME_S: i64 = 253_402_300_799;
/// The largest time in epoch milliseconds (7.86).
pub const MAX_TIME_MS: i64 = 253_402_300_799_999;
/// The oldest server version that check R0 accepts (8f.13).
pub const MIN_SERVER_VERSION: (u32, u32, u32) = (6, 2, 0);

#[cfg(test)]
mod tests {
    use super::*;

    /// The values are part of the specification (7.81, 8f.5, 8f.7): a change needs a change of the text.
    #[test]
    fn limits_match_the_specification() {
        assert_eq!(MAX_QUERY_DEPTH, 8);
        assert_eq!(MAX_QUERY_NODES, 1_000);
        assert_eq!(MAX_QUERY_STRING_BYTES, 1_024);
        assert_eq!(MAX_QUERY_KEYS, 64);
        assert_eq!(MAX_FIELDS, 64);
        assert_eq!(MAX_KEY_BYTES, 1_024);
        assert_eq!(MAX_PIPELINE, 64);
        assert_eq!(MAX_CONTROL_REPLY_BYTES, 4_194_304);
        assert_eq!(MAX_SMALL_REPLY_BYTES, 128);
        assert_eq!(REPLY_ITEM_BYTES, 48);
        assert_eq!(MAX_RESP_LINE_BYTES, 4_096);
        assert_eq!(MAX_RESP_DEPTH, 4);
        assert_eq!(MAX_SLOWLOG_COUNT, 128);
        assert_eq!(MAX_INFO_NAME_BYTES, 128);
        assert_eq!(INFO_FIELD_OVERHEAD_BYTES, 64);
        assert_eq!(MIN_SERVER_VERSION, (6, 2, 0));
    }
}

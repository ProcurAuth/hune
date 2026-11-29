// SPDX-License-Identifier: MIT OR Apache-2.0
//! The record model of a Kafka source (8c.6, 8c.17). The client of `hune-source` decodes a record batch
//! and gives one [`KafkaRecord`] for each record of the range. The frame builder of this crate reads it.

/// One header of a record (7.16f). A header name holds bytes: the frame refuses a name that is not
/// valid UTF-8 with `502 source_bad_response`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaHeader {
    /// The name, as the bytes of the record.
    pub name: Vec<u8>,
    /// The value, or `None` for a header with no value.
    pub value: Option<Vec<u8>>,
}

/// One record of a batch, after the decode of 8c.6.
///
/// The decoder gives no control record and no record outside the range of the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaRecord {
    /// The partition of the record.
    pub partition: i32,
    /// The offset of the record.
    pub offset: i64,
    /// The time of the record in epoch milliseconds (7.16f): the base timestamp plus the delta, or the
    /// maximum timestamp of the batch for the type `LogAppendTime`. `None` for the timestamp `-1`.
    pub timestamp_ms: Option<i64>,
    /// The key, or `None` for a record with no key.
    pub key: Option<Vec<u8>>,
    /// The value, or `None` for a record with no value.
    pub value: Option<Vec<u8>>,
    /// The headers, in the order of the record.
    pub headers: Vec<KafkaHeader>,
}

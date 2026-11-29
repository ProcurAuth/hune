// SPDX-License-Identifier: MIT OR Apache-2.0
//! The decoder of the record batch version 2 (8c.6).
//!
//! The function [`decode_partition`] reads the record bytes of one partition of a Fetch answer. It
//! is a pure function of bytes: it does no I/O and reads no clock.
//!
//! # Rules
//!
//! - A batch has the magic 2. Another magic is a fault. The CRC-32C covers the bytes from the
//!   attributes to the end of the batch, and a wrong CRC is a fault.
//! - A varint has 10 bytes at most. A count that the bytes cannot hold, and a negative length other
//!   than -1, are faults. The records of a batch use all its bytes.
//! - The codec is in the attributes. A compressed batch goes to [`codecs`]. The output of a
//!   decompression holds `max_batch_bytes` at most.
//! - A control batch gives no record. Its offsets count for the next offset.
//! - With `read_committed`, the decoder drops the records of the aborted transactions, as the Kafka
//!   consumer does (the class `CompletedFetch`): it reads the list `aborted_transactions` in order of
//!   the first offset, and the abort markers end each transaction.
//! - A record below the fetch offset is dropped: a broker sends whole batches.
//! - The type `LogAppendTime` gives the maximum timestamp of the batch to each record. A timestamp
//!   of -1 gives `None`.
//! - A batch that the answer cuts at its end is ignored, as a Kafka consumer ignores it. A cut first
//!   batch is a fault, because a broker never sends it (KIP-74).

use std::borrow::Cow;
use std::collections::HashSet;

use hune_core::kafka::{KafkaHeader, KafkaRecord};

use crate::config::KafkaIsolation;
use crate::kafka::api::AbortedTransaction;
use crate::kafka::codecs::{self, Codec, CodecError};
use crate::kafka::wire::{DecodeError, Reader};

/// The size of the base offset and the batch length, before the part that the length covers.
const LOG_OVERHEAD: usize = 12;

/// The size that a batch holds at least after its length: the fields up to the record count.
const MIN_BATCH_LENGTH: usize = 49;

/// The size of the fields before the attributes, inside the part that the length covers: the leader
/// epoch, the magic and the CRC.
const CRC_START: usize = 9;

/// The size that a record holds at least: the length byte and the six fields of the body.
const MIN_RECORD_BYTES: usize = 7;

/// The producer id of a batch with no producer.
const NO_PRODUCER_ID: i64 = -1;

/// The limit that stopped the decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchLimit {
    /// `max_batch_bytes`: a batch, compressed or decompressed, is larger.
    MaxBatchBytes,
    /// `max_fetch_bytes`: the decompressed batches of the query are larger.
    MaxFetchBytes,
}

/// The fault of a batch decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchError {
    /// The bytes break the format. The code maps it to `502 source_bad_response`.
    Bad(&'static str),
    /// A cap stopped the decode. The code maps it to `422 query_limit`.
    Limit(BatchLimit),
    /// The batch has a codec that this build cannot decompress. The code maps it to `422 query_error`.
    CodecDisabled(Codec),
}

impl From<DecodeError> for BatchError {
    fn from(_: DecodeError) -> BatchError {
        BatchError::Bad("a field of the batch is not valid")
    }
}

/// The input of [`decode_partition`] besides the bytes.
#[derive(Debug, Clone, Copy)]
pub struct DecodeParams<'a> {
    /// The partition. Each record gets it.
    pub partition: i32,
    /// The offset that Hune asked for. A record below it is dropped.
    pub fetch_offset: i64,
    /// The isolation level.
    pub isolation: KafkaIsolation,
    /// The aborted transactions of the partition, as the answer gives them.
    pub aborted: &'a [AbortedTransaction],
    /// The key `max_batch_bytes`.
    pub max_batch_bytes: usize,
}

/// The result of [`decode_partition`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decoded {
    /// The records, in the order of the log.
    pub records: Vec<KafkaRecord>,
    /// The last offset of the last batch, plus 1. `None` when the bytes hold no batch.
    pub next_offset: Option<i64>,
    /// The sum of the sizes of the decompressed batches.
    pub decoded_bytes: u64,
}

/// The table of the CRC-32C (Castagnoli, the reflected polynomial 0x82F63B78).
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0x82F6_3B78 } else { crc >> 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// Computes the CRC-32C of the bytes.
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc = (crc >> 8) ^ CRC_TABLE[usize::from((crc as u8) ^ b)];
    }
    !crc
}

const BAD_LENGTH: BatchError = BatchError::Bad("the length of a batch is not valid");

/// The fields of a batch header that the decoder keeps.
#[derive(Debug)]
struct Header {
    base_offset: i64,
    last_offset: i64,
    attributes: i16,
    base_timestamp: i64,
    max_timestamp: i64,
    producer_id: i64,
    record_count: i32,
}

impl Header {
    fn codec_bits(&self) -> i16 {
        self.attributes & 0x07
    }

    fn log_append_time(&self) -> bool {
        self.attributes & 0x08 != 0
    }

    fn transactional(&self) -> bool {
        self.attributes & 0x10 != 0
    }

    fn control(&self) -> bool {
        self.attributes & 0x20 != 0
    }
}

/// Reads the header of the part of a batch that the length covers, and checks the magic and the CRC.
/// Gives the header and the bytes of the records.
fn read_header(body: &[u8]) -> Result<(Header, &[u8]), BatchError> {
    let mut r = Reader::new(body);
    r.i32()?;
    if r.i8()? != 2 {
        return Err(BatchError::Bad("the magic of a batch is not 2"));
    }
    let crc = r.u32()?;
    if crc32c(&body[CRC_START..]) != crc {
        return Err(BatchError::Bad("the CRC of a batch is wrong"));
    }
    let attributes = r.i16()?;
    let last_offset_delta = r.i32()?;
    let base_timestamp = r.i64()?;
    let max_timestamp = r.i64()?;
    let producer_id = r.i64()?;
    r.i16()?;
    r.i32()?;
    let record_count = r.i32()?;
    let payload = &body[body.len() - r.remaining()..];
    Ok((
        Header {
            base_offset: 0,
            last_offset: i64::from(last_offset_delta),
            attributes,
            base_timestamp,
            max_timestamp,
            producer_id,
            record_count,
        },
        payload,
    ))
}

/// Reads a key or a value of a record as a slice of the record bytes: a varint length, -1 for `null`, and
/// the bytes. It makes no copy.
fn read_nullable_ref<'r>(r: &mut Reader<'r>) -> Result<Option<&'r [u8]>, BatchError> {
    match r.varint()? {
        -1 => Ok(None),
        n if n < 0 => Err(BatchError::Bad("a length of a record is negative")),
        n => {
            let n = usize::try_from(n).map_err(|_| BatchError::Bad("a length of a record is negative"))?;
            Ok(Some(r.take(n)?))
        }
    }
}

/// Reads a key or a value of a record and copies its bytes.
fn read_nullable(r: &mut Reader<'_>) -> Result<Option<Vec<u8>>, BatchError> {
    Ok(read_nullable_ref(r)?.map(<[u8]>::to_vec))
}

/// The cost of the structures that the decoder holds for one record: the struct, its headers and its
/// bytes. The bytes of the record bound the bytes of the key, the value and the header texts.
fn record_cost(record_bytes: usize, header_count: usize) -> usize {
    std::mem::size_of::<KafkaRecord>()
        .saturating_add(header_count.saturating_mul(std::mem::size_of::<KafkaHeader>()))
        .saturating_add(record_bytes)
}

/// The records of ONE batch, decoded one at a time (8c.7).
///
/// [`BatchRecords::next_record`] reads the bytes of the next record and gives it. The caller gives the record
/// to the frame builder before it asks for the next one. So the decoder holds one decoded record at a time:
/// the structures of a batch never exist together. The bytes of the batch (decompressed when it had a codec)
/// stay until the value is dropped: one batch of `max_batch_bytes` at most.
///
/// The check of the format that needs the whole batch comes at the end: [`BatchRecords::next_record`] gives
/// an error when bytes stay after the last record. A record before the fault was given already. An error
/// ends the query, so no frame holds those records.
#[derive(Debug)]
pub struct BatchRecords<'a, 'd> {
    header: Header,
    payload: Cow<'a, [u8]>,
    pos: usize,
    left: usize,
    /// The offset delta of the last record that was read, or -1 before the first one.
    last_delta: i64,
    params: DecodeParams<'a>,
    /// The peak of the structures of one record, in the counter of the decoder.
    peak: &'d mut usize,
    ended: bool,
}

impl BatchRecords<'_, '_> {
    /// Gives the next record at or after the fetch offset. A record below it is read and dropped. Gives
    /// `None` after the last record of the batch.
    ///
    /// # Errors
    ///
    /// [`BatchError`]. The reader MUST NOT be used again after an error.
    pub fn next_record(&mut self) -> Result<Option<KafkaRecord>, BatchError> {
        loop {
            if self.left == 0 {
                if !self.ended {
                    self.ended = true;
                    if self.pos != self.payload.len() {
                        return Err(BatchError::Bad("a batch has bytes left after its records"));
                    }
                }
                return Ok(None);
            }
            self.left -= 1;
            if let Some(record) = self.read_one()? {
                return Ok(Some(record));
            }
        }
    }

    /// Reads one record. Gives `None` for a record below the fetch offset.
    fn read_one(&mut self) -> Result<Option<KafkaRecord>, BatchError> {
        let header = &self.header;
        let params = &self.params;
        let mut r = Reader::new(&self.payload[self.pos..]);
        let length = r.varint()?;
        let length = usize::try_from(length).map_err(|_| BatchError::Bad("a record length is negative"))?;
        let mut rec = Reader::new(r.take(length)?);
        self.pos += r.position();
        rec.i8()?;
        let timestamp_delta = rec.varlong()?;
        let offset_delta = rec.varint()?;
        // The deltas of a batch increase (a compacted batch has gaps). So a batch holds no more records
        // than offsets, and a hostile batch cannot repeat one offset (8c.6).
        let delta = i64::from(offset_delta);
        if delta < 0 || delta > header.last_offset - header.base_offset {
            return Err(BatchError::Bad("the offset delta of a record is outside its batch"));
        }
        if delta <= self.last_delta {
            return Err(BatchError::Bad("the offset deltas of a batch do not increase"));
        }
        self.last_delta = delta;
        let key = read_nullable_ref(&mut rec)?;
        let value = read_nullable_ref(&mut rec)?;
        let header_count = rec.varint()?;
        let header_count = usize::try_from(header_count).map_err(|_| BatchError::Bad("a header count is negative"))?;
        if header_count > rec.remaining() / 2 {
            return Err(BatchError::Bad("a header count is larger than the bytes of the record"));
        }
        // The structures of the record come to at most twice `max_batch_bytes`: the check comes before the
        // headers are built, because a header takes 48 bytes for 2 bytes on the wire.
        let cost = record_cost(length, header_count);
        if cost > params.max_batch_bytes.saturating_mul(2) {
            return Err(BatchError::Limit(BatchLimit::MaxBatchBytes));
        }
        let offset = header.base_offset + delta;
        let keep = offset >= params.fetch_offset;
        let mut headers = Vec::with_capacity(if keep { header_count } else { 0 });
        for _ in 0..header_count {
            let name = read_nullable_ref(&mut rec)?.ok_or(BatchError::Bad("a header name is null"))?;
            let value = read_nullable_ref(&mut rec)?;
            if keep {
                headers.push(KafkaHeader { name: name.to_vec(), value: value.map(<[u8]>::to_vec) });
            }
        }
        rec.finish().map_err(|_| BatchError::Bad("a record has bytes left"))?;
        if !keep {
            return Ok(None);
        }
        let timestamp = if header.log_append_time() {
            header.max_timestamp
        } else {
            header
                .base_timestamp
                .checked_add(timestamp_delta)
                .ok_or(BatchError::Bad("the timestamp of a record overflows"))?
        };
        *self.peak = (*self.peak).max(cost);
        Ok(Some(KafkaRecord {
            partition: params.partition,
            offset,
            timestamp_ms: (timestamp != -1).then_some(timestamp),
            key: key.map(<[u8]>::to_vec),
            value: value.map(<[u8]>::to_vec),
            headers,
        }))
    }
}

/// Tells if the first record of a control batch is an abort marker. The key of a control record has
/// the version (int16) and the type (int16): 0 is ABORT and 1 is COMMIT.
fn is_abort_marker(header: &Header, payload: &[u8]) -> Result<bool, BatchError> {
    if header.record_count == 0 {
        return Ok(false);
    }
    let mut r = Reader::new(payload);
    let length = usize::try_from(r.varint()?).map_err(|_| BatchError::Bad("a record length is negative"))?;
    let mut rec = Reader::new(r.take(length)?);
    rec.i8()?;
    rec.varlong()?;
    rec.varint()?;
    let key = read_nullable(&mut rec)?.ok_or(BatchError::Bad("a control record has no key"))?;
    if key.len() < 4 {
        return Err(BatchError::Bad("the key of a control record is too short"));
    }
    Ok(i16::from_be_bytes([key[2], key[3]]) == 0)
}

/// A decoder of the record bytes of one partition of a Fetch answer, batch after batch.
///
/// [`PartitionDecoder::next_batch`] reads the header of ONE batch and gives its records as a
/// [`BatchRecords`], one record at a time. The caller gives each record to the frame builder, and then asks
/// for the next one. So one decoded record exists at a time (8c.7), with one decompressed batch of
/// `max_batch_bytes` at most. The decoder keeps the state of the transactions from one batch to the next.
#[derive(Debug)]
pub struct PartitionDecoder<'a> {
    data: &'a [u8],
    pos: usize,
    params: DecodeParams<'a>,
    aborted: std::iter::Peekable<std::vec::IntoIter<AbortedTransaction>>,
    aborted_producers: HashSet<i64>,
    complete: usize,
    next_offset: Option<i64>,
    decoded_bytes: u64,
    peak_record_bytes: usize,
    done: bool,
}

impl<'a> PartitionDecoder<'a> {
    /// Makes a decoder over the record bytes of a partition.
    pub fn new(data: &'a [u8], params: DecodeParams<'a>) -> PartitionDecoder<'a> {
        let mut aborted: Vec<AbortedTransaction> = params.aborted.to_vec();
        aborted.sort_by_key(|a| a.first_offset);
        PartitionDecoder {
            data,
            pos: 0,
            params,
            aborted: aborted.into_iter().peekable(),
            aborted_producers: HashSet::new(),
            complete: 0,
            next_offset: None,
            decoded_bytes: 0,
            peak_record_bytes: 0,
            done: false,
        }
    }

    /// Gives the last offset of the last batch that the decoder read, plus 1. `None` before the first
    /// batch. After [`PartitionDecoder::next_batch`] gave `None`, this is the next offset of the partition.
    pub fn next_offset(&self) -> Option<i64> {
        self.next_offset
    }

    /// Gives the sum of the sizes of the decompressed batches that the decoder read.
    pub fn decoded_bytes(&self) -> u64 {
        self.decoded_bytes
    }

    /// Gives the largest cost of the structures of one record: its struct, its headers and its bytes. It is
    /// the peak of the decoded structures that the decoder holds: it stays at or below `2 x max_batch_bytes`.
    pub fn peak_record_bytes(&self) -> usize {
        self.peak_record_bytes
    }

    /// Reads the next batch that gives records, and gives its records one at a time. A control batch and a
    /// batch of an aborted transaction give none and the decoder goes on. Gives `None` at the end of the
    /// bytes.
    ///
    /// `budget` is the room that the query has left for decompressed batches (the rest of
    /// `max_fetch_bytes`). The decoder takes the size of each decompressed batch from it.
    ///
    /// # Errors
    ///
    /// [`BatchError`]: a fault of the format, a cap, or a codec that the build lacks. The decoder MUST NOT
    /// be used again after an error.
    pub fn next_batch<'d>(&'d mut self, budget: &mut u64) -> Result<Option<BatchRecords<'a, 'd>>, BatchError> {
        if self.done {
            return Ok(None);
        }
        let data = self.data;
        let params = self.params;
        let read_committed = params.isolation == KafkaIsolation::ReadCommitted;
        while data.len() - self.pos >= LOG_OVERHEAD {
            let pos = self.pos;
            let mut head = Reader::new(&data[pos..pos + LOG_OVERHEAD]);
            let base_offset = head.i64()?;
            let length = head.i32()?;
            let length = usize::try_from(length).map_err(|_| BAD_LENGTH)?;
            if length < MIN_BATCH_LENGTH {
                return Err(BAD_LENGTH);
            }
            if LOG_OVERHEAD.saturating_add(length) > params.max_batch_bytes {
                return Err(BatchError::Limit(BatchLimit::MaxBatchBytes));
            }
            let start = pos + LOG_OVERHEAD;
            if data.len() - start < length {
                // The answer cuts this batch.
                break;
            }
            let body = &data[start..start + length];
            self.pos = start + length;
            self.complete += 1;

            let (mut header, payload) = read_header(body)?;
            if base_offset < 0 {
                return Err(BatchError::Bad("the base offset of a batch is negative"));
            }
            header.base_offset = base_offset;
            if header.last_offset < 0 {
                return Err(BatchError::Bad("the last offset delta of a batch is negative"));
            }
            header.last_offset = base_offset
                .checked_add(header.last_offset)
                .ok_or(BatchError::Bad("the last offset of a batch overflows"))?;
            self.next_offset =
                Some(header.last_offset.checked_add(1).ok_or(BatchError::Bad("the last offset overflows"))?);

            // The transactions: the same steps as the Kafka consumer takes for each batch.
            if read_committed && header.producer_id != NO_PRODUCER_ID {
                while let Some(a) = self.aborted.next_if(|a| a.first_offset <= header.last_offset) {
                    self.aborted_producers.insert(a.producer_id);
                }
                if header.control() && is_abort_marker(&header, payload)? {
                    self.aborted_producers.remove(&header.producer_id);
                } else if header.transactional() && self.aborted_producers.contains(&header.producer_id) {
                    continue;
                }
            }
            if header.control() {
                continue;
            }

            let count =
                usize::try_from(header.record_count).map_err(|_| BatchError::Bad("a record count is negative"))?;
            // A batch has one offset for each record at most: the count of records is at most the last
            // offset delta plus 1 (a compacted batch has fewer).
            if i64::try_from(count).unwrap_or(i64::MAX) > header.last_offset - header.base_offset + 1 {
                return Err(BatchError::Bad("a batch has more records than offsets"));
            }
            let payload: Cow<'a, [u8]> = match header.codec_bits() {
                0 => Cow::Borrowed(payload),
                bits => {
                    let codec =
                        Codec::from_attributes(bits).ok_or(BatchError::Bad("the codec of a batch is unknown"))?;
                    let plain = match codecs::decompress(codec, payload, params.max_batch_bytes) {
                        Ok(p) => p,
                        Err(CodecError::Disabled) => return Err(BatchError::CodecDisabled(codec)),
                        Err(CodecError::Limit) => return Err(BatchError::Limit(BatchLimit::MaxBatchBytes)),
                        Err(CodecError::Corrupt) => return Err(BatchError::Bad("a compressed batch is not valid")),
                    };
                    let size = plain.len() as u64;
                    if size > *budget {
                        return Err(BatchError::Limit(BatchLimit::MaxFetchBytes));
                    }
                    *budget -= size;
                    self.decoded_bytes += size;
                    Cow::Owned(plain)
                }
            };
            if count > payload.len() / MIN_RECORD_BYTES {
                return Err(BatchError::Bad("a record count is larger than the bytes of the batch"));
            }
            return Ok(Some(BatchRecords {
                header,
                payload,
                pos: 0,
                left: count,
                last_delta: -1,
                params,
                peak: &mut self.peak_record_bytes,
                ended: false,
            }));
        }
        self.done = true;
        if self.complete == 0 && !data.is_empty() {
            return Err(BatchError::Bad("the answer holds only a cut batch"));
        }
        Ok(None)
    }
}

/// Decodes the record bytes of one partition of a Fetch answer and keeps all the records. The query code
/// does not use it: it reads the batches one at a time with [`PartitionDecoder`], so that the records of
/// one batch exist at a time. The tests and the fuzz target use this function.
///
/// `budget` is the room that the query has left for decompressed batches (the rest of
/// `max_fetch_bytes`). The function takes the size of each decompressed batch from it.
///
/// # Errors
///
/// [`BatchError`]: a fault of the format, a cap, or a codec that the build lacks.
pub fn decode_partition(data: &[u8], params: &DecodeParams<'_>, budget: &mut u64) -> Result<Decoded, BatchError> {
    let mut decoder = PartitionDecoder::new(data, *params);
    let mut out = Decoded::default();
    while let Some(mut batch) = decoder.next_batch(budget)? {
        while let Some(record) = batch.next_record()? {
            out.records.push(record);
        }
    }
    out.next_offset = decoder.next_offset();
    out.decoded_bytes = decoder.decoded_bytes();
    Ok(out)
}

/// Builders of batches for the tests of this crate. They follow the layout of the record format.
#[cfg(test)]
pub(crate) mod testbatch {
    use super::*;
    use crate::kafka::wire::{put_uvarint, put_varlong};

    /// One record to build.
    #[derive(Clone)]
    pub struct R {
        pub offset_delta: i32,
        pub timestamp_delta: i64,
        pub key: Option<Vec<u8>>,
        pub value: Option<Vec<u8>>,
        pub headers: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    }

    pub fn rec(offset_delta: i32, key: Option<&str>, value: Option<&str>) -> R {
        R {
            offset_delta,
            timestamp_delta: i64::from(offset_delta),
            key: key.map(|k| k.as_bytes().to_vec()),
            value: value.map(|v| v.as_bytes().to_vec()),
            headers: Vec::new(),
        }
    }

    fn put_nullable(out: &mut Vec<u8>, v: &Option<Vec<u8>>) {
        match v {
            None => put_varlong(out, -1),
            Some(b) => {
                put_varlong(out, b.len() as i64);
                out.extend_from_slice(b);
            }
        }
    }

    pub fn record_bytes(r: &R) -> Vec<u8> {
        let mut body = vec![0u8];
        put_varlong(&mut body, r.timestamp_delta);
        put_varlong(&mut body, i64::from(r.offset_delta));
        put_nullable(&mut body, &r.key);
        put_nullable(&mut body, &r.value);
        put_varlong(&mut body, r.headers.len() as i64);
        for (k, v) in &r.headers {
            put_nullable(&mut body, &Some(k.clone()));
            put_nullable(&mut body, v);
        }
        let mut out = Vec::new();
        put_varlong(&mut out, body.len() as i64);
        out.extend(body);
        out
    }

    pub struct B {
        pub base_offset: i64,
        pub last_offset_delta: i32,
        pub attributes: i16,
        pub base_timestamp: i64,
        pub max_timestamp: i64,
        pub producer_id: i64,
        pub records: Vec<R>,
        /// The record bytes, when the test gives them already (compressed).
        pub raw_payload: Option<Vec<u8>>,
        pub record_count: Option<i32>,
        pub magic: i8,
        pub bad_crc: bool,
    }

    pub fn batch(base_offset: i64, records: Vec<R>) -> B {
        let last = records.iter().map(|r| r.offset_delta).max().unwrap_or(0);
        B {
            base_offset,
            last_offset_delta: last,
            attributes: 0,
            base_timestamp: 1_700_000_000_000,
            max_timestamp: 1_700_000_000_000 + i64::from(last),
            producer_id: -1,
            records,
            raw_payload: None,
            record_count: None,
            magic: 2,
            bad_crc: false,
        }
    }

    pub fn encode(b: &B) -> Vec<u8> {
        let payload = match &b.raw_payload {
            Some(p) => p.clone(),
            None => b.records.iter().flat_map(record_bytes).collect(),
        };
        let mut tail = Vec::new();
        tail.extend(b.attributes.to_be_bytes());
        tail.extend(b.last_offset_delta.to_be_bytes());
        tail.extend(b.base_timestamp.to_be_bytes());
        tail.extend(b.max_timestamp.to_be_bytes());
        tail.extend(b.producer_id.to_be_bytes());
        tail.extend((-1i16).to_be_bytes());
        tail.extend((-1i32).to_be_bytes());
        tail.extend(b.record_count.unwrap_or(b.records.len() as i32).to_be_bytes());
        tail.extend(payload);
        let mut crc = crc32c(&tail);
        if b.bad_crc {
            crc ^= 1;
        }
        let mut body = Vec::new();
        body.extend(0i32.to_be_bytes());
        body.push(b.magic as u8);
        body.extend(crc.to_be_bytes());
        body.extend(tail);
        let mut out = Vec::new();
        out.extend(b.base_offset.to_be_bytes());
        out.extend((body.len() as i32).to_be_bytes());
        out.extend(body);
        out
    }

    /// A control batch with one record: the key has the version 0 and the type (0 abort, 1 commit).
    pub fn control(base_offset: i64, producer_id: i64, kind: i16) -> Vec<u8> {
        let mut key = 0i16.to_be_bytes().to_vec();
        key.extend(kind.to_be_bytes());
        let r = R {
            offset_delta: 0,
            timestamp_delta: 0,
            key: Some(key),
            value: Some(vec![0, 0, 0, 0, 0, 0]),
            headers: vec![],
        };
        let mut b = batch(base_offset, vec![r]);
        b.attributes = 0x20 | 0x10;
        b.producer_id = producer_id;
        encode(&b)
    }

    pub fn varint_bytes(v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        put_uvarint(&mut out, v);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testbatch::*;
    use super::*;

    fn params(fetch_offset: i64, isolation: KafkaIsolation, aborted: &[AbortedTransaction]) -> DecodeParams<'_> {
        DecodeParams { partition: 3, fetch_offset, isolation, aborted, max_batch_bytes: 1 << 20 }
    }

    fn run(data: &[u8], p: &DecodeParams<'_>) -> Result<Decoded, BatchError> {
        let mut budget = u64::MAX;
        decode_partition(data, p, &mut budget)
    }

    fn offsets(d: &Decoded) -> Vec<i64> {
        d.records.iter().map(|r| r.offset).collect()
    }

    #[test]
    fn crc32c_has_the_standard_check_value() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(b""), 0);
        // The vector of RFC 3720: 32 bytes of zeros.
        assert_eq!(crc32c(&[0u8; 32]), 0x8A91_36AA);
        assert_eq!(crc32c(&[0xffu8; 32]), 0x62A8_AB43);
    }

    #[test]
    fn a_plain_batch_gives_its_records_with_keys_values_headers_and_times() {
        let mut r0 = rec(0, Some("k0"), Some("v0"));
        r0.headers = vec![(b"h".to_vec(), Some(b"x".to_vec())), (b"n".to_vec(), None)];
        let r1 = rec(1, None, None);
        let bytes = encode(&batch(10, vec![r0, r1]));
        let d = run(&bytes, &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert_eq!(offsets(&d), [10, 11]);
        assert_eq!(d.next_offset, Some(12));
        assert_eq!(d.decoded_bytes, 0);
        let a = &d.records[0];
        assert_eq!((a.partition, a.key.as_deref(), a.value.as_deref()), (3, Some(&b"k0"[..]), Some(&b"v0"[..])));
        assert_eq!(a.timestamp_ms, Some(1_700_000_000_000));
        assert_eq!(
            a.headers,
            [
                KafkaHeader { name: b"h".to_vec(), value: Some(b"x".to_vec()) },
                KafkaHeader { name: b"n".to_vec(), value: None },
            ]
        );
        let b = &d.records[1];
        assert_eq!((b.key.as_deref(), b.value.as_deref(), b.timestamp_ms), (None, None, Some(1_700_000_000_001)));
    }

    #[test]
    fn records_below_the_fetch_offset_are_dropped_and_the_next_offset_still_moves() {
        let bytes = encode(&batch(10, vec![rec(0, None, Some("a")), rec(1, None, Some("b")), rec(2, None, Some("c"))]));
        let d = run(&bytes, &params(11, KafkaIsolation::ReadUncommitted, &[])).unwrap();
        assert_eq!(offsets(&d), [11, 12]);
        let d = run(&bytes, &params(13, KafkaIsolation::ReadUncommitted, &[])).unwrap();
        assert!(d.records.is_empty());
        assert_eq!(d.next_offset, Some(13));
    }

    #[test]
    fn timestamps_log_append_time_and_minus_one() {
        let mut b = batch(0, vec![rec(0, None, Some("a")), rec(1, None, Some("b"))]);
        b.attributes = 0x08;
        b.max_timestamp = 1_800_000_000_000;
        let d = run(&encode(&b), &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert!(d.records.iter().all(|r| r.timestamp_ms == Some(1_800_000_000_000)));
        // The type LogAppendTime with the maximum timestamp -1.
        b.max_timestamp = -1;
        let d = run(&encode(&b), &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert!(d.records.iter().all(|r| r.timestamp_ms.is_none()));
        // CreateTime: base -1 and delta 0 give -1, so no time.
        let mut b = batch(0, vec![rec(0, None, Some("a")), rec(1, None, Some("b"))]);
        b.base_timestamp = -1;
        b.records[0].timestamp_delta = 0;
        b.records[1].timestamp_delta = 5;
        let d = run(&encode(&b), &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert_eq!((d.records[0].timestamp_ms, d.records[1].timestamp_ms), (None, Some(4)));
    }

    #[test]
    fn a_wrong_crc_a_wrong_magic_and_bad_lengths_are_faults() {
        let p = params(0, KafkaIsolation::ReadCommitted, &[]);
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        b.bad_crc = true;
        assert_eq!(run(&encode(&b), &p), Err(BatchError::Bad("the CRC of a batch is wrong")));
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        b.magic = 1;
        assert_eq!(run(&encode(&b), &p), Err(BatchError::Bad("the magic of a batch is not 2")));
        b.magic = 0;
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A batch length below the header size, and a negative one.
        let good = encode(&batch(0, vec![rec(0, None, Some("a"))]));
        let mut low = good.clone();
        low[8..12].copy_from_slice(&10i32.to_be_bytes());
        assert_eq!(run(&low, &p), Err(BAD_LENGTH));
        let mut neg = good.clone();
        neg[8..12].copy_from_slice(&(-5i32).to_be_bytes());
        assert_eq!(run(&neg, &p), Err(BAD_LENGTH));
        // One flipped bit in the magic, the CRC or the checked part gives a fault. The leader epoch
        // (bytes 12 to 15) is the only field that the CRC does not cover.
        for i in 16..good.len() {
            let mut x = good.clone();
            x[i] ^= 0x01;
            let r = run(&x, &p);
            assert!(r.is_err(), "bit flip at {i} passed");
        }
    }

    #[test]
    fn bad_records_are_faults() {
        let p = params(0, KafkaIsolation::ReadCommitted, &[]);
        // A record count above the bytes.
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        b.record_count = Some(1_000_000);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        b.record_count = Some(-1);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A count below the records: bytes are left.
        b.record_count = Some(0);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A count above the records, but below the byte bound: the bytes end too early.
        let mut b = batch(0, vec![rec(0, None, Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"))]);
        b.record_count = Some(2);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A negative length of a key (-2), an offset delta above the batch, a negative header count.
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        let mut raw = Vec::new();
        let mut body = vec![0u8, 0, 0];
        crate::kafka::wire::put_varlong(&mut body, -2);
        body.extend([0, 0]);
        crate::kafka::wire::put_varlong(&mut raw, body.len() as i64);
        raw.extend(body);
        b.raw_payload = Some(raw);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        b.last_offset_delta = 0;
        b.records[0].offset_delta = 1;
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A varint of 11 bytes as the record length.
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        b.raw_payload = Some(vec![0x80; 11]);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A header with a null name.
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        let mut body = vec![0u8, 0, 0, 0, 0];
        crate::kafka::wire::put_varlong(&mut body, 1);
        crate::kafka::wire::put_varlong(&mut body, -1);
        crate::kafka::wire::put_varlong(&mut body, -1);
        let mut raw = Vec::new();
        crate::kafka::wire::put_varlong(&mut raw, body.len() as i64);
        raw.extend(body);
        b.raw_payload = Some(raw);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
    }

    #[test]
    fn a_cut_last_batch_is_ignored_and_a_cut_first_batch_is_a_fault() {
        let p = params(0, KafkaIsolation::ReadCommitted, &[]);
        let one = encode(&batch(0, vec![rec(0, None, Some("a"))]));
        let two = encode(&batch(1, vec![rec(0, None, Some("b"))]));
        let mut data = one.clone();
        data.extend(&two[..two.len() - 3]);
        let d = run(&data, &p).unwrap();
        assert_eq!((offsets(&d), d.next_offset), (vec![0], Some(1)));
        // Fewer than 12 bytes after a good batch.
        let mut data = one.clone();
        data.extend([0u8; 5]);
        assert_eq!(offsets(&run(&data, &p).unwrap()), [0]);
        // No batch at all, and an empty answer.
        assert_eq!(run(&one[..one.len() - 1], &p), Err(BatchError::Bad("the answer holds only a cut batch")));
        assert_eq!(run(&one[..5], &p), Err(BatchError::Bad("the answer holds only a cut batch")));
        let d = run(&[], &p).unwrap();
        assert_eq!((d.records.len(), d.next_offset), (0, None));
    }

    #[test]
    fn a_batch_above_max_batch_bytes_gives_the_limit_before_the_crc() {
        let big = "x".repeat(2000);
        let mut b = batch(0, vec![rec(0, None, Some(&big))]);
        b.bad_crc = true;
        let bytes = encode(&b);
        let mut p = params(0, KafkaIsolation::ReadCommitted, &[]);
        p.max_batch_bytes = 1000;
        assert_eq!(run(&bytes, &p), Err(BatchError::Limit(BatchLimit::MaxBatchBytes)));
        // The same size passes when the cap holds it.
        let ok = encode(&batch(0, vec![rec(0, None, Some(&big))]));
        p.max_batch_bytes = ok.len();
        assert_eq!(run(&ok, &p).unwrap().records.len(), 1);
        p.max_batch_bytes = ok.len() - 1;
        assert_eq!(run(&ok, &p), Err(BatchError::Limit(BatchLimit::MaxBatchBytes)));
    }

    #[test]
    fn control_batches_give_no_row_but_their_offsets_count() {
        let mut data = encode(&batch(0, vec![rec(0, None, Some("a")), rec(1, None, Some("b"))]));
        data.extend(control(2, -1, 1));
        let d = run(&data, &params(0, KafkaIsolation::ReadUncommitted, &[])).unwrap();
        assert_eq!(offsets(&d), [0, 1]);
        assert_eq!(d.next_offset, Some(3));
        let d = run(&data, &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert_eq!((offsets(&d), d.next_offset), (vec![0, 1], Some(3)));
    }

    fn transactional(base: i64, producer: i64, values: &[&str]) -> Vec<u8> {
        let recs = values.iter().enumerate().map(|(i, v)| rec(i as i32, None, Some(v))).collect();
        let mut b = batch(base, recs);
        b.attributes = 0x10;
        b.producer_id = producer;
        encode(&b)
    }

    #[test]
    fn read_committed_drops_the_aborted_transaction_and_keeps_the_committed_one() {
        // Offsets: 0-1 plain, 2-3 producer 7 (aborted), 4 abort marker, 5-6 producer 8 (committed), 7 commit marker.
        let mut data = encode(&batch(0, vec![rec(0, None, Some("p0")), rec(1, None, Some("p1"))]));
        data.extend(transactional(2, 7, &["a0", "a1"]));
        data.extend(control(4, 7, 0));
        data.extend(transactional(5, 8, &["c0", "c1"]));
        data.extend(control(7, 8, 1));
        let aborted = [AbortedTransaction { producer_id: 7, first_offset: 2 }];
        let d = run(&data, &params(0, KafkaIsolation::ReadCommitted, &aborted)).unwrap();
        assert_eq!(offsets(&d), [0, 1, 5, 6]);
        assert_eq!(d.next_offset, Some(8));
        // read_uncommitted keeps all the rows of the data.
        let d = run(&data, &params(0, KafkaIsolation::ReadUncommitted, &aborted)).unwrap();
        assert_eq!(offsets(&d), [0, 1, 2, 3, 5, 6]);
    }

    #[test]
    fn after_the_abort_marker_the_same_producer_can_commit_again() {
        let mut data = transactional(0, 7, &["a0"]);
        data.extend(control(1, 7, 0));
        data.extend(transactional(2, 7, &["b0"]));
        data.extend(control(3, 7, 1));
        let aborted = [AbortedTransaction { producer_id: 7, first_offset: 0 }];
        let d = run(&data, &params(0, KafkaIsolation::ReadCommitted, &aborted)).unwrap();
        assert_eq!(offsets(&d), [2]);
    }

    #[test]
    fn an_aborted_transaction_that_starts_after_the_batch_does_not_drop_it() {
        // The list says that producer 7 aborts from offset 10. The batch at offset 2 stays.
        let data = transactional(2, 7, &["a0"]);
        let aborted = [AbortedTransaction { producer_id: 7, first_offset: 10 }];
        let d = run(&data, &params(0, KafkaIsolation::ReadCommitted, &aborted)).unwrap();
        assert_eq!(offsets(&d), [2]);
    }

    #[test]
    fn the_aborted_list_is_sorted_by_first_offset_before_use() {
        let mut data = transactional(0, 1, &["x"]);
        data.extend(transactional(1, 2, &["y"]));
        let aborted = [
            AbortedTransaction { producer_id: 2, first_offset: 1 },
            AbortedTransaction { producer_id: 1, first_offset: 0 },
        ];
        let d = run(&data, &params(0, KafkaIsolation::ReadCommitted, &aborted)).unwrap();
        assert!(d.records.is_empty());
        assert_eq!(d.next_offset, Some(2));
    }

    #[test]
    fn a_bad_control_record_key_is_a_fault_under_read_committed() {
        let mut r = rec(0, None, Some("v"));
        r.key = Some(vec![0, 0]);
        let mut b = batch(0, vec![r]);
        b.attributes = 0x20 | 0x10;
        b.producer_id = 5;
        let p = params(0, KafkaIsolation::ReadCommitted, &[]);
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // Under read_uncommitted the control batch is skipped with no read of its key.
        let p = params(0, KafkaIsolation::ReadUncommitted, &[]);
        assert!(run(&encode(&b), &p).unwrap().records.is_empty());
    }

    #[test]
    fn a_compressed_batch_without_the_feature_names_its_codec() {
        for (bits, codec) in [(1, Codec::Gzip), (2, Codec::Snappy), (3, Codec::Lz4), (4, Codec::Zstd)] {
            let mut b = batch(0, vec![rec(0, None, Some("a"))]);
            b.attributes = bits;
            b.raw_payload = Some(vec![1, 2, 3]);
            let r = run(&encode(&b), &params(0, KafkaIsolation::ReadCommitted, &[]));
            if cfg!(feature = "kafka-codecs") {
                assert_eq!(r, Err(BatchError::Bad("a compressed batch is not valid")), "{codec:?}");
            } else {
                assert_eq!(r, Err(BatchError::CodecDisabled(codec)));
            }
        }
        // Another codec number is a fault of the format.
        let mut b = batch(0, vec![rec(0, None, Some("a"))]);
        b.attributes = 5;
        assert_eq!(
            run(&encode(&b), &params(0, KafkaIsolation::ReadCommitted, &[])),
            Err(BatchError::Bad("the codec of a batch is unknown"))
        );
    }

    /// The two records of `compressed_batch`, as the bytes of the record format.
    #[cfg(feature = "kafka-codecs")]
    const PAYLOAD: &str = "12000000026b04763000100002020104763100";
    #[cfg(feature = "kafka-codecs")]
    const PAYLOAD_GZIP: &str = "1f8b08000000000002ff1362606060ca662933601060606262642933640000bbab8da713000000";
    #[cfg(feature = "kafka-codecs")]
    const PAYLOAD_ZSTD: &str = "28b52ffd045899000012000000026b04763000100002020104763100ded98a3e";

    #[cfg(feature = "kafka-codecs")]
    const GZIP_BOMB: &str = "1f8b08000000000002ffedc13101000000c2a0f54f6d0d0fa00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000008057037d9511d4a0860100";

    #[cfg(feature = "kafka-codecs")]
    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[cfg(feature = "kafka-codecs")]
    fn compressed_batch(bits: i16, payload: &str) -> Vec<u8> {
        let mut b = batch(40, vec![rec(0, Some("k"), Some("v0")), rec(1, None, Some("v1"))]);
        b.attributes = bits;
        b.raw_payload = Some(unhex(payload));
        encode(&b)
    }

    #[cfg(feature = "kafka-codecs")]
    #[test]
    fn kf14_a_gzip_batch_and_a_zstd_batch_give_the_records_of_a_plain_batch() {
        let plain = encode(&batch(40, vec![rec(0, Some("k"), Some("v0")), rec(1, None, Some("v1"))]));
        let want = run(&plain, &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert_eq!(unhex(PAYLOAD).len(), 19);
        for (bits, payload) in [(1, PAYLOAD_GZIP), (4, PAYLOAD_ZSTD)] {
            let bytes = compressed_batch(bits, payload);
            let got = run(&bytes, &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
            assert_eq!(got.records, want.records, "codec {bits}");
            assert_eq!(got.next_offset, Some(42));
            // The decoded size is the size of the record bytes.
            assert_eq!(got.decoded_bytes, 19);
        }
    }

    #[cfg(feature = "kafka-codecs")]
    #[test]
    fn kf14_the_decompressed_size_has_two_caps() {
        let bytes = compressed_batch(1, PAYLOAD_GZIP);
        let p = params(0, KafkaIsolation::ReadCommitted, &[]);
        // `max_fetch_bytes`: the room left for decompressed batches is below 19 bytes.
        let mut budget = 18;
        assert_eq!(decode_partition(&bytes, &p, &mut budget), Err(BatchError::Limit(BatchLimit::MaxFetchBytes)));
        let mut budget = 19;
        assert!(decode_partition(&bytes, &p, &mut budget).is_ok());
        assert_eq!(budget, 0);
        // `max_batch_bytes`: a gzip bomb of 100,000 zero bytes in a batch of 200 bytes. The batch is
        // below the cap of 5,000 bytes, and the output of the decompression reaches it.
        let mut b = batch(0, vec![rec(0, None, Some("x"))]);
        b.attributes = 1;
        b.raw_payload = Some(unhex(GZIP_BOMB));
        let mut tight = p;
        tight.max_batch_bytes = 5000;
        assert_eq!(run(&encode(&b), &tight), Err(BatchError::Limit(BatchLimit::MaxBatchBytes)));
    }

    #[test]
    fn many_records_across_batches_keep_their_order() {
        let mut data = Vec::new();
        for i in 0..50i64 {
            data.extend(encode(&batch(i * 2, vec![rec(0, None, Some("a")), rec(1, None, Some("b"))])));
        }
        let d = run(&data, &params(0, KafkaIsolation::ReadCommitted, &[])).unwrap();
        assert_eq!(d.records.len(), 100);
        assert_eq!(offsets(&d), (0..100).collect::<Vec<_>>());
        assert_eq!(d.next_offset, Some(100));
    }

    #[test]
    fn the_decoder_holds_the_records_of_one_batch_at_a_time() {
        // Five batches of one record of 1,500 bytes each. The cap of a batch is 2,000 bytes. The sum of the
        // records, 7,500 bytes, is above 2 x the cap.
        let value = "v".repeat(1500);
        let mut data = Vec::new();
        for i in 0..5 {
            data.extend(encode(&batch(i, vec![rec(0, None, Some(&value))])));
        }
        let mut p = params(0, KafkaIsolation::ReadCommitted, &[]);
        p.max_batch_bytes = 2000;
        let mut budget = u64::MAX;
        let mut decoder = PartitionDecoder::new(&data, p);
        let mut total = 0;
        let mut batches = 0;
        while let Some(mut batch) = decoder.next_batch(&mut budget).unwrap() {
            // Only one record exists now: the caller gives it away before the next call.
            let mut in_batch = 0;
            while let Some(record) = batch.next_record().unwrap() {
                in_batch += 1;
                total += record.value.as_ref().map_or(0, Vec::len);
            }
            assert_eq!(in_batch, 1);
            batches += 1;
        }
        assert_eq!((batches, total, decoder.next_offset()), (5, 7500, Some(5)));
        // The peak counts the struct of the record and its bytes. It is below `max_batch_bytes`.
        assert!(decoder.peak_record_bytes() >= 1500 + std::mem::size_of::<KafkaRecord>());
        assert!(decoder.peak_record_bytes() <= p.max_batch_bytes);
        // The function that keeps all the records holds the whole sum: it is not for the plans.
        let mut budget = u64::MAX;
        let all = decode_partition(&data, &p, &mut budget).unwrap();
        let held: usize = all.records.iter().map(|r| r.value.as_ref().map_or(0, Vec::len)).sum();
        assert_eq!(held, 7500);
        assert!(held > 2 * p.max_batch_bytes);
        // After the end, the decoder gives `None` again.
        assert!(decoder.next_batch(&mut budget).unwrap().is_none());
    }

    /// The structures that the decoder holds for one record: the struct, the headers and the bytes.
    fn structure_bytes(r: &KafkaRecord) -> usize {
        std::mem::size_of::<KafkaRecord>()
            + r.key.as_ref().map_or(0, Vec::len)
            + r.value.as_ref().map_or(0, Vec::len)
            + r.headers.len() * std::mem::size_of::<KafkaHeader>()
            + r.headers.iter().map(|h| h.name.len() + h.value.as_ref().map_or(0, Vec::len)).sum::<usize>()
    }

    #[test]
    fn l2_03_140000_tiny_records_stay_within_twice_max_batch_bytes() {
        // A batch of 140,000 records of 1 byte: about 1.6 MB on the wire. A `KafkaRecord` takes more than
        // 100 bytes, so the structures of the whole batch are about 9 times the batch.
        let records: Vec<R> = (0..140_000).map(|i| rec(i, None, Some("v"))).collect();
        let bytes = encode(&batch(0, records));
        let mut p = params(0, KafkaIsolation::ReadUncommitted, &[]);
        p.max_batch_bytes = 2 << 20;
        assert!(bytes.len() < p.max_batch_bytes);
        let mut budget = u64::MAX;
        let mut decoder = PartitionDecoder::new(&bytes, p);
        let (mut count, mut held) = (0, 0);
        while let Some(mut batch) = decoder.next_batch(&mut budget).unwrap() {
            // One record exists at a time: the structures of the record are the peak.
            while let Some(record) = batch.next_record().unwrap() {
                count += 1;
                held = held.max(structure_bytes(&record));
            }
        }
        assert_eq!(count, 140_000);
        assert!(held <= 2 * p.max_batch_bytes, "the structures of a batch hold {held} bytes");
        assert!(decoder.peak_record_bytes() <= 2 * p.max_batch_bytes);
        // The counter of the decoder counts the struct of the record too.
        assert!(decoder.peak_record_bytes() >= std::mem::size_of::<KafkaRecord>());
    }

    #[test]
    fn l2_03_a_record_with_500000_empty_headers_is_refused_before_its_headers_are_built() {
        // The record has 1 MB on the wire. Its 500,000 headers take 24 MB as structures.
        let mut r = rec(0, None, Some("v"));
        r.headers = (0..500_000).map(|_| (Vec::new(), None)).collect();
        let bytes = encode(&batch(0, vec![r]));
        let mut p = params(0, KafkaIsolation::ReadUncommitted, &[]);
        p.max_batch_bytes = 2 << 20;
        assert!(bytes.len() < p.max_batch_bytes);
        assert_eq!(run(&bytes, &p), Err(BatchError::Limit(BatchLimit::MaxBatchBytes)));
        // A record with a few headers still decodes.
        let mut r = rec(0, None, Some("v"));
        r.headers = (0..100).map(|_| (b"h".to_vec(), Some(b"v".to_vec()))).collect();
        assert_eq!(run(&encode(&batch(0, vec![r])), &p).unwrap().records[0].headers.len(), 100);
    }

    #[test]
    fn l2_04_the_offset_deltas_of_a_batch_increase_and_the_count_fits_the_offsets() {
        let mut p = params(0, KafkaIsolation::ReadUncommitted, &[]);
        p.max_batch_bytes = 4 << 20;
        // 140,000 records at one offset: the offsets of the batch cannot hold them.
        let records: Vec<R> = (0..140_000).map(|_| rec(0, None, Some("v"))).collect();
        assert!(matches!(run(&encode(&batch(5, records)), &p), Err(BatchError::Bad(_))));
        // A delta that repeats, and a delta that goes down.
        for deltas in [[0, 2, 2], [0, 2, 1], [1, 0, 2]] {
            let records: Vec<R> = deltas.iter().map(|d| rec(*d, None, Some("v"))).collect();
            let mut b = batch(5, records);
            b.last_offset_delta = 2;
            assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))), "{deltas:?}");
        }
        // More records than offsets: three records for the offsets 0 and 1.
        let mut b = batch(5, vec![rec(0, None, Some("a")), rec(1, None, Some("b")), rec(1, None, Some("c"))]);
        b.last_offset_delta = 1;
        assert!(matches!(run(&encode(&b), &p), Err(BatchError::Bad(_))));
        // A compacted batch has gaps in its deltas: it passes, with a first delta above 0 too.
        let mut b = batch(5, vec![rec(0, None, Some("a")), rec(3, None, Some("b")), rec(7, None, Some("c"))]);
        b.last_offset_delta = 9;
        let d = run(&encode(&b), &p).unwrap();
        assert_eq!((offsets(&d), d.next_offset), (vec![5, 8, 12], Some(15)));
        let mut b = batch(5, vec![rec(4, None, Some("a"))]);
        b.last_offset_delta = 4;
        assert_eq!(offsets(&run(&encode(&b), &p).unwrap()), [9]);
        // Records that fill every offset pass: the count equals the last delta plus 1.
        let records: Vec<R> = (0..10).map(|i| rec(i, None, Some("v"))).collect();
        assert_eq!(run(&encode(&batch(0, records)), &p).unwrap().records.len(), 10);
    }

    #[test]
    fn varint_bytes_helper_matches_the_reader() {
        assert_eq!(varint_bytes(300), [0xac, 0x02]);
    }
}

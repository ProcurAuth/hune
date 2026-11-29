// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `kafka_wire_decode` (16.16, 8c.5, 8c.6, 8c.4).
//!
//! The first byte of the input selects a reader, and the rest is its input.
//!
//! - 0 to 8: the decoder of one answer of the nine requests of 8c.5, in the order of `API_KEYS`.
//! - 9: the record batch decoder. The next byte holds the isolation level (bit 0), a count of aborted
//!   transactions (bits 1 and 2), and the codec test (bit 3). Then come two bytes for the fetch offset,
//!   four bytes for each aborted transaction, and the bytes of the batches.
//! - 10: the Fetch answer decoder, and the batch decoder on the record bytes of each partition.
//! - 11: the SCRAM client, with the first and the last message of a server, split at the first byte 0.
//! - 12: the primitive reader of the wire codec: varints, strings, byte blocks and arrays.
//!
//! Property: no input makes a reader panic, a reader gives the same result in two runs, and a bad
//! count never makes a large allocation. The batch decoder obeys its contract: no record below the fetch
//! offset, each record has the partition of the call, and the budget of decompressed bytes only goes down.
//! The reader of one record at a time gives the same records as the function that keeps all of them, and its
//! peak of decoded structures stays at or below twice the cap of a batch.
//! With the feature `kafka-codecs`, the batch decoder also runs the decompressors.
#![no_main]

use hune_source::kafka_api as api;
use hune_source::kafka_batch::{DecodeParams, PartitionDecoder, decode_partition};
use hune_source::kafka_sasl::{ScramClient, ScramHash};
use hune_source::kafka_wire::Reader;
use hune_source::{KafkaIsolation, KAFKA_API_KEYS};
use libfuzzer_sys::fuzz_target;

/// The cap of a batch in the fuzz run: small, so that a bomb ends at once.
const MAX_BATCH_BYTES: usize = 1 << 20;

fn batches(rest: &[u8], flags: u8, aborted: &[api::AbortedTransaction], fetch_offset: i64) {
    let isolation = if flags & 1 == 1 { KafkaIsolation::ReadCommitted } else { KafkaIsolation::ReadUncommitted };
    let params = DecodeParams { partition: 7, fetch_offset, isolation, aborted, max_batch_bytes: MAX_BATCH_BYTES };
    let mut budget = 4 << 20;
    let first = decode_partition(rest, &params, &mut budget);
    let mut again_budget = 4 << 20;
    let again = decode_partition(rest, &params, &mut again_budget);
    assert_eq!(format!("{first:?}"), format!("{again:?}"), "the batch decoder is not deterministic");
    assert_eq!(budget, again_budget);
    assert!(budget <= 4 << 20, "the budget grew");
    // The plan reads the batches one at a time: it gives the same records as the function that keeps all.
    let mut stream_budget = 4 << 20;
    let mut decoder = PartitionDecoder::new(rest, params);
    let mut streamed = Vec::new();
    let mut streamed_ok = true;
    'stream: loop {
        match decoder.next_batch(&mut stream_budget) {
            Ok(Some(mut batch)) => loop {
                match batch.next_record() {
                    Ok(Some(record)) => streamed.push(record),
                    Ok(None) => break,
                    Err(_) => {
                        streamed_ok = false;
                        break 'stream;
                    }
                }
            },
            Ok(None) => break,
            Err(_) => {
                streamed_ok = false;
                break;
            }
        }
    }
    // One record exists at a time: the peak of the structures of a record stays at or below twice the cap.
    assert!(decoder.peak_record_bytes() <= 2 * MAX_BATCH_BYTES, "a record holds more than twice the cap");
    assert_eq!(streamed_ok, first.is_ok(), "the stream and the full decoder disagree");
    if let Ok(decoded) = &first {
        assert_eq!(decoded.records, streamed);
        assert_eq!(decoded.next_offset, decoder.next_offset());
    }
    if let Ok(decoded) = first {
        for r in &decoded.records {
            assert!(r.offset >= fetch_offset, "a record below the fetch offset");
            assert_eq!(r.partition, 7);
        }
        assert_eq!(decoded.decoded_bytes, (4u64 << 20) - budget);
    }
}

fn scram(rest: &[u8]) {
    let split = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
    let (first, last) = rest.split_at(split);
    // A count of iterations above 10,000 makes the key derivation slow: the run skips such an input.
    if let Ok(text) = std::str::from_utf8(first) {
        if let Some(count) = text.split("i=").nth(1) {
            let digits: String = count.chars().take_while(char::is_ascii_digit).collect();
            if digits.parse::<u64>().map_or(false, |n| n > 10_000) {
                return;
            }
        }
    }
    let (mut client, _) = ScramClient::with_nonce(ScramHash::Sha256, "user", "pencil", "abc".to_owned());
    if client.client_final(first).is_ok() {
        let _ = client.verify_server_final(last.get(1..).unwrap_or(&[]));
    }
}

fn reader(rest: &[u8]) {
    let Some((ops, data)) = rest.split_first() else { return };
    let mut r = Reader::new(data);
    for i in 0..8 {
        let before = r.remaining();
        let ok = match (ops >> (i % 8) ^ i) % 9 {
            0 => r.i8().is_ok(),
            1 => r.i16().is_ok(),
            2 => r.i32().is_ok(),
            3 => r.i64().is_ok(),
            4 => r.string().is_ok(),
            5 => r.nullable_bytes().is_ok(),
            6 => r.array_len(4).is_ok(),
            7 => r.varlong().is_ok(),
            _ => r.varint().is_ok(),
        };
        assert!(r.remaining() <= before);
        if !ok {
            break;
        }
    }
}

/// The partitions that a request asked for: the topic of the seeds, with four partitions. The decoders of
/// ListOffsets, Fetch and OffsetFetch refuse a pair that was not asked.
fn asked_fetch() -> Vec<api::FetchPartition> {
    (0..4).map(|partition| api::FetchPartition { topic: "orders".to_owned(), partition, fetch_offset: 0, max_bytes: 1 }).collect()
}

fuzz_target!(|data: &[u8]| {
    let Some((mode, rest)) = data.split_first() else {
        return;
    };
    assert_eq!(KAFKA_API_KEYS.len(), 9);
    match mode % 13 {
        0 => assert_eq!(format!("{:?}", api::decode_api_versions(rest)), format!("{:?}", api::decode_api_versions(rest))),
        1 => assert_eq!(format!("{:?}", api::decode_sasl_handshake(rest)), format!("{:?}", api::decode_sasl_handshake(rest))),
        2 => assert_eq!(
            format!("{:?}", api::decode_sasl_authenticate(rest)),
            format!("{:?}", api::decode_sasl_authenticate(rest))
        ),
        3 => assert_eq!(format!("{:?}", api::decode_metadata(rest)), format!("{:?}", api::decode_metadata(rest))),
        4 => {
            let asked: Vec<(String, i32, i64)> = (0..4).map(|p| ("orders".to_owned(), p, -1)).collect();
            assert_eq!(
                format!("{:?}", api::decode_list_offsets(rest, &asked)),
                format!("{:?}", api::decode_list_offsets(rest, &asked))
            );
        }
        5 => {
            let asked = asked_fetch();
            assert_eq!(format!("{:?}", api::decode_fetch(rest, &asked)), format!("{:?}", api::decode_fetch(rest, &asked)));
        }
        6 => assert_eq!(
            format!("{:?}", api::decode_find_coordinator(rest)),
            format!("{:?}", api::decode_find_coordinator(rest))
        ),
        7 => {
            let asked = vec![("orders".to_owned(), vec![0, 1, 2, 3])];
            assert_eq!(
                format!("{:?}", api::decode_offset_fetch(rest, &asked)),
                format!("{:?}", api::decode_offset_fetch(rest, &asked))
            );
        }
        8 => assert_eq!(
            format!("{:?}", api::decode_describe_groups(rest)),
            format!("{:?}", api::decode_describe_groups(rest))
        ),
        9 => {
            // flags, fetch offset (2 bytes), aborted transactions (4 bytes each), then the batches.
            let Some((flags, rest)) = rest.split_first() else { return };
            let Some((offset, rest)) = rest.split_first_chunk::<2>() else { return };
            let count = usize::from((flags >> 1) & 3);
            let mut aborted = Vec::new();
            let mut tail = rest;
            for _ in 0..count {
                let Some((pair, next)) = tail.split_first_chunk::<4>() else { break };
                aborted.push(api::AbortedTransaction {
                    producer_id: i64::from(i16::from_be_bytes([pair[0], pair[1]])),
                    first_offset: i64::from(i16::from_be_bytes([pair[2], pair[3]])),
                });
                tail = next;
            }
            batches(tail, *flags, &aborted, i64::from(i16::from_be_bytes(*offset)));
        }
        10 => {
            if let Ok((_, wire)) = api::decode_fetch(rest, &asked_fetch()) {
                for p in &wire.partitions {
                    if let Some(bytes) = p.records {
                        batches(bytes, 1, &p.aborted, 0);
                    }
                }
            }
        }
        11 => scram(rest),
        _ => reader(rest),
    }
});

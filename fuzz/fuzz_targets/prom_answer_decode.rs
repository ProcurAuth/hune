// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `prom_answer_decode` (16.16, 7.57, 7.58, 8d.6, 8d.11).
//!
//! The input has an 8-byte header and then the body of an answer.
//!
//! - Byte 0, bits 0 to 2: the reader. 0 is a range plan, 1 a range plan with the marks of 7.58, 2 an instant plan,
//!   3 `label_names()`, 4 `label_values`, 5 the probe P0, 6 the probe P1 and 7 the probe P2.
//! - Byte 0, bits 3 and 4: the status. 0 and 3 give 200, 1 gives 400 and 2 gives 503.
//! - Byte 0, bit 5: the content type is `text/plain` when it is set, else `application/json`.
//! - Bytes 1 and 2: `max_rows`. Bytes 3 and 4: `max_series`. Bytes 5 to 7: `max_result_bytes`. All are little endian.
//!
//! Properties: no input makes a reader panic. A reader gives the same result in two runs. A frame obeys the
//! caps: its rows are at most `max_rows`, its bytes are at most `max_result_bytes`, and its memory is a small
//! multiple of the bytes that the count counts. A fault names the caps that the input gave. A frame gives valid
//! JSON, and each column of `values` has `rows` items.
#![no_main]

use hune_core::frame::FrameStats;
use hune_core::prom::plan::{InstantPlan, LabelValuesPlan, LabelsPlan, RangePlan};
use hune_core::prom::{
    AnswerFault, FrameCaps, PromPlan, check_buildinfo, check_flags, check_vector_one, decode_frame,
};
use libfuzzer_sys::fuzz_target;

fn plan(kind: u8) -> PromPlan {
    match kind {
        0 | 1 => PromPlan::Range(RangePlan {
            query: "up".into(),
            start_ms: 0,
            end_ms: 600_000,
            step_ms: 60_000,
            marks: kind == 1,
        }),
        2 => PromPlan::Instant(InstantPlan { query: "up".into(), time_ms: 1_794_212_000_000, interval_ms: 15_000 }),
        3 => PromPlan::LabelNames(LabelsPlan { start_ms: 0, end_ms: 1 }),
        _ => PromPlan::LabelValues(LabelValuesPlan { label: "job".into(), selector: None, start_ms: 0, end_ms: 1 }),
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((head, body)) = data.split_at_checked(8) else {
        return;
    };
    let kind = head[0] & 7;
    let status = match (head[0] >> 3) & 3 {
        1 => 400,
        2 => 503,
        _ => 200,
    };
    let content_type = if head[0] & 0x20 != 0 { "text/plain" } else { "application/json" };
    let caps = FrameCaps {
        max_rows: u64::from(u16::from_le_bytes([head[1], head[2]])),
        max_series: u64::from(u16::from_le_bytes([head[3], head[4]])),
        max_result_bytes: u64::from(head[5]) | u64::from(head[6]) << 8 | u64::from(head[7]) << 16,
    };
    match kind {
        5 => {
            let first = check_buildinfo(status, Some(content_type), body);
            assert_eq!(first, check_buildinfo(status, Some(content_type), body));
            if let Ok(version) = first {
                assert!((1..=64).contains(&version.len()));
            }
        }
        6 => {
            let first = check_vector_one(status, Some(content_type), body);
            assert_eq!(first, check_vector_one(status, Some(content_type), body));
        }
        7 => {
            let first = check_flags(status, Some(content_type), body);
            assert_eq!(first, check_flags(status, Some(content_type), body));
        }
        _ => {
            let plan = plan(kind);
            let stats = FrameStats { elapsed_ms: 1, ..FrameStats::default() };
            let run = || decode_frame(&plan, status, Some(content_type), body, &caps, "q".into(), stats);
            let first = run();
            assert_eq!(first, run());
            match first {
                Ok(frame) => {
                    assert_eq!(status, 200);
                    assert!(frame.rows as u64 <= caps.max_rows);
                    let bytes = frame.stats.result_bytes.expect("the count of bytes");
                    assert!(bytes <= caps.max_result_bytes);
                    assert!(frame.stats.read_rows.is_none() && frame.stats.read_bytes.is_none());
                    // The memory of the frame follows the count: each cell counts its text and 1 more.
                    assert!(frame.approx_bytes() as u64 <= 8 * bytes + 2 * body.len() as u64 + 1024);
                    let json = frame.to_json();
                    let value: serde_json::Value = match serde_json::from_str(&json) {
                        Ok(v) => v,
                        // A number such as `1e999` is valid JSON that serde_json does not read as a double.
                        Err(e) if e.to_string().starts_with("number out of range") => return,
                        Err(e) => panic!("the frame JSON does not parse: {e}"),
                    };
                    let columns = value["columns"].as_array().expect("columns");
                    let values = value["values"].as_array().expect("values");
                    assert_eq!(columns.len(), values.len());
                    for column in values {
                        assert_eq!(column.as_array().expect("a column").len(), frame.rows);
                    }
                }
                Err(AnswerFault::Rows { effective }) => assert_eq!(effective, caps.max_rows),
                Err(AnswerFault::Series { count }) => assert!(count > caps.max_series),
                Err(AnswerFault::ServerError { status: s, error_type, message }) => {
                    assert_eq!(s, status);
                    assert_ne!(status, 200);
                    assert!(message.is_none_or(|m| m.len() <= 1000 && !m.contains('\n')));
                    assert!(error_type.is_none_or(|t| (1..=32).contains(&t.len())));
                }
                Err(AnswerFault::Status { status: s }) => assert_eq!(s, status),
                Err(AnswerFault::Warnings { message }) => assert!(message.len() <= 1000 && !message.contains('\n')),
                Err(AnswerFault::BadResponse { message }) => assert!(message.is_ascii() && !message.is_empty()),
                Err(
                    AnswerFault::ResultBytes
                    | AnswerFault::NativeHistogram
                    | AnswerFault::NotUtf8
                    | AnswerFault::LabelNames,
                ) => {}
            }
        }
    }
});

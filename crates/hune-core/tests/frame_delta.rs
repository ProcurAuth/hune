// SPDX-License-Identifier: MIT OR Apache-2.0
//! The delta codec of a column (7.16a): the vectors of FE-208 that the front end reads too, and a round trip on random columns.

use hune_core::frame::Kind;
use hune_core::frame_delta::{decode_cells, encode_cells};
use serde_json::Value;

const VECTORS: &str = include_str!("../../../tests/frontend/vectors/FE-208-frame-delta.json");

fn kind(name: &str) -> Kind {
    match name {
        "time" => Kind::Time,
        "number" => Kind::Number,
        "number_text" => Kind::NumberText,
        "text" => Kind::Text,
        other => panic!("kind {other}"),
    }
}

fn cells(v: &Value) -> Vec<Option<String>> {
    v.as_array().unwrap().iter().map(|c| c.as_str().map(str::to_owned)).collect()
}

fn refs(v: &[Option<String>]) -> Vec<Option<&str>> {
    v.iter().map(|c| c.as_deref()).collect()
}

#[test]
fn the_vectors_of_fe_208() {
    let doc: Value = serde_json::from_str(VECTORS).unwrap();
    let list = doc["vectors"].as_array().unwrap();
    assert!(list.len() >= 12);
    for v in list {
        let name = v["name"].as_str().unwrap();
        let k = kind(v["kind"].as_str().unwrap());
        let plain = cells(&v["plain"]);
        let got = encode_cells(k, &refs(&plain));
        if v["coded"].is_null() {
            assert_eq!(got, None, "{name}: the column stays plain");
        } else {
            let coded = cells(&v["coded"]);
            assert_eq!(got.as_ref(), Some(&coded), "{name}: the coded cells");
            let back = decode_cells(k, &refs(&coded)).unwrap();
            assert_eq!(back, plain, "{name}: the decoder gives the plain cells back");
        }
    }
}

/// A small generator with a fixed seed: the test needs no crate.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

#[test]
fn a_random_column_comes_back_exactly_or_stays_plain() {
    let mut rng = Lcg(7);
    let mut coded_columns = 0;
    for round in 0..2000 {
        let scale = (rng.next() % 4) as usize;
        let n = 4 + (rng.next() % 40) as usize;
        let base = rng.next() % 2_000_000_000;
        let step = 1 + rng.next() % 5000;
        let mut cur = base as i64;
        let texts: Vec<Option<String>> = (0..n)
            .map(|_| {
                if rng.next().is_multiple_of(11) {
                    return None;
                }
                cur += (rng.next() % (2 * step)) as i64 - step as i64;
                let digits = format!("{:0>width$}", cur.unsigned_abs(), width = scale + 1);
                let (int, frac) = digits.split_at(digits.len() - scale);
                let sign = if cur < 0 { "-" } else { "" };
                Some(if scale == 0 { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") })
            })
            .collect();
        for k in [Kind::Time, Kind::Number, Kind::NumberText] {
            let plain = refs(&texts);
            let Some(coded) = encode_cells(k, &plain) else { continue };
            coded_columns += 1;
            let back = decode_cells(k, &refs(&coded)).unwrap();
            for (a, b) in texts.iter().zip(&back) {
                match (a, b) {
                    (None, None) => {}
                    (Some(a), Some(b)) if k == Kind::NumberText => assert_eq!(a, b, "round {round}"),
                    (Some(a), Some(b)) => {
                        assert_eq!(a.parse::<f64>().unwrap(), b.parse::<f64>().unwrap(), "round {round}: {a} {b}")
                    }
                    other => panic!("round {round}: {other:?}"),
                }
            }
        }
    }
    assert!(coded_columns > 500, "the generator makes columns that the codec codes: {coded_columns}");
}

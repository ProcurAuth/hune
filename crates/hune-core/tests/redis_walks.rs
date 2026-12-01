// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bounded sets of the walks (7.85, 7.86), the counting of the result (8f.7) and the overflow rules: the
//! row `R + 1`, the count of bytes of each row, the set of `count`, and the order of the faults.

mod redis_common;

use std::collections::BTreeSet;

use hune_core::frame::FrameStats;
use hune_core::redis::pattern::{KeyPattern, PatternUse};
use hune_core::redis::plan::HashField;
use hune_core::redis::{
    BuildFault, CountSet, FrameCaps, HashFieldType, HashScanBuilder, Key, KeyColumn, KeyReplies, KeyRowsBuilder,
    ListBuilder, ListRange, ScanKeys, SetBuilder, SlowlogBuilder, SlowlogEntry, ValueMode, ZSetBuilder,
    hash_fields_frame,
};
use redis_common::*;

fn caps(rows: u64, bytes: u64) -> FrameCaps {
    FrameCaps { max_rows: rows, max_result_bytes: bytes, rows_from_ceiling: false }
}

fn stats() -> FrameStats {
    FrameStats::default()
}

fn key(text: &str) -> Key {
    lists().check(text.as_bytes(), false).unwrap()
}

fn pattern() -> KeyPattern {
    KeyPattern::parse("hb:*", PatternUse::Keys).unwrap()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ---- the set of a walk ----

/// The model of the set: the first `n` different keys in byte order.
fn model(items: &[String], n: usize) -> Vec<String> {
    let set: BTreeSet<&String> = items.iter().collect();
    set.into_iter().take(n).cloned().collect()
}

#[test]
fn the_set_keeps_the_smallest_keys_in_byte_order() {
    let l = lists();
    let p = pattern();
    let mut rng = Rng(7);
    for case in 0..400 {
        let distinct = 1 + rng.below(40);
        let limit = 1 + rng.below(45) as u64;
        let r = limit + rng.below(5) as u64; // R is not below the limit: no overflow.
        // The walk gives each key one time or more, in any order.
        let mut items: Vec<String> = (0..distinct).map(|i| format!("hb:{:03}{}", rng.below(60), i % 3)).collect();
        for _ in 0..rng.below(30) {
            let again = items[rng.below(items.len())].clone();
            items.push(again);
        }
        for i in (1..items.len()).rev() {
            items.swap(i, rng.below(i + 1));
        }
        let mut set = ScanKeys::new(&l, &p, limit, caps(r, 1 << 20));
        for it in &items {
            set.offer(it.clone().into_bytes()).unwrap_or_else(|e| panic!("case {case}: {e:?}"));
        }
        let got: Vec<String> =
            set.into_keys().iter().map(|k| String::from_utf8(k.as_bytes().to_vec()).unwrap()).collect();
        assert_eq!(got, model(&items, limit as usize), "case {case}, limit {limit}");
        assert!(got.windows(2).all(|w| w[0] < w[1]));
    }
}

#[test]
fn the_set_drops_a_key_above_the_largest_key_of_a_full_set_at_once() {
    let l = lists();
    let mut set = ScanKeys::new(&l, &pattern(), 2, caps(10, 1 << 20));
    for k in ["hb:5", "hb:3", "hb:9", "hb:4", "hb:1", "hb:3"] {
        set.offer(k.as_bytes().to_vec()).unwrap();
        assert!(set.len() <= 2);
    }
    let keys: Vec<Vec<u8>> = set.into_keys().iter().map(|k| k.as_bytes().to_vec()).collect();
    assert_eq!(keys, [b"hb:1".to_vec(), b"hb:3".to_vec()]);
}

#[test]
fn the_row_r_plus_1_is_the_overflow() {
    let l = lists();
    let keys: Vec<String> = (0..20).map(|i| format!("hb:{i:02}")).collect();
    // limit above R: the set holds R + 1 keys at most, and the key number R + 1 is the overflow.
    for (limit, r) in [(100u64, 5u64), (6, 5), (1_000_000_000, 19), (20, 19)] {
        let mut set = ScanKeys::new(&l, &pattern(), limit, caps(r, 1 << 20));
        let mut n = 0u64;
        let mut fault = None;
        for k in &keys {
            match set.offer(k.clone().into_bytes()) {
                Ok(()) => n += 1,
                Err(e) => {
                    fault = Some(e);
                    break;
                }
            }
        }
        assert_eq!(n, r, "limit {limit}, R {r}");
        assert_eq!(fault, Some(BuildFault::RowLimit { effective: r, from_ceiling: false }), "limit {limit}, R {r}");
    }
    // A key that the set holds already is no new key: no overflow.
    let mut set = ScanKeys::new(&l, &pattern(), 100, caps(3, 1 << 20));
    for k in ["hb:1", "hb:2", "hb:3", "hb:1", "hb:2", "hb:3", "hb:3"] {
        set.offer(k.as_bytes().to_vec()).unwrap();
    }
    assert!(set.offer(b"hb:4".to_vec()).is_err());
    // limit not above R: never an overflow, whatever the number of keys.
    for (limit, r) in [(5u64, 5u64), (3, 5), (1, 1)] {
        let mut set = ScanKeys::new(&l, &pattern(), limit, caps(r, 1 << 20));
        for i in 0..500 {
            set.offer(format!("hb:{:03}", 499 - i).into_bytes()).unwrap();
        }
        assert_eq!(set.len() as u64, limit);
    }
    // The ceiling: the fault says where R comes from.
    let mut set = ScanKeys::new(
        &l,
        &pattern(),
        10,
        FrameCaps { max_rows: 1, max_result_bytes: 1 << 20, rows_from_ceiling: true },
    );
    set.offer(b"hb:1".to_vec()).unwrap();
    assert_eq!(set.offer(b"hb:2".to_vec()), Err(BuildFault::RowLimit { effective: 1, from_ceiling: true }));
}

#[test]
fn a_key_outside_the_prefix_or_not_utf8_is_refused_without_the_key() {
    let l = lists();
    let mut set = ScanKeys::new(&l, &pattern(), 10, caps(10, 1 << 20));
    match set.offer(b"zz:secret-key".to_vec()) {
        Err(BuildFault::BadReply { message }) => {
            assert!(message.contains("hb:*") && !message.contains("secret"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    match set.offer(b"hb:\xff-secret".to_vec()) {
        Err(BuildFault::DecodeFault { message }) => {
            assert_eq!(message, "A key of the pattern hb:* is not valid UTF-8 in the query scan.");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(set.offer(b"".to_vec()), Err(BuildFault::BadReply { .. })));
    // The prefix pattern of a pattern with a longer prefix.
    let narrow = KeyPattern::parse("rpc:ban:*", PatternUse::Keys).unwrap();
    let mut set = ScanKeys::new(&l, &narrow, 10, caps(10, 1 << 20));
    assert!(matches!(set.offer(b"rpc:token:1".to_vec()), Err(BuildFault::BadReply { .. })));
    set.offer(b"rpc:ban:1".to_vec()).unwrap();
    // A redacted key is a key of the set, marked as redacted.
    let tok = KeyPattern::parse("rpc:token:*", PatternUse::Keys).unwrap();
    let mut set = ScanKeys::new(&l, &tok, 10, caps(10, 1 << 20));
    set.offer(b"rpc:token:1".to_vec()).unwrap();
    assert!(set.into_keys()[0].is_redacted());
}

/// The set of a walk of SCAN bounds its memory: a key longer than `MAX_KEY_BYTES` is a `query_error` that names
/// the pattern, and the set counts each key plus 64 bytes against `max_result_bytes` (7.85, L2-04). Before the
/// fix, 200 keys of 1 MiB under a cap of 1 MiB made a set of 200 MiB.
#[test]
fn the_set_of_scan_bounds_the_length_of_a_key_and_its_bytes() {
    let l = lists();
    let mut set = ScanKeys::new(&l, &pattern(), 1_000, caps(1_000, 1 << 20));
    let huge = |i: usize| {
        let mut k = format!("hb:{i:03}").into_bytes();
        k.resize(1 << 20, b'x');
        k
    };
    match set.offer(huge(0)) {
        Err(BuildFault::DecodeFault { message }) => {
            assert_eq!(message, "A key of the pattern hb:* has more than 1024 bytes in the query scan.");
        }
        other => panic!("{other:?}"),
    }
    // The longest key passes, one byte more does not; the set of count has the same rule.
    let mut set = ScanKeys::new(&l, &pattern(), 1_000, caps(1_000, 1 << 20));
    let mut k = b"hb:".to_vec();
    k.resize(1_024, b'y');
    set.offer(k.clone()).unwrap();
    k.push(b'y');
    assert!(matches!(set.offer(k.clone()), Err(BuildFault::DecodeFault { .. })));
    assert!(matches!(CountSet::new(&l, &pattern(), 1 << 20).offer(k), Err(BuildFault::DecodeFault { .. })));
    // 2,000 keys of 1,000 bytes: (1,000 + 64) x 2,000 bytes are above 1 MiB.
    let mut set = ScanKeys::new(&l, &pattern(), 100_000, caps(100_000, 1 << 20));
    let mut fault = None;
    for i in 0..2_000 {
        let mut k = format!("hb:{i:05}").into_bytes();
        k.resize(1_000, b'z');
        if let Err(e) = set.offer(k) {
            fault = Some((i, e));
            break;
        }
    }
    let (at, e) = fault.expect("the set stops at max_result_bytes");
    assert_eq!(e, BuildFault::ByteLimit);
    assert_eq!(at, (1 << 20) / 1_064, "the key that takes the count above the cap");
    // The exact count: a key of 4 bytes counts 68 bytes.
    let mut set = ScanKeys::new(&l, &pattern(), 10, caps(10, 68 * 2));
    set.offer(b"hb:a".to_vec()).unwrap();
    set.offer(b"hb:b".to_vec()).unwrap();
    assert_eq!(set.offer(b"hb:c".to_vec()), Err(BuildFault::ByteLimit));
    // A key that leaves a full set gives its bytes back: a set of `limit` keys never stops on bytes alone.
    let mut set = ScanKeys::new(&l, &pattern(), 2, caps(10, 68 * 2));
    for k in ["hb:z", "hb:y", "hb:x", "hb:a", "hb:b"] {
        set.offer(k.as_bytes().to_vec()).unwrap();
    }
    assert_eq!(set.into_keys().len(), 2);
}

// ---- the set of count ----

#[test]
fn the_set_of_count_counts_a_key_one_time_and_bounds_its_size() {
    let l = lists();
    let mut set = CountSet::new(&l, &pattern(), 1 << 20);
    for k in ["hb:a", "hb:b", "hb:a", "hb:", "hb:b"] {
        set.offer(k.as_bytes().to_vec()).unwrap();
    }
    assert_eq!(set.count(), 3);
    // The size: the bytes of the keys plus 64 for each key.
    assert_eq!(set.size(), (4 + 64) * 2 + (3 + 64));
    // The cap: exactly the size is valid, and one byte less is the fault.
    let exact = (4 + 64) * 2 + (3 + 64);
    for (cap, ok) in [(exact, true), (exact - 1, false)] {
        let mut set = CountSet::new(&l, &pattern(), cap);
        let mut r = Ok(());
        for k in ["hb:a", "hb:b", "hb:"] {
            r = r.and(set.offer(k.as_bytes().to_vec()));
        }
        assert_eq!(r.is_ok(), ok, "cap {cap}");
        if !ok {
            assert_eq!(r, Err(BuildFault::ByteLimit));
        }
    }
    // A key that the set holds does not add to the size.
    let mut set = CountSet::new(&l, &pattern(), 68);
    set.offer(b"hb:a".to_vec()).unwrap();
    for _ in 0..10 {
        set.offer(b"hb:a".to_vec()).unwrap();
    }
    assert!(matches!(set.offer(b"hb:b".to_vec()), Err(BuildFault::ByteLimit)));
    // The checks of the keys of a walk.
    let mut set = CountSet::new(&l, &pattern(), 1 << 20);
    assert!(matches!(set.offer(b"zz".to_vec()), Err(BuildFault::BadReply { .. })));
    match set.offer(b"hb:\xff".to_vec()) {
        Err(BuildFault::DecodeFault { message }) => {
            assert!(message.contains("hb:*") && message.contains("count"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

// ---- the count of bytes of the rows ----

/// The count of a row of the plain cells: 64, and for each cell its length plus 1.
fn cost(cells: &[usize]) -> u64 {
    64 + cells.iter().map(|n| *n as u64 + 1).sum::<u64>()
}

#[test]
fn the_count_of_a_row_of_get() {
    use KeyColumn::*;
    let k = key("hb:abc");
    let replies = |value: &'static [u8]| KeyReplies {
        key: &k,
        type_reply: Some(b"string"),
        pttl: Some(1500),
        value: Some(value),
    };
    // key `"hb:abc"` = 8, type `"string"` = 8, ttl `1500` = 4, value, redacted `false` = 5.
    let value = "a\"b\\c\n\u{1}é"; // 2 quote marks + a, \", b, \\, c, \n, \u0001, é(2 bytes)
    let value_len = 2 + 1 + 2 + 1 + 2 + 1 + 2 + 6 + 2;
    let want = cost(&[8, 8, 4, value_len, 5]);
    let cols = [Key, Type, TtlMs, Value, Redacted];
    let mut b = KeyRowsBuilder::new(&cols, Some(ValueMode::Text), false, caps(10, want));
    b.push(replies(value.as_bytes())).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(f.stats.result_bytes, Some(want));
    // The frame text has exactly these cell lengths.
    let json = f.to_json();
    assert!(json.contains(r#"["a\"b\\c\n\u0001é"]"#), "{json}");
    // One byte less is the fault, and the fault comes with no frame.
    let mut b = KeyRowsBuilder::new(&cols, Some(ValueMode::Text), false, caps(10, want - 1));
    assert_eq!(b.push(replies(value.as_bytes())), Err(BuildFault::ByteLimit));
    // base64: 4 bytes of text for 3 bytes, plus the quotes.
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Base64), false, caps(10, cost(&[2 + 8])));
    b.push(replies(&[1, 2, 3, 4, 5])).unwrap();
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Base64), false, caps(10, cost(&[2 + 8]) - 1));
    assert_eq!(b.push(replies(&[1, 2, 3, 4, 5])), Err(BuildFault::ByteLimit));
    // A null counts 4, a redacted value is a null.
    let t = key("rpc:token:1");
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), false, caps(10, cost(&[4])));
    b.push(KeyReplies { key: &t, type_reply: Some(b"string"), pttl: None, value: None }).unwrap();
}

#[test]
fn the_check_runs_after_each_row_and_the_total_counts() {
    use KeyColumn::*;
    let (a, b2, c) = (key("hb:a"), key("hb:b"), key("hb:c"));
    fn row(k: &hune_core::redis::Key) -> KeyReplies<'_> {
        KeyReplies { key: k, type_reply: Some(b"none"), pttl: Some(-2), value: None }
    }
    // Each row: key 6, null 4: 64 + 7 + 5 = 76.
    let one = cost(&[6, 4]);
    assert_eq!(one, 76);
    let mut b = KeyRowsBuilder::new(&[Key, TtlMs], None, false, caps(10, 2 * one));
    b.push(row(&a)).unwrap();
    b.push(row(&b2)).unwrap();
    assert_eq!(b.push(row(&c)), Err(BuildFault::ByteLimit));
    // The rows come before the bytes: the row R + 1 is the fault of the rows.
    let mut b = KeyRowsBuilder::new(&[Key, TtlMs], None, false, caps(2, 1_000_000));
    b.push(row(&a)).unwrap();
    b.push(row(&b2)).unwrap();
    assert_eq!(b.push(row(&c)), Err(BuildFault::RowLimit { effective: 2, from_ceiling: false }));
    // When both caps break, the fault of the rows wins.
    let mut b = KeyRowsBuilder::new(&[Key, TtlMs], None, false, caps(1, one));
    b.push(row(&a)).unwrap();
    assert_eq!(b.push(row(&b2)), Err(BuildFault::RowLimit { effective: 1, from_ceiling: false }));
    // The frame of two rows reports the total.
    let mut b = KeyRowsBuilder::new(&[Key, TtlMs], None, false, caps(10, 1_000));
    b.push(row(&a)).unwrap();
    b.push(row(&b2)).unwrap();
    assert_eq!(b.finish("q".into(), stats()).unwrap().stats.result_bytes, Some(2 * one));
}

#[test]
fn the_decode_check_comes_before_the_row_and_the_byte_checks() {
    let k = key("hb:a");
    let bad = KeyReplies { key: &k, type_reply: Some(b"string"), pttl: None, value: Some(b"\xff") };
    let mut b = KeyRowsBuilder::new(&[KeyColumn::Value], Some(ValueMode::Text), false, caps(0, 0));
    assert!(matches!(b.push(bad), Err(BuildFault::DecodeFault { .. })));
    let mut b = ListBuilder::new(&k, ListRange::First(1), ValueMode::Text, 1, caps(0, 0));
    assert!(matches!(b.push(b"\xff"), Err(BuildFault::DecodeFault { .. })));
    let mut b = ListBuilder::new(&k, ListRange::First(1), ValueMode::Text, 1, caps(0, 0));
    assert_eq!(b.push(b"ok"), Err(BuildFault::RowLimit { effective: 0, from_ceiling: false }));
}

#[test]
fn the_row_cap_of_each_builder() {
    let k = key("hb:x");
    let c = caps(2, 1 << 20);
    let rows_fault = BuildFault::RowLimit { effective: 2, from_ceiling: false };
    let mut b = ListBuilder::new(&k, ListRange::First(9), ValueMode::Text, 3, c);
    b.push(b"a").unwrap();
    b.push(b"b").unwrap();
    assert_eq!(b.push(b"c"), Err(rows_fault.clone()));
    let mut b = ZSetBuilder::new(&k, ValueMode::Text, c);
    b.push(b"a", b"1").unwrap();
    b.push(b"b", b"2").unwrap();
    assert_eq!(b.push(b"c", b"3"), Err(rows_fault.clone()));
    let mut b = SlowlogBuilder::new(c);
    let e = SlowlogEntry::from_reply(1, 1, 1, Some(b"get")).unwrap();
    b.push(&e).unwrap();
    b.push(&e).unwrap();
    assert_eq!(b.push(&e), Err(rows_fault.clone()));
    // hash and set: the walk with a limit above R.
    let mut b = HashScanBuilder::new(&k, 100, ValueMode::Text, c);
    b.offer(b"a".to_vec(), b"1".to_vec()).unwrap();
    b.offer(b"b".to_vec(), b"1".to_vec()).unwrap();
    assert_eq!(b.offer(b"c".to_vec(), b"1".to_vec()), Err(rows_fault.clone()));
    let mut b = SetBuilder::new(&k, 100, ValueMode::Text, c);
    b.offer(b"a".to_vec()).unwrap();
    b.offer(b"b".to_vec()).unwrap();
    assert_eq!(b.offer(b"c".to_vec()), Err(rows_fault.clone()));
    // The same walk with a limit of 2: the set keeps two members and no fault.
    let mut b = SetBuilder::new(&k, 2, ValueMode::Text, c);
    for m in ["d", "c", "b", "a", "e"] {
        b.offer(m.as_bytes().to_vec()).unwrap();
    }
    assert_eq!(b.finish("q".into(), stats()).unwrap().rows, 2);
    // `hash` with fields has one row, so R = 0 is a fault.
    let f = HashField { field: "a".into(), field_type: HashFieldType::Text };
    assert_eq!(
        hash_fields_frame(&k, &[f], &[Some(b"v")], caps(0, 1 << 20), "q".into(), stats()).unwrap_err(),
        BuildFault::RowLimit { effective: 0, from_ceiling: false }
    );
}

#[test]
fn the_count_of_the_sets_of_hash_and_set_is_the_count_of_the_frame() {
    let k = key("hb:x");
    // hash: row = 64 + field cell + 1 + value cell + 1.
    let want = cost(&[3, 6]); // `"ab"` is 4, `"x\"y"` is 6: here the field is `a` (3) and the value `x"y` (6)
    let mut b = HashScanBuilder::new(&k, 10, ValueMode::Text, caps(10, want));
    b.offer(b"a".to_vec(), b"x\"y".to_vec()).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(f.stats.result_bytes, Some(want));
    let mut b = HashScanBuilder::new(&k, 10, ValueMode::Text, caps(10, want - 1));
    assert_eq!(b.offer(b"a".to_vec(), b"x\"y".to_vec()), Err(BuildFault::ByteLimit));
    // set: the member `a\n` is 5 bytes in the frame.
    let want = cost(&[5]);
    let mut b = SetBuilder::new(&k, 10, ValueMode::Text, caps(10, want));
    b.offer(b"a\n".to_vec()).unwrap();
    assert_eq!(b.finish("q".into(), stats()).unwrap().stats.result_bytes, Some(want));
    let mut b = SetBuilder::new(&k, 10, ValueMode::Text, caps(10, want - 1));
    assert_eq!(b.offer(b"a\n".to_vec()), Err(BuildFault::ByteLimit));
    // An evicted entry gives its bytes back: a limit of 1 with the room of one row.
    let one = cost(&[2 + 4]);
    let mut b = SetBuilder::new(&k, 1, ValueMode::Text, caps(10, one));
    for m in ["zzzz", "yyyy", "xxxx", "aaaa"] {
        b.offer(m.as_bytes().to_vec()).unwrap();
    }
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(cells_of(&f), r#"["aaaa"]"#);
    assert_eq!(f.stats.result_bytes, Some(one));
}

fn cells_of(f: &hune_core::frame::Frame) -> String {
    use hune_core::frame::FrameValue;
    let items: Vec<String> = f.columns[0]
        .values()
        .map(|v| match v {
            FrameValue::Text(t) => serde_json::to_string(t).unwrap(),
            other => format!("{other:?}"),
        })
        .collect();
    format!("[{}]", items.join(","))
}

#[test]
fn a_long_value_is_refused_before_its_text_exists() {
    // A value of 8 MiB with a room of 1 KiB: the fault comes from the length. The memory of the test stays low.
    let k = key("hb:x");
    let big = vec![b'a'; 8 << 20];
    let mut b = ListBuilder::new(&k, ListRange::First(1), ValueMode::Text, 1, caps(10, 1_024));
    assert_eq!(b.push(&big), Err(BuildFault::ByteLimit));
    let mut b = ListBuilder::new(&k, ListRange::First(1), ValueMode::Base64, 1, caps(10, 1_024));
    assert_eq!(b.push(&big), Err(BuildFault::ByteLimit));
    let mut b = ZSetBuilder::new(&k, ValueMode::Base64, caps(10, 1_024));
    assert_eq!(b.push(&big, b"1"), Err(BuildFault::ByteLimit));
}

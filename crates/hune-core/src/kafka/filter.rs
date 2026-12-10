// SPDX-License-Identifier: MIT OR Apache-2.0
//! The filter of a query `messages` (7.42). It runs on each record of the range.
//!
//! - A match on bytes compares the bytes of the key, the value or a header with the bytes of the
//!   operand. It decodes nothing.
//! - A match on JSON reads the value at a pointer. The caller decodes the value one time into a
//!   [`JsonDoc`] and gives it to every condition.
//! - `ne` is `eq` that does not hold. A key, value or header that the record does not have matches no operator except `ne` and
//!   `exists: false`.
//! - A record with two headers of one name holds when one of them matches. `ne` and `exists: false` hold
//!   when no header of this name matches `eq` or exists.
//! - `in` with no item holds for no record. Numbers compare as doubles. Texts compare as bytes.
//! - [`CompiledFilter`] makes each `in` a set one time. A record then costs one lookup for each value and
//!   each condition: 340,000 headers and 1,000 items cost 340,000 lookups.
//! - The search of `contains` is linear in the size of the haystack and of the operand.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::kafka::jsondoc::{JsonDoc, JsonKind, JsonRef};
use crate::kafka::plan::{BytesMatch, Filter, JsonMatch, JsonScalar, Pointer};
use crate::kafka::record::KafkaRecord;

/// Tells if a record holds the filter (7.42).
///
/// `value_json` is the decoded value of the record. The caller gives it for a query with `"value":
/// "json"` and a record that has a value. A `field` condition finds no value when it is `None`.
///
/// The call makes the sets of the `in` operands for this one call. A caller that tests many records
/// makes one [`CompiledFilter`] and uses it for each record.
pub fn filter_holds(filter: &Filter, record: &KafkaRecord, value_json: Option<&JsonDoc>) -> bool {
    CompiledFilter::new(filter).holds(record, value_json)
}

/// A filter with each `in` made a set. A record costs one lookup for each value and each condition, not
/// one comparison for each item (7.42).
#[derive(Debug, Clone)]
pub struct CompiledFilter {
    node: Node,
}

#[derive(Debug, Clone)]
enum Node {
    And(Vec<Node>),
    Or(Vec<Node>),
    Not(Box<Node>),
    Key(BytesCond),
    Value(BytesCond),
    Header { name: Vec<u8>, cond: BytesCond },
    Field { pointer: Pointer, cond: JsonCond },
}

/// A match on bytes. The `in` is a set.
#[derive(Debug, Clone)]
enum BytesCond {
    In(HashSet<Vec<u8>>),
    Other(BytesMatch),
}

/// A match on JSON. The `in` is a set.
#[derive(Debug, Clone)]
enum JsonCond {
    In(ScalarSet),
    Other(JsonMatch),
}

/// The operands of a JSON `in`, by type. A number is in the set as its bits, with -0 as 0.
#[derive(Debug, Clone, Default)]
struct ScalarSet {
    null: bool,
    has_true: bool,
    has_false: bool,
    numbers: HashSet<u64>,
    strings: HashSet<String>,
}

fn number_bits(n: f64) -> u64 {
    if n == 0.0 { 0.0f64.to_bits() } else { n.to_bits() }
}

impl ScalarSet {
    fn new(items: &[JsonScalar]) -> ScalarSet {
        let mut set = ScalarSet::default();
        for item in items {
            match item {
                JsonScalar::Null => set.null = true,
                JsonScalar::Bool(true) => set.has_true = true,
                JsonScalar::Bool(false) => set.has_false = true,
                // A number that is not a number equals no value.
                JsonScalar::Number(n) if n.is_nan() => {}
                JsonScalar::Number(n) => {
                    set.numbers.insert(number_bits(*n));
                }
                JsonScalar::String(t) => {
                    set.strings.insert(t.clone());
                }
            }
        }
        set
    }

    fn contains(&self, value: Option<&Decoded<'_>>) -> bool {
        match value {
            None | Some(Decoded::Other) => false,
            Some(Decoded::Null) => self.null,
            Some(Decoded::Bool(true)) => self.has_true,
            Some(Decoded::Bool(false)) => self.has_false,
            Some(Decoded::Number(n)) => !n.is_nan() && self.numbers.contains(&number_bits(*n)),
            Some(Decoded::String(t)) => self.strings.contains(t.as_ref()),
        }
    }
}

impl CompiledFilter {
    /// Makes the sets of the `in` operands of a filter.
    pub fn new(filter: &Filter) -> CompiledFilter {
        CompiledFilter { node: Node::new(filter) }
    }

    /// Tells if a record holds the filter. The arguments are those of [`filter_holds`].
    pub fn holds(&self, record: &KafkaRecord, value_json: Option<&JsonDoc>) -> bool {
        self.node.holds(record, value_json)
    }
}

impl BytesCond {
    fn new(m: &BytesMatch) -> BytesCond {
        match m {
            BytesMatch::In(items) => BytesCond::In(items.iter().cloned().collect()),
            other => BytesCond::Other(other.clone()),
        }
    }
}

impl Node {
    fn new(filter: &Filter) -> Node {
        match filter {
            Filter::And(items) => Node::And(items.iter().map(Node::new).collect()),
            Filter::Or(items) => Node::Or(items.iter().map(Node::new).collect()),
            Filter::Not(inner) => Node::Not(Box::new(Node::new(inner))),
            Filter::Key(m) => Node::Key(BytesCond::new(m)),
            Filter::Value(m) => Node::Value(BytesCond::new(m)),
            Filter::Header { name, matcher } => Node::Header { name: name.clone(), cond: BytesCond::new(matcher) },
            Filter::Field { pointer, matcher } => Node::Field {
                pointer: pointer.clone(),
                cond: match matcher {
                    JsonMatch::In(items) => JsonCond::In(ScalarSet::new(items)),
                    other => JsonCond::Other(other.clone()),
                },
            },
        }
    }

    fn holds(&self, record: &KafkaRecord, value_json: Option<&JsonDoc>) -> bool {
        match self {
            Node::And(items) => items.iter().all(|f| f.holds(record, value_json)),
            Node::Or(items) => items.iter().any(|f| f.holds(record, value_json)),
            Node::Not(inner) => !inner.holds(record, value_json),
            Node::Key(c) => bytes_cond(c, record.key.as_deref()),
            Node::Value(c) => bytes_cond(c, record.value.as_deref()),
            Node::Header { name, cond } => header_cond(name, cond, record),
            Node::Field { pointer, cond } => {
                let found = value_json.and_then(|d| d.lookup(&pointer.steps));
                match cond {
                    // The found value is decoded one time: a string with an escape costs its size once.
                    JsonCond::In(set) => set.contains(decode(found).as_ref()),
                    JsonCond::Other(m) => json_match(m, found),
                }
            }
        }
    }
}

fn bytes_cond(c: &BytesCond, bytes: Option<&[u8]>) -> bool {
    match c {
        BytesCond::In(set) => bytes.is_some_and(|b| set.contains(b)),
        BytesCond::Other(m) => bytes_match(m, bytes),
    }
}

/// A match on the bytes of a key or a value. `None` is a record that has none. It does not handle `in`:
/// the sets of [`BytesCond`] do.
fn bytes_match(m: &BytesMatch, bytes: Option<&[u8]>) -> bool {
    match m {
        BytesMatch::Eq(op) => bytes == Some(op.as_slice()),
        BytesMatch::Ne(op) => bytes != Some(op.as_slice()),
        BytesMatch::In(_) => false,
        BytesMatch::Prefix(op) => bytes.is_some_and(|b| b.starts_with(op)),
        BytesMatch::Contains(op) => bytes.is_some_and(|b| contains(b, op)),
        BytesMatch::Exists(want) => bytes.is_some() == *want,
    }
}

fn header_cond(name: &[u8], c: &BytesCond, record: &KafkaRecord) -> bool {
    let mut same_name = record.headers.iter().filter(|h| h.name == name);
    match c {
        BytesCond::Other(BytesMatch::Exists(want)) => same_name.next().is_some() == *want,
        BytesCond::Other(BytesMatch::Ne(op)) => !same_name.any(|h| h.value.as_deref() == Some(op.as_slice())),
        other => same_name.any(|h| bytes_cond(other, h.value.as_deref())),
    }
}

/// Tells if `needle` is inside `haystack`. The search is linear (Knuth, Morris and Pratt). An empty
/// needle is inside each haystack.
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    // The table of the longest border of each prefix of the needle.
    let mut border = vec![0usize; needle.len()];
    let mut k = 0;
    for i in 1..needle.len() {
        while k > 0 && needle[i] != needle[k] {
            k = border[k - 1];
        }
        if needle[i] == needle[k] {
            k += 1;
        }
        border[i] = k;
    }
    let mut k = 0;
    for &c in haystack {
        while k > 0 && c != needle[k] {
            k = border[k - 1];
        }
        if c == needle[k] {
            k += 1;
            if k == needle.len() {
                return true;
            }
        }
    }
    false
}

/// A match on the JSON value that a pointer found. `None` is a pointer that found no value.
fn json_match(m: &JsonMatch, found: Option<JsonRef<'_>>) -> bool {
    match m {
        JsonMatch::Eq(op) => scalar_eq(op, decode(found).as_ref()),
        JsonMatch::Ne(op) => !scalar_eq(op, decode(found).as_ref()),
        // The `in` is a set: see [`ScalarSet`].
        JsonMatch::In(_) => false,
        JsonMatch::Prefix(op) => {
            found.and_then(|f| f.as_string()).is_some_and(|s| s.as_bytes().starts_with(op.as_bytes()))
        }
        JsonMatch::Contains(op) => {
            found.and_then(|f| f.as_string()).is_some_and(|s| contains(s.as_bytes(), op.as_bytes()))
        }
        JsonMatch::Exists(want) => found.is_some() == *want,
        JsonMatch::Gt(op) => number(found).is_some_and(|n| n > *op),
        JsonMatch::Gte(op) => number(found).is_some_and(|n| n >= *op),
        JsonMatch::Lt(op) => number(found).is_some_and(|n| n < *op),
        JsonMatch::Lte(op) => number(found).is_some_and(|n| n <= *op),
    }
}

fn number(found: Option<JsonRef<'_>>) -> Option<f64> {
    found.and_then(|f| f.as_f64())
}

/// A found value that is read one time, for the items of an `in`.
enum Decoded<'a> {
    Null,
    Bool(bool),
    Number(f64),
    String(Cow<'a, str>),
    /// An array or an object: it equals no scalar.
    Other,
}

/// Reads the found value. `None` is a pointer that found no value.
fn decode(found: Option<JsonRef<'_>>) -> Option<Decoded<'_>> {
    let f = found?;
    Some(match f.kind() {
        JsonKind::Null => Decoded::Null,
        JsonKind::Bool => Decoded::Bool(f.as_bool().unwrap_or(false)),
        JsonKind::Number => Decoded::Number(f.as_f64().unwrap_or(f64::NAN)),
        JsonKind::String => Decoded::String(f.as_string().unwrap_or(Cow::Borrowed(""))),
        JsonKind::Array | JsonKind::Object => Decoded::Other,
    })
}

/// `eq` of 7.42: the value has the type of the operand and the same value.
fn scalar_eq(op: &JsonScalar, value: Option<&Decoded<'_>>) -> bool {
    let Some(v) = value else { return false };
    match (op, v) {
        (JsonScalar::Null, Decoded::Null) => true,
        (JsonScalar::Bool(b), Decoded::Bool(x)) => b == x,
        (JsonScalar::Number(n), Decoded::Number(x)) => n == x,
        (JsonScalar::String(s), Decoded::String(x)) => x.as_bytes() == s.as_bytes(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kafka::record::KafkaHeader;

    #[test]
    fn l2_06_an_in_decodes_the_found_value_one_time() {
        use crate::kafka::plan::Pointer;
        // A string value of 1 MiB with one escape, and an `in` of 1,000 items.
        let value = format!("{{\"a\":\"{}\\n\"}}", "x".repeat(1 << 20));
        let doc = JsonDoc::parse(value.as_bytes()).unwrap();
        let record = KafkaRecord {
            partition: 0,
            offset: 0,
            timestamp_ms: None,
            key: None,
            value: Some(value.into_bytes()),
            headers: vec![],
        };
        let pointer = Pointer { text: "/a".to_owned(), steps: vec!["a".to_owned()] };
        let items: Vec<JsonScalar> = (0..1_000).map(|i| JsonScalar::String(format!("item{i}"))).collect();
        let before = crate::kafka::jsondoc::unescape_count();
        let filter = Filter::Field { pointer: pointer.clone(), matcher: JsonMatch::In(items) };
        assert!(!filter_holds(&filter, &record, Some(&doc)));
        assert_eq!(crate::kafka::jsondoc::unescape_count() - before, 1, "one decode for the whole list");
        // The result is the same as the result of `eq` for each item: the last item matches.
        let mut items: Vec<JsonScalar> = (0..1_000).map(|i| JsonScalar::String(format!("item{i}"))).collect();
        items.push(JsonScalar::String(format!("{}\n", "x".repeat(1 << 20))));
        let filter = Filter::Field { pointer, matcher: JsonMatch::In(items) };
        assert!(filter_holds(&filter, &record, Some(&doc)));
        // The other scalars and the missing value keep their rules.
        let none = Filter::Field {
            pointer: Pointer { text: "/b".to_owned(), steps: vec!["b".to_owned()] },
            matcher: JsonMatch::In(vec![JsonScalar::Null]),
        };
        assert!(!filter_holds(&none, &record, Some(&doc)));
    }

    /// 340,000 headers of one name and an `in` of 1,000 items: the cost of a record is the headers, not the
    /// headers times the items.
    #[test]
    fn v_02_timing_a_header_in_costs_the_headers_not_the_headers_times_the_items() {
        let headers: Vec<KafkaHeader> = (0..340_000)
            .map(|i| KafkaHeader { name: b"h".to_vec(), value: Some(format!("w{i:07}").into_bytes()) })
            .collect();
        let record = KafkaRecord { partition: 0, offset: 0, timestamp_ms: None, key: None, value: None, headers };
        let items: Vec<Vec<u8>> = (0..1_000).map(|i| format!("v{i:07}").into_bytes()).collect();
        let filter = Filter::Header { name: b"h".to_vec(), matcher: BytesMatch::In(items) };
        // The cost of an `in` of 1,000 items is compared with the cost of an `in` of 1 item on the same
        // record, so the check holds in a debug build and on a busy host. A search of each item for each
        // header costs about 1,000 times more; a set costs about the same.
        let one = Filter::Header { name: b"h".to_vec(), matcher: BytesMatch::In(vec![b"v0000000".to_vec()]) };
        let time = |f: &Filter| {
            let mut best = std::time::Duration::MAX;
            for _ in 0..3 {
                let started = std::time::Instant::now();
                assert!(!filter_holds(f, &record, None));
                best = best.min(started.elapsed());
            }
            best
        };
        let (spent_one, spent_many) = (time(&one), time(&filter));
        assert!(
            spent_many < spent_one * 20 + std::time::Duration::from_millis(50),
            "1,000 items took {spent_many:?}, 1 item took {spent_one:?}"
        );
        // The last header holds the last item: the result is the same as before.
        let mut r = record.clone();
        r.headers.push(KafkaHeader { name: b"h".to_vec(), value: Some(b"v0000999".to_vec()) });
        assert!(filter_holds(&filter, &r, None));
        // A header of another name never matches.
        r.headers.last_mut().unwrap().name = b"x".to_vec();
        assert!(!filter_holds(&filter, &r, None));
    }

    #[test]
    fn v_02_the_in_of_each_kind_keeps_its_rules() {
        use crate::kafka::plan::Pointer;
        let record = KafkaRecord {
            partition: 0,
            offset: 0,
            timestamp_ms: None,
            key: Some(b"k2".to_vec()),
            value: Some(br#"{"s":"b","n":-0.0,"t":true,"z":null,"o":{}}"#.to_vec()),
            headers: vec![],
        };
        let doc = JsonDoc::parse(record.value.as_deref().unwrap()).unwrap();
        let bytes = |items: &[&str]| BytesMatch::In(items.iter().map(|i| i.as_bytes().to_vec()).collect());
        assert!(filter_holds(&Filter::Key(bytes(&["k1", "k2"])), &record, None));
        assert!(!filter_holds(&Filter::Key(bytes(&["k1", "k3"])), &record, None));
        assert!(!filter_holds(&Filter::Key(bytes(&[])), &record, None));
        let field = |path: &str, items: Vec<JsonScalar>| Filter::Field {
            pointer: Pointer { text: format!("/{path}"), steps: vec![path.to_owned()] },
            matcher: JsonMatch::In(items),
        };
        let s = |t: &str| JsonScalar::String(t.to_owned());
        assert!(filter_holds(&field("s", vec![s("a"), s("b")]), &record, Some(&doc)));
        assert!(!filter_holds(&field("s", vec![s("a"), JsonScalar::Number(1.0)]), &record, Some(&doc)));
        // Numbers compare as doubles: -0 equals 0.
        assert!(filter_holds(&field("n", vec![JsonScalar::Number(0.0)]), &record, Some(&doc)));
        assert!(filter_holds(&field("t", vec![JsonScalar::Bool(true)]), &record, Some(&doc)));
        assert!(!filter_holds(&field("t", vec![JsonScalar::Bool(false), s("true")]), &record, Some(&doc)));
        assert!(filter_holds(&field("z", vec![JsonScalar::Null]), &record, Some(&doc)));
        assert!(!filter_holds(&field("z", vec![s("null")]), &record, Some(&doc)));
        assert!(!filter_holds(&field("o", vec![JsonScalar::Null, s("{}")]), &record, Some(&doc)));
        assert!(!filter_holds(&field("missing", vec![JsonScalar::Null]), &record, Some(&doc)));
    }

    #[test]
    fn linear_search() {
        assert!(contains(b"abcabd", b"abd"));
        assert!(contains(b"aaaaab", b"aaab"));
        assert!(contains(b"abc", b"abc"));
        assert!(contains(b"abc", b""));
        assert!(!contains(b"abc", b"abcd"));
        assert!(!contains(b"abababab", b"abb"));
        assert!(contains(b"xx\xff\x00y", b"\xff\x00"));
        assert!(!contains(b"", b"a"));
    }
}

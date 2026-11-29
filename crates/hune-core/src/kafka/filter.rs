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
//! - The search of `contains` is linear in the size of the haystack and of the operand.

use std::borrow::Cow;

use crate::kafka::jsondoc::{JsonDoc, JsonKind, JsonRef};
use crate::kafka::plan::{BytesMatch, Filter, JsonMatch, JsonScalar};
use crate::kafka::record::KafkaRecord;

/// Tells if a record holds the filter (7.42).
///
/// `value_json` is the decoded value of the record. The caller gives it for a query with `"value":
/// "json"` and a record that has a value. A `field` condition finds no value when it is `None`.
pub fn filter_holds(filter: &Filter, record: &KafkaRecord, value_json: Option<&JsonDoc>) -> bool {
    match filter {
        Filter::And(items) => items.iter().all(|f| filter_holds(f, record, value_json)),
        Filter::Or(items) => items.iter().any(|f| filter_holds(f, record, value_json)),
        Filter::Not(inner) => !filter_holds(inner, record, value_json),
        Filter::Key(m) => bytes_match(m, record.key.as_deref()),
        Filter::Value(m) => bytes_match(m, record.value.as_deref()),
        Filter::Header { name, matcher } => header_match(name, matcher, record),
        Filter::Field { pointer, matcher } => {
            let found = value_json.and_then(|d| d.lookup(&pointer.steps));
            json_match(matcher, found)
        }
    }
}

/// A match on the bytes of a key or a value. `None` is a record that has none.
fn bytes_match(m: &BytesMatch, bytes: Option<&[u8]>) -> bool {
    match m {
        BytesMatch::Eq(op) => bytes == Some(op.as_slice()),
        BytesMatch::Ne(op) => bytes != Some(op.as_slice()),
        BytesMatch::In(items) => bytes.is_some_and(|b| items.iter().any(|i| i.as_slice() == b)),
        BytesMatch::Prefix(op) => bytes.is_some_and(|b| b.starts_with(op)),
        BytesMatch::Contains(op) => bytes.is_some_and(|b| contains(b, op)),
        BytesMatch::Exists(want) => bytes.is_some() == *want,
    }
}

fn header_match(name: &[u8], m: &BytesMatch, record: &KafkaRecord) -> bool {
    let mut same_name = record.headers.iter().filter(|h| h.name == name);
    match m {
        BytesMatch::Exists(want) => same_name.next().is_some() == *want,
        BytesMatch::Ne(op) => !same_name.any(|h| h.value.as_deref() == Some(op.as_slice())),
        other => same_name.any(|h| bytes_match(other, h.value.as_deref())),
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
        JsonMatch::In(items) => {
            // The found value is decoded one time, before the loop: a string with an escape costs its
            // size once, not once for each item.
            let value = decode(found);
            items.iter().any(|op| scalar_eq(op, value.as_ref()))
        }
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

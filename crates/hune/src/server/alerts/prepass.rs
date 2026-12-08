// SPDX-License-Identifier: MIT OR Apache-2.0
//! The pre-pass of an alert document (27.9): the sources and the channels that the JSON text of the member `document`
//! names, read before the decision and before the validation. It builds no typed document.
//!
//! It collects three values, at each place where they occur:
//! 1. each member `source` of each object item of the top-level array `queries`, when it is a JSON string;
//! 2. the member `source` of an object member `lookup` of such an item, when it is a JSON string;
//! 3. each JSON string item of the array `channels` of each object item of the top-level array `notify`.
//!
//! It applies no parse limit, and it reads a member that occurs two times at both places: it never reads less than
//! the validator. A value of another type gives nothing. It keeps only the ids that the configuration declares, each
//! one time: the sources in the order of their first value, then the channels. The work is linear in the bytes.

use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::fmt;

/// The ids that the pre-pass found, before the filter of the declared ids.
#[derive(Debug, Default)]
struct Found {
    sources: Vec<String>,
    channels: Vec<String>,
}

/// What the pre-pass keeps: the declared sources and the declared channels that the document names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    /// The declared source ids, in the order of their first value.
    pub sources: Vec<String>,
    /// The declared channel names, in the order of their first value.
    pub channels: Vec<String>,
}

/// Runs the pre-pass on the bytes of the member `document`. The body passed its syntax check before (step 7 of 6.28),
/// so the bytes are one JSON value. Bytes that do not read give no id: the validation then gives its error.
pub fn prepass(document: &[u8], sources: &[&str], channels: &[&str]) -> Named {
    let mut found = Found::default();
    let mut de = serde_json::Deserializer::from_slice(document);
    // The document is a JSON value: a failure here only stops the collection, and the validation reports the fault.
    let _ = Any { found: &mut found, at: Place::Top }.deserialize(&mut de);
    let keep = |list: Vec<String>, declared: &[&str]| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in list {
            if declared.contains(&id.as_str()) && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    };
    Named { sources: keep(found.sources, sources), channels: keep(found.channels, channels) }
}

/// Runs the pre-pass on the bytes of the member `query` of the body of the route "run query" (30.12a). It reads the
/// member `source` of the query and, as the pre-pass of a document does, the member `source` of a member `lookup`. It
/// keeps the ids that the configuration declares, each one time, in the order of their first value.
pub fn prepass_query(query: &[u8], sources: &[&str]) -> Vec<String> {
    let mut found = Found::default();
    let mut de = serde_json::Deserializer::from_slice(query);
    let _ = Any { found: &mut found, at: Place::Query }.deserialize(&mut de);
    let mut out: Vec<String> = Vec::new();
    for id in found.sources {
        if sources.contains(&id.as_str()) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The place of a value in the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The document itself.
    Top,
    /// The array `queries`.
    Queries,
    /// An item of `queries`.
    Query,
    /// The member `source` of an item of `queries`, or of its `lookup`.
    Source,
    /// The member `lookup` of an item of `queries`.
    Lookup,
    /// The array `notify`.
    Notify,
    /// An item of `notify`.
    Step,
    /// The array `channels` of an item of `notify`.
    Channels,
    /// An item of `channels`.
    Channel,
    /// A value that names nothing.
    Other,
}

/// A value at a place: the visitor reads any JSON type, and only the expected type at the expected place gives an id.
struct Any<'a> {
    found: &'a mut Found,
    at: Place,
}

impl<'de> DeserializeSeed<'de> for Any<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        if self.at == Place::Other {
            d.deserialize_ignored_any(IgnoredAny).map(|_| ())
        } else {
            d.deserialize_any(self)
        }
    }
}

impl<'de> Visitor<'de> for Any<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<(), E> {
        match self.at {
            Place::Source => self.found.sources.push(v.to_owned()),
            Place::Channel => self.found.channels.push(v.to_owned()),
            _ => {}
        }
        Ok(())
    }

    fn visit_string<E: serde::de::Error>(self, v: String) -> Result<(), E> {
        self.visit_str(&v)
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let item = match self.at {
            Place::Queries => Place::Query,
            Place::Notify => Place::Step,
            Place::Channels => Place::Channel,
            _ => Place::Other,
        };
        while seq.next_element_seed(Any { found: &mut *self.found, at: item })?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            let at = match (self.at, key.as_str()) {
                (Place::Top, "queries") => Place::Queries,
                (Place::Top, "notify") => Place::Notify,
                (Place::Query, "source") | (Place::Lookup, "source") => Place::Source,
                (Place::Query, "lookup") => Place::Lookup,
                (Place::Step, "channels") => Place::Channels,
                _ => Place::Other,
            };
            map.next_value_seed(Any { found: &mut *self.found, at })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCES: &[&str] = &["prod", "logs", "metrics"];
    const CHANNELS: &[&str] = &["ops", "mail"];

    #[test]
    fn the_three_places_of_27_9() {
        let doc = br#"{"uid":"a","queries":[{"ref":"A","source":"logs","lookup":{"source":"prod"}},
            {"ref":"B","source":"logs"}],"notify":[{"after":"0m","channels":["mail","ops"]},{"channels":["ops"]}]}"#;
        let n = prepass(doc, SOURCES, CHANNELS);
        assert_eq!(n.sources, ["logs", "prod"]);
        assert_eq!(n.channels, ["mail", "ops"]);
    }

    #[test]
    fn a_query_alone_gives_its_source_and_the_source_of_its_lookup_each_one_time() {
        let query = br#"{"ref":"A","source":"logs","lookup":{"source":"prod"},"sql":["SELECT 1"]}"#;
        assert_eq!(prepass_query(query, SOURCES), ["logs", "prod"]);
        assert_eq!(prepass_query(br#"{"source":"secret-db"}"#, SOURCES), Vec::<String>::new());
        assert_eq!(prepass_query(br#"{"source":"prod","source":"prod"}"#, SOURCES), ["prod"]);
        // A body that is not a query gives nothing, and never a panic.
        assert!(prepass_query(b"[1,2", SOURCES).is_empty());
        assert!(prepass_query(br#"{"queries":[{"source":"prod"}]}"#, SOURCES).is_empty());
    }

    #[test]
    fn a_member_two_times_is_read_at_both_places() {
        let doc = br#"{"queries":[{"source":"prod","source":"logs"}],"queries":[{"source":"metrics"}],
            "notify":[{"channels":["ops"],"channels":["mail"]}]}"#;
        let n = prepass(doc, SOURCES, CHANNELS);
        assert_eq!(n.sources, ["prod", "logs", "metrics"]);
        assert_eq!(n.channels, ["ops", "mail"]);
    }

    #[test]
    fn an_undeclared_id_and_a_value_of_another_type_give_nothing() {
        let doc = br#"{"queries":[{"source":"secret-db"},{"source":7},"prod",{"source":{"x":"prod"}}],
            "notify":{"channels":["ops"]},"other":{"queries":[{"source":"prod"}]}}"#;
        let n = prepass(doc, SOURCES, CHANNELS);
        assert!(n.sources.is_empty(), "{n:?}");
        assert!(n.channels.is_empty(), "{n:?}");
        // A document that is not an object gives nothing, and the validation gives the error.
        assert_eq!(prepass(b"[1,2]", SOURCES, CHANNELS), Named::default());
        assert_eq!(prepass(b"\"x\"", SOURCES, CHANNELS), Named::default());
    }

    /// AL-X04: for each valid fixture of `tests/fixtures/alerts/`, the pre-pass gives the sources and the channels of
    /// the alert, and an id that the configuration does not declare never comes out.
    #[test]
    fn al_x04_the_pre_pass_of_each_valid_fixture() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/alerts");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            // The sub-directories hold the fixtures of the browser cases: they are not alert files.
            if !path.is_file() {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let Ok(alert) = hune_core::alert::class_s_write(&bytes, None) else { continue };
            count += 1;
            let sources: Vec<&str> = alert.sources();
            let channels: Vec<&str> = alert.channels().collect();
            let mut declared_sources = sources.clone();
            declared_sources.push("not-named");
            let mut declared_channels = channels.clone();
            declared_channels.push("not-named");
            let n = prepass(&bytes, &declared_sources, &declared_channels);
            assert_eq!(n.sources, sources, "{}", path.display());
            assert_eq!(n.channels, channels, "{}", path.display());
            // With no declared id, nothing comes out.
            assert_eq!(prepass(&bytes, &[], &[]), Named::default());
        }
        assert!(count > 0, "the fixture directory holds a valid alert");
    }

    #[test]
    fn no_parse_limit_applies() {
        let queries: Vec<String> = (0..40).map(|i| format!("{{\"source\":\"{}\"}}", SOURCES[i % 3])).collect();
        let channels: Vec<String> = (0..20).map(|i| format!("\"{}\"", CHANNELS[i % 2])).collect();
        let doc = format!(
            "{{\"queries\":[{}],\"notify\":[{{\"channels\":[{}]}},{{}},{{}},{{}},{{}},{{}}]}}",
            queries.join(","),
            channels.join(",")
        );
        let n = prepass(doc.as_bytes(), SOURCES, CHANNELS);
        assert_eq!(n.sources, ["prod", "logs", "metrics"]);
        assert_eq!(n.channels, ["ops", "mail"]);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The error map of a Redis source (8f.9).
//!
//! Hune maps an error by its class and its error prefix, never by a message. [`map_error`] gives the
//! [`Outcome`] of the table of 8f.9. `RedisSource` maps an outcome to a `SourceError` with the context of the
//! query. The texts are fixed English texts: they never hold a message of the server, a key or a value,
//! because the log lines `source.down` and `source.misconfigured` carry them.
//!
//! The class `Timeout` is the time `connect_timeout` of a new connection. It gives `Unavailable`, as 8f.4
//! says. The outcome [`Outcome::QueryTimeout`] is for the deadline of the query (8f.8): the plan makes it
//! when its own deadline passes, and this map never gives it.

use crate::redis::iface::{RedisError, RedisErrorClass, RedisLimit, ReplyCaps};

/// The prefixes that give `502 source_misconfigured` (8f.9).
pub const MISCONFIGURED_PREFIXES: [&str; 6] = ["WRONGPASS", "NOAUTH", "MOVED", "ASK", "CROSSSLOT", "CLUSTERDOWN"];

/// The prefixes that give `503 source_unavailable` (8f.9).
pub const UNAVAILABLE_PREFIXES: [&str; 4] = ["LOADING", "BUSY", "MASTERDOWN", "TRYAGAIN"];

/// The prefix that gives `502 source_access_denied` (8f.9).
pub const ACCESS_DENIED_PREFIX: &str = "NOPERM";

const LOGIN: &str = "The Redis server refused the login.";
const REDIRECT: &str = "The Redis server names another host: Hune supports one standalone server.";

/// What an error means for a query. Each item maps to one row of the table of 8f.9.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// `504 query_timeout`, or `403 ceiling_exceeded`: the deadline of 8f.8.
    QueryTimeout,
    /// `502 source_access_denied`: the prefix `NOPERM`.
    AccessDenied,
    /// `502 source_misconfigured`: the login, the certificate, the address or the probe. The reason is a
    /// fixed text.
    Misconfigured {
        /// The fixed reason.
        reason: &'static str,
    },
    /// `503 source_unavailable`.
    Unavailable,
    /// `502 source_bad_response`.
    BadResponse,
    /// `422 query_error`. The code is the prefix of the server, or `None` when the error has no prefix.
    QueryError {
        /// The member `redis_code`.
        redis_code: Option<String>,
    },
    /// `503 source_busy`: no new connection within the wait (8f.10).
    Busy,
    /// `422 query_limit`: the name of the key and its value.
    Limit {
        /// The name of the key of the configuration.
        name: &'static str,
        /// The value of the key.
        value: u64,
    },
}

/// The change of the state of the source that an outcome causes (8f.9, 8f.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// The state becomes `misconfigured`.
    Misconfigured,
    /// The state becomes `down`.
    Down,
}

impl Outcome {
    /// The fixed text of the outcome. It holds no byte of the server.
    pub fn message(&self) -> &'static str {
        match self {
            Outcome::QueryTimeout => "The query did not end before its deadline.",
            Outcome::AccessDenied => "The account of the source is not allowed to run a command of the query.",
            Outcome::Misconfigured { reason } => reason,
            Outcome::Unavailable => "The Redis server is not available.",
            Outcome::BadResponse => "The Redis server sent a reply that Hune cannot accept.",
            Outcome::QueryError { .. } => "The Redis server refused a command of the query.",
            Outcome::Busy => "The source opened its most new connections in this second: try again.",
            Outcome::Limit { .. } => "A limit of the source stopped the query.",
        }
    }

    /// The change of state that the outcome causes, if any. `source_misconfigured` and `source_unavailable`
    /// change the state of the source (8f.9).
    pub fn effect(&self) -> Option<Effect> {
        match self {
            Outcome::Misconfigured { .. } => Some(Effect::Misconfigured),
            Outcome::Unavailable => Some(Effect::Down),
            _ => None,
        }
    }
}

/// Gives the outcome of an error. `caps` are the caps of the call that failed: they give the value of the key
/// that a `Limit` names.
pub fn map_error(error: &RedisError, caps: &ReplyCaps) -> Outcome {
    match error.class {
        RedisErrorClass::Network | RedisErrorClass::Tls | RedisErrorClass::Timeout => Outcome::Unavailable,
        RedisErrorClass::Certificate => {
            Outcome::Misconfigured { reason: "The certificate of the Redis server failed the check." }
        }
        RedisErrorClass::Auth => Outcome::Misconfigured { reason: LOGIN },
        RedisErrorClass::Redirect => Outcome::Misconfigured {
            reason: "The Redis server names another host: Hune supports one standalone server.",
        },
        RedisErrorClass::Decode => Outcome::BadResponse,
        RedisErrorClass::Busy => Outcome::Busy,
        RedisErrorClass::Limit => {
            let limit = error.limit.unwrap_or(RedisLimit::MaxResultBytes);
            Outcome::Limit { name: limit.as_str(), value: caps.limit_value(limit) }
        }
        RedisErrorClass::Server => by_prefix(error.prefix.as_deref()),
    }
}

/// The outcome of an error reply, by its prefix.
fn by_prefix(prefix: Option<&str>) -> Outcome {
    match prefix {
        Some(ACCESS_DENIED_PREFIX) => Outcome::AccessDenied,
        Some("MOVED" | "ASK") => Outcome::Misconfigured { reason: REDIRECT },
        Some("WRONGPASS" | "NOAUTH") => Outcome::Misconfigured { reason: LOGIN },
        Some(p) if MISCONFIGURED_PREFIXES.contains(&p) => {
            Outcome::Misconfigured { reason: "The Redis server is not a standalone server." }
        }
        Some(p) if UNAVAILABLE_PREFIXES.contains(&p) => Outcome::Unavailable,
        other => Outcome::QueryError { redis_code: other.map(str::to_owned) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(class: RedisErrorClass, prefix: Option<&str>) -> RedisError {
        RedisError { class, prefix: prefix.map(str::to_owned), limit: None, detail: "x" }
    }

    /// The table of 8f.9, row by row.
    #[test]
    fn rd_error_map_follows_the_table_of_8f9() {
        let caps = ReplyCaps::data(1000, 100);
        let server = |p: Option<&str>| map_error(&err(RedisErrorClass::Server, p), &caps);
        assert_eq!(server(Some("NOPERM")), Outcome::AccessDenied);
        for p in ["WRONGPASS", "NOAUTH", "MOVED", "ASK", "CROSSSLOT", "CLUSTERDOWN"] {
            assert!(matches!(server(Some(p)), Outcome::Misconfigured { .. }), "{p}");
        }
        for p in ["LOADING", "BUSY", "MASTERDOWN", "TRYAGAIN"] {
            assert_eq!(server(Some(p)), Outcome::Unavailable, "{p}");
        }
        assert_eq!(server(Some("WRONGTYPE")), Outcome::QueryError { redis_code: Some("WRONGTYPE".into()) });
        assert_eq!(server(Some("ERR")), Outcome::QueryError { redis_code: Some("ERR".into()) });
        assert_eq!(server(Some("SOMETHING_NEW")), Outcome::QueryError { redis_code: Some("SOMETHING_NEW".into()) });
        assert_eq!(server(None), Outcome::QueryError { redis_code: None });
        let class = |c| map_error(&err(c, None), &caps);
        assert_eq!(class(RedisErrorClass::Network), Outcome::Unavailable);
        assert_eq!(class(RedisErrorClass::Tls), Outcome::Unavailable);
        assert_eq!(class(RedisErrorClass::Timeout), Outcome::Unavailable);
        assert!(matches!(class(RedisErrorClass::Certificate), Outcome::Misconfigured { .. }));
        assert!(matches!(class(RedisErrorClass::Auth), Outcome::Misconfigured { .. }));
        assert!(matches!(class(RedisErrorClass::Redirect), Outcome::Misconfigured { .. }));
        assert_eq!(class(RedisErrorClass::Decode), Outcome::BadResponse);
    }

    #[test]
    fn a_redirect_through_a_reply_gives_misconfigured() {
        let caps = ReplyCaps::control();
        for p in ["MOVED", "ASK"] {
            let e = RedisError::from_reply_prefix(Some(p.to_owned()));
            assert_eq!(e.class, RedisErrorClass::Redirect);
            assert!(matches!(map_error(&e, &caps), Outcome::Misconfigured { .. }));
        }
        let e = RedisError::from_reply_prefix(Some("WRONGTYPE".to_owned()));
        assert_eq!(e.class, RedisErrorClass::Server);
    }

    #[test]
    fn a_limit_names_its_key_and_its_value() {
        let caps = ReplyCaps::data(5_000, 700);
        let v = map_error(&RedisError::limit(RedisLimit::MaxValueBytes), &caps);
        assert_eq!(v, Outcome::Limit { name: "max_value_bytes", value: 700 });
        let r = map_error(&RedisError::limit(RedisLimit::MaxResultBytes), &caps);
        assert_eq!(r, Outcome::Limit { name: "max_result_bytes", value: 5_000 });
    }

    #[test]
    fn the_state_effects_are_misconfigured_and_down_only() {
        assert_eq!(Outcome::Unavailable.effect(), Some(Effect::Down));
        assert_eq!(Outcome::Misconfigured { reason: "x" }.effect(), Some(Effect::Misconfigured));
        for o in [
            Outcome::AccessDenied,
            Outcome::BadResponse,
            Outcome::QueryTimeout,
            Outcome::Busy,
            Outcome::QueryError { redis_code: None },
            Outcome::Limit { name: "max_result_bytes", value: 1 },
        ] {
            assert_eq!(o.effect(), None, "{o:?}");
        }
    }

    #[test]
    fn the_messages_hold_no_text_of_the_server() {
        // The error carries only a prefix and a fixed detail: no outcome can hold a message of the server.
        let e = RedisError::from_reply_prefix(Some("ERR".to_owned()));
        let o = map_error(&e, &ReplyCaps::control());
        assert!(!o.message().contains("ERR"));
    }
}

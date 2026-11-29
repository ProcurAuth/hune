// SPDX-License-Identifier: MIT OR Apache-2.0
//! The error map of a Kafka source (8c.9).
//!
//! Hune maps an error by its class and its Kafka error code, never by a message. [`classify`] puts a
//! [`KafkaError`] in a [`Group`]. [`map_error`] gives the [`SourceError`] of the table of 8c.9.
//! The messages are fixed English texts with the code, the topic and the partition when they apply.
//! They never hold text of the broker, because the log lines `source.down` and `source.misconfigured`
//! carry them.
//!
//! The group says if a fault leaves the state `down` or `misconfigured` (8c.13).
//!

use crate::error::{ErrorCtx, LimitName, SourceError};
use crate::kafka::batch::{BatchError, BatchLimit};
use crate::kafka::codecs::Codec;
use crate::kafka::iface::{KafkaError, KafkaErrorClass, KafkaLimit};

/// The Kafka error codes that this map reads (the int16 `error_code` of an answer).
pub mod code {
    /// `OFFSET_OUT_OF_RANGE`.
    pub const OFFSET_OUT_OF_RANGE: i16 = 1;
    /// `CORRUPT_MESSAGE`.
    pub const CORRUPT_MESSAGE: i16 = 2;
    /// `UNKNOWN_TOPIC_OR_PARTITION`.
    pub const UNKNOWN_TOPIC_OR_PARTITION: i16 = 3;
    /// `LEADER_NOT_AVAILABLE`.
    pub const LEADER_NOT_AVAILABLE: i16 = 5;
    /// `NOT_LEADER_OR_FOLLOWER`.
    pub const NOT_LEADER_OR_FOLLOWER: i16 = 6;
    /// `REQUEST_TIMED_OUT`.
    pub const REQUEST_TIMED_OUT: i16 = 7;
    /// `BROKER_NOT_AVAILABLE`.
    pub const BROKER_NOT_AVAILABLE: i16 = 8;
    /// `NETWORK_EXCEPTION`.
    pub const NETWORK_EXCEPTION: i16 = 13;
    /// `COORDINATOR_LOAD_IN_PROGRESS`.
    pub const COORDINATOR_LOAD_IN_PROGRESS: i16 = 14;
    /// `COORDINATOR_NOT_AVAILABLE`.
    pub const COORDINATOR_NOT_AVAILABLE: i16 = 15;
    /// `NOT_COORDINATOR`.
    pub const NOT_COORDINATOR: i16 = 16;
    /// `TOPIC_AUTHORIZATION_FAILED`.
    pub const TOPIC_AUTHORIZATION_FAILED: i16 = 29;
    /// `GROUP_AUTHORIZATION_FAILED`.
    pub const GROUP_AUTHORIZATION_FAILED: i16 = 30;
    /// `CLUSTER_AUTHORIZATION_FAILED`.
    pub const CLUSTER_AUTHORIZATION_FAILED: i16 = 31;
    /// `UNSUPPORTED_SASL_MECHANISM`.
    pub const UNSUPPORTED_SASL_MECHANISM: i16 = 33;
    /// `ILLEGAL_SASL_STATE`.
    pub const ILLEGAL_SASL_STATE: i16 = 34;
    /// `UNSUPPORTED_VERSION`.
    pub const UNSUPPORTED_VERSION: i16 = 35;
    /// `KAFKA_STORAGE_ERROR`.
    pub const KAFKA_STORAGE_ERROR: i16 = 56;
    /// `SASL_AUTHENTICATION_FAILED`.
    pub const SASL_AUTHENTICATION_FAILED: i16 = 58;
    /// `FENCED_LEADER_EPOCH`.
    pub const FENCED_LEADER_EPOCH: i16 = 74;
    /// `UNKNOWN_LEADER_EPOCH`.
    pub const UNKNOWN_LEADER_EPOCH: i16 = 75;
    /// `OFFSET_NOT_AVAILABLE`.
    pub const OFFSET_NOT_AVAILABLE: i16 = 78;
}

/// The codes that give `502 source_access_denied` (8c.9).
pub const ACCESS_DENIED_CODES: [i16; 3] = [29, 30, 31];

/// The codes that give `502 source_misconfigured` (8c.9).
pub const MISCONFIGURED_CODES: [i16; 4] = [58, 33, 34, 35];

/// The codes that give `503 source_unavailable` (8c.9).
pub const UNAVAILABLE_CODES: [i16; 12] = [5, 6, 7, 8, 13, 14, 15, 16, 56, 74, 75, 78];

/// The group of an error: what it means for the state of the source and for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// The deadline of the client.
    Timeout,
    /// `TOPIC_AUTHORIZATION_FAILED`, `GROUP_AUTHORIZATION_FAILED` or `CLUSTER_AUTHORIZATION_FAILED`.
    AccessDenied,
    /// The login, the certificate, the version or the address breaks the contract. The source is
    /// misconfigured.
    Misconfigured,
    /// The link or the broker does not serve now. The source is down.
    Unavailable,
    /// An answer or a batch breaks the format.
    BadResponse,
    /// A cap of 8c.7 stopped the request.
    Limit(KafkaLimit),
    /// A `422 query_error`. The code is the Kafka code, or `None` for an error of Hune.
    Query {
        /// The Kafka error code.
        code: Option<i16>,
    },
}

/// Puts an error in its group, by its class and its code.
pub fn classify(error: &KafkaError) -> Group {
    match error.class {
        KafkaErrorClass::Network | KafkaErrorClass::Tls => Group::Unavailable,
        KafkaErrorClass::Certificate | KafkaErrorClass::Auth | KafkaErrorClass::Address => Group::Misconfigured,
        KafkaErrorClass::Timeout => Group::Timeout,
        KafkaErrorClass::Decode => Group::BadResponse,
        KafkaErrorClass::Limit => Group::Limit(error.limit.unwrap_or(KafkaLimit::MaxBatchBytes)),
        KafkaErrorClass::Query => Group::Query { code: None },
        KafkaErrorClass::Broker => match error.code {
            Some(c) if ACCESS_DENIED_CODES.contains(&c) => Group::AccessDenied,
            Some(c) if MISCONFIGURED_CODES.contains(&c) => Group::Misconfigured,
            Some(c) if UNAVAILABLE_CODES.contains(&c) => Group::Unavailable,
            Some(code::CORRUPT_MESSAGE) => Group::BadResponse,
            code => Group::Query { code },
        },
    }
}

/// The place that an error names, for a fixed text: ` on the topic "t"` and the partition.
fn place(error: &KafkaError) -> String {
    match (&error.topic, error.partition) {
        (Some(t), Some(p)) => format!(" on the topic \"{t}\", partition {p}"),
        (Some(t), None) => format!(" on the topic \"{t}\""),
        (None, _) => String::new(),
    }
}

fn with_code(base: &str, error: &KafkaError) -> String {
    match error.code {
        Some(code) => format!("{base} (code {code})."),
        None => format!("{base}."),
    }
}

/// The text of `source_unavailable`.
pub fn unavailable_text(error: &KafkaError) -> String {
    let base = match error.class {
        KafkaErrorClass::Tls => "The TLS link to the Kafka broker failed".to_owned(),
        KafkaErrorClass::Broker => format!("The Kafka broker cannot serve the request now{}", place(error)),
        _ => "The Kafka broker did not answer".to_owned(),
    };
    with_code(&base, error)
}

/// The text of `source_misconfigured`: the login, the certificate, the version or the address.
pub fn misconfigured_text(error: &KafkaError) -> String {
    let base = match (error.class, error.code) {
        (KafkaErrorClass::Certificate, _) => "The certificate of the Kafka broker failed the check",
        (KafkaErrorClass::Address, _) => "A broker address of an answer is not in the key brokers",
        (KafkaErrorClass::Auth, _) | (_, Some(code::SASL_AUTHENTICATION_FAILED)) => "The login of the account failed",
        (_, Some(code::UNSUPPORTED_SASL_MECHANISM | code::ILLEGAL_SASL_STATE)) => {
            "The Kafka broker refused the login mechanism"
        }
        _ => "The Kafka broker does not support a version of a request that Hune sends",
    };
    with_code(base, error)
}

/// The text of `source_access_denied`.
pub fn access_denied_text(error: &KafkaError) -> String {
    let what = match error.code {
        Some(code::GROUP_AUTHORIZATION_FAILED) => "The account cannot describe the group",
        Some(code::CLUSTER_AUTHORIZATION_FAILED) => "The account has no right on the cluster",
        _ => "The account cannot read the topic",
    };
    with_code(&format!("{what}{}", place(error)), error)
}

/// The text of a `query_error` that comes from a Kafka code.
pub fn query_text(error: &KafkaError) -> String {
    match error.code {
        Some(code::OFFSET_OUT_OF_RANGE) => "The offsets of the range moved; run the query again.".to_owned(),
        Some(code::UNKNOWN_TOPIC_OR_PARTITION) => {
            with_code(&format!("The Kafka broker does not know the topic or the partition{}", place(error)), error)
        }
        Some(_) => with_code(&format!("The Kafka broker refused the request{}", place(error)), error),
        None => error.detail.to_owned(),
    }
}

/// Makes the error of a build that has no decompressors, with the name of the codec.
fn codec_disabled(codec: Codec) -> KafkaError {
    let detail = match codec {
        Codec::Gzip => "A batch uses the codec gzip. This build has no decompressors.",
        Codec::Snappy => "A batch uses the codec snappy. This build has no decompressors.",
        Codec::Lz4 => "A batch uses the codec lz4. This build has no decompressors.",
        Codec::Zstd => "A batch uses the codec zstd. This build has no decompressors.",
    };
    KafkaError::new(KafkaErrorClass::Query, detail)
}

/// Gives the error of a fault of the batch decoder.
pub fn batch_error(e: BatchError) -> KafkaError {
    match e {
        BatchError::Bad(_) => KafkaError::decode("A record batch of the broker is not valid."),
        BatchError::Limit(BatchLimit::MaxBatchBytes) => KafkaError::limit(KafkaLimit::MaxBatchBytes),
        BatchError::Limit(BatchLimit::MaxFetchBytes) => KafkaError::limit(KafkaLimit::MaxFetchBytes),
        BatchError::CodecDisabled(c) => codec_disabled(c),
    }
}

/// The values of the caps that [`map_error`] names in a `query_limit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitValues {
    /// The key `max_fetch_bytes`.
    pub max_fetch_bytes: u64,
    /// The key `max_batch_bytes`.
    pub max_batch_bytes: u64,
}

/// Gives the name of a cap of the client as the member `limit` of `query_limit`.
fn limit_name(limit: KafkaLimit) -> LimitName {
    match limit {
        KafkaLimit::MaxFetchBytes => LimitName::MaxFetchBytes,
        KafkaLimit::MaxBatchBytes => LimitName::MaxBatchBytes,
    }
}

/// Makes a `422 query_limit` of a cap of 8c.7. The member `value` is the value that 8c.7 gives for it.
pub fn limit_error(name: LimitName, value: u64) -> SourceError {
    SourceError::QueryLimit {
        limit: name,
        value: Some(value),
        message: format!("The query goes over the limit {} ({value}).", name.as_str()),
    }
}

/// Makes a `422 query_error` of a Kafka source.
pub fn query_error(ectx: &ErrorCtx<'_>, kafka_code: Option<i64>, message: String) -> SourceError {
    SourceError::QueryKafkaError { source: ectx.source.clone(), kafka_code, query_id: ectx.query_id, message }
}

/// Maps an error of the client interface to the error of 8c.9.
pub fn map_error(ectx: &ErrorCtx<'_>, error: &KafkaError, limits: LimitValues) -> SourceError {
    match classify(error) {
        Group::Timeout => ectx.timeout(),
        Group::AccessDenied => SourceError::SourceAccessDenied {
            source: ectx.source.clone(),
            query_id: ectx.query_id,
            message: access_denied_text(error),
        },
        Group::Misconfigured => ectx.misconfigured(misconfigured_text(error)),
        Group::Unavailable => ectx.unavailable(unavailable_text(error)),
        Group::BadResponse => ectx.bad_response(match error.class {
            KafkaErrorClass::Broker => "The Kafka broker reported a corrupt message.",
            _ => error.detail,
        }),
        Group::Limit(limit) => limit_error(
            limit_name(limit),
            match limit {
                KafkaLimit::MaxFetchBytes => limits.max_fetch_bytes,
                KafkaLimit::MaxBatchBytes => limits.max_batch_bytes,
            },
        ),
        Group::Query { code } => query_error(ectx, code.map(i64::from), query_text(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use hune_core::ids::SourceId;

    use super::*;
    use crate::error::Ceiling;
    use crate::types::{EffectiveLimits, Uuid};

    fn limits(time_ceiling: bool) -> EffectiveLimits {
        EffectiveLimits {
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 1000,
            max_result_bytes: 33_554_432,
            max_query_size: 0,
            rows_from_ceiling: false,
            time_from_ceiling: time_ceiling,
        }
    }

    fn map_with(error: &KafkaError, time_ceiling: bool) -> SourceError {
        let id = SourceId::parse("events").unwrap();
        let l = limits(time_ceiling);
        let q = Uuid::parse("019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d").unwrap();
        map_error(
            &ErrorCtx { source: &id, query_id: q, limits: &l },
            error,
            LimitValues { max_fetch_bytes: 64 << 20, max_batch_bytes: 8 << 20 },
        )
    }

    fn broker(code: i16) -> SourceError {
        map_with(&KafkaError::broker_at(code, "orders", Some(1)), false)
    }

    #[test]
    fn the_deadline_gives_query_timeout_or_the_ceiling() {
        let e = map_with(&KafkaError::new(KafkaErrorClass::Timeout, "x"), false);
        assert_eq!((e.code(), e.http_status(), e.retryable()), ("query_timeout", 504, false));
        let e = map_with(&KafkaError::new(KafkaErrorClass::Timeout, "x"), true);
        assert_eq!(
            (e.code(), e.http_status(), e.ceiling()),
            ("ceiling_exceeded", 403, Some(Ceiling::MaxDuration.as_str()))
        );
    }

    #[test]
    fn the_authorization_codes_give_source_access_denied() {
        for (c, text) in [(29, "read the topic"), (30, "describe the group"), (31, "right on the cluster")] {
            let e = broker(c);
            assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_access_denied", 502, false), "{c}");
            assert!(e.message().contains(text) && e.message().contains(&format!("code {c}")), "{}", e.message());
            let names: Vec<_> = e.members().into_iter().map(|m| m.0).collect();
            assert_eq!(names, ["source", "query_id"]);
        }
        assert!(broker(29).message().contains("\"orders\", partition 1"));
    }

    #[test]
    fn the_login_version_and_address_faults_give_source_misconfigured() {
        for c in [58, 33, 34, 35] {
            let e = broker(c);
            assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_misconfigured", 502, false), "{c}");
            assert_eq!(e.members().len(), 1);
            assert!(e.message().contains(&format!("code {c}")));
        }
        assert!(broker(58).message().contains("login"));
        assert!(broker(35).message().contains("version"));
        for (class, text) in [
            (KafkaErrorClass::Certificate, "certificate"),
            (KafkaErrorClass::Address, "not in the key brokers"),
            (KafkaErrorClass::Auth, "login"),
        ] {
            let e = map_with(&KafkaError::new(class, "internal detail"), false);
            assert_eq!(e.code(), "source_misconfigured", "{class:?}");
            assert!(e.message().contains(text), "{}", e.message());
            assert!(!e.message().contains("internal detail"));
        }
    }

    #[test]
    fn the_unavailable_codes_and_the_link_faults_give_source_unavailable() {
        for c in [5, 6, 7, 8, 13, 14, 15, 16, 56, 74, 75, 78] {
            let e = broker(c);
            assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_unavailable", 503, true), "{c}");
            assert!(e.message().contains(&format!("code {c}")));
        }
        for class in [KafkaErrorClass::Network, KafkaErrorClass::Tls] {
            let e = map_with(&KafkaError::new(class, "connection reset by 10.0.0.1"), false);
            assert_eq!((e.code(), e.retryable()), ("source_unavailable", true));
            assert!(!e.message().contains("10.0.0.1"));
        }
    }

    #[test]
    fn a_corrupt_message_and_a_decode_fault_give_source_bad_response() {
        let e = broker(2);
        assert_eq!((e.code(), e.http_status()), ("source_bad_response", 502));
        let e = map_with(&KafkaError::decode("The answer of the broker is not valid."), false);
        assert_eq!((e.code(), e.message()), ("source_bad_response", "The answer of the broker is not valid."));
        let names: Vec<_> = e.members().into_iter().map(|m| m.0).collect();
        assert_eq!(names, ["source", "query_id"]);
    }

    #[test]
    fn a_cap_gives_a_query_limit_with_the_name_and_the_value_of_the_key() {
        let e = map_with(&KafkaError::limit(KafkaLimit::MaxBatchBytes), false);
        assert_eq!(
            (e.code(), e.http_status(), e.limit_name(), e.limit_value()),
            ("query_limit", 422, Some("max_batch_bytes"), Some(8 << 20))
        );
        let e = map_with(&KafkaError::limit(KafkaLimit::MaxFetchBytes), false);
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_fetch_bytes"), Some(64 << 20)));
        let names: Vec<_> = e.members().into_iter().map(|m| m.0).collect();
        assert_eq!(names, ["limit", "value"]);
    }

    #[test]
    fn the_other_codes_and_the_errors_of_hune_give_a_query_error() {
        for c in [1, 3, 17, 129, 87] {
            let e = broker(c);
            assert_eq!((e.code(), e.http_status(), e.retryable()), ("query_error", 422, false), "{c}");
            assert_eq!(e.kafka_code(), Some(Some(i64::from(c))));
            assert_eq!((e.clickhouse_code(), e.sqlstate(), e.mongo_code()), (None, None, None));
            assert!(e.message().contains(&format!("code {c}")) || c == 1, "{}", e.message());
            let names: Vec<_> = e.members().into_iter().map(|m| m.0).collect();
            assert_eq!(names, ["source", "kafka_code", "query_id"]);
        }
        assert_eq!(broker(1).message(), "The offsets of the range moved; run the query again.");
        assert!(broker(3).message().contains("\"orders\", partition 1"), "{}", broker(3).message());
        // A compressed batch in a build without codecs: no Kafka code.
        let e = map_with(
            &KafkaError::new(KafkaErrorClass::Query, "The batch uses the codec gzip. This build has no decompressors."),
            false,
        );
        assert_eq!(e.kafka_code(), Some(None));
        assert!(e.message().contains("gzip"));
    }

    #[test]
    fn the_messages_never_hold_text_of_the_broker() {
        // The detail is fixed by Hune. The map reads only the class and the code.
        let e = KafkaError { detail: "fixed", ..KafkaError::broker_at(29, "orders", None) };
        let m = map_with(&e, false);
        assert!(!m.message().contains("fixed"));
    }

    #[test]
    fn a_batch_fault_maps_to_the_error_of_the_client() {
        assert_eq!(batch_error(BatchError::Bad("x")).class, KafkaErrorClass::Decode);
        assert_eq!(batch_error(BatchError::Limit(BatchLimit::MaxBatchBytes)).limit, Some(KafkaLimit::MaxBatchBytes));
        assert_eq!(batch_error(BatchError::Limit(BatchLimit::MaxFetchBytes)).limit, Some(KafkaLimit::MaxFetchBytes));
        let e = batch_error(BatchError::CodecDisabled(Codec::Snappy));
        assert_eq!(e.class, KafkaErrorClass::Query);
        assert!(e.detail.contains("snappy"));
    }

    #[test]
    fn the_groups_are_stable() {
        assert_eq!(classify(&KafkaError::broker(29)), Group::AccessDenied);
        assert_eq!(classify(&KafkaError::broker(6)), Group::Unavailable);
        assert_eq!(classify(&KafkaError::broker(35)), Group::Misconfigured);
        assert_eq!(classify(&KafkaError::broker(3)), Group::Query { code: Some(3) });
        assert_eq!(classify(&KafkaError::new(KafkaErrorClass::Network, "")), Group::Unavailable);
        assert_eq!(classify(&KafkaError::new(KafkaErrorClass::Address, "")), Group::Misconfigured);
        assert_eq!(classify(&KafkaError::limit(KafkaLimit::MaxFetchBytes)), Group::Limit(KafkaLimit::MaxFetchBytes));
    }
}

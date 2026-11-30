// SPDX-License-Identifier: MIT OR Apache-2.0
//! The error map of a Prometheus source (8d.8): the fault of the decoder, the HTTP status and the class of the
//! client failure give a [`SourceError`].
//!
//! The map reads the status and the member `errorType`, never the text of a message, to choose the code. The
//! messages that Hune writes hold no byte of an answer. A `query_error` keeps the first line of the message of the
//! server, cut at 1,000 bytes (8d.8). The statuses 413, 414, 429 and 431 change no state of the source.
//!
//! A failed certificate check and the status 403 give a fixed text. The text of `rustls` holds the names of the
//! certificate, and a man in the middle chooses them. The text of a 403 comes from the server or from a proxy.

use hune_core::prom::AnswerFault;

use crate::error::{ErrorCtx, LimitName, SourceError};
use crate::prometheus::client::{PromError, PromErrorClass};

/// The keys that the map needs, besides the effective limits.
#[derive(Debug, Clone, Copy)]
pub(crate) struct KeyLimits {
    /// The key `max_series`.
    pub max_series: u64,
    /// The key `max_result_bytes`.
    pub max_result_bytes: u64,
}

/// A mapped error and the flag of the state: a query that gets `source_unavailable` marks the source `down`,
/// except for the status 429 (8d.8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mapped {
    pub error: SourceError,
    pub changes_state: bool,
}

fn changes(error: SourceError) -> Mapped {
    Mapped { error, changes_state: true }
}

fn keeps_state(error: SourceError) -> Mapped {
    Mapped { error, changes_state: false }
}

fn query_error(ectx: &ErrorCtx<'_>, error_type: Option<String>, message: impl Into<String>) -> SourceError {
    SourceError::QueryPromError {
        source: ectx.source.clone(),
        prometheus_error_type: error_type,
        query_id: ectx.query_id,
        message: message.into(),
    }
}

/// The text of a failed certificate check. It holds no text of `rustls` (L1-06).
const CERTIFICATE_TEXT: &str = "The certificate of the source failed the check.";
/// The text of a TLS failure other than the check of the certificate. The text of `rustls` stays in the log of the
/// probe: the viewer gets this fixed text.
const TLS_TEXT: &str = "The TLS link to the source failed.";

/// The text of `source_access_denied`. It holds no text of the answer.
const ACCESS_DENIED_TEXT: &str = "The source refused the query with the HTTP status 403.";

/// The message of a `query_error` from a server error: the first line of its text, or a fixed sentence.
fn server_message(message: Option<String>, status: u16) -> String {
    message.unwrap_or_else(|| format!("The source refused the query with the HTTP status {status}."))
}

/// Maps a status and the member `errorType` (8d.8). `error_type` is `None` when the answer has no JSON error body.
fn map_status(ectx: &ErrorCtx<'_>, status: u16, json_error: Option<(Option<String>, Option<String>)>) -> Mapped {
    let error_type = json_error.as_ref().and_then(|(t, _)| t.as_deref());
    match status {
        503 if error_type == Some("timeout") => return changes(ectx.timeout()),
        499 if error_type == Some("canceled") => return changes(SourceError::Cancelled),
        400 | 406 | 422 => {
            if let Some((t, m)) = json_error {
                return changes(query_error(ectx, t, server_message(m, status)));
            }
        }
        413 | 414 | 431 => {
            return changes(query_error(
                ectx,
                None,
                format!(
                    "A proxy in front of the source refused the request with the HTTP status {status}: the request \
                     is too long."
                ),
            ));
        }
        401 => {
            return changes(ectx.misconfigured("The source refused the credential of Hune (HTTP status 401)."));
        }
        300..=399 => {
            return changes(ectx.misconfigured(format!(
                "The source answered with the HTTP status {status}. Hune follows no redirect."
            )));
        }
        404 => {
            return changes(ectx.misconfigured(
                "The source has no such route (HTTP status 404). The path prefix of the key url can be wrong.",
            ));
        }
        403 => {
            return changes(SourceError::SourceAccessDenied {
                source: ectx.source.clone(),
                query_id: ectx.query_id,
                message: ACCESS_DENIED_TEXT.to_owned(),
            });
        }
        429 => {
            return keeps_state(ectx.unavailable("The source answered with the HTTP status 429: it limits the rate."));
        }
        500 | 502 | 503 | 504 => {
            return changes(ectx.unavailable(format!("The source answered with the HTTP status {status}.")));
        }
        _ => {}
    }
    changes(ectx.bad_response(format!("The source answered with the HTTP status {status}.")))
}

/// Maps the fault of the decoder of `hune-core` (8d.6, 8d.8).
pub(crate) fn map_fault(ectx: &ErrorCtx<'_>, keys: KeyLimits, fault: AnswerFault) -> Mapped {
    match fault {
        AnswerFault::ServerError { status, error_type, message } => {
            map_status(ectx, status, Some((error_type, message)))
        }
        AnswerFault::Status { status } => map_status(ectx, status, None),
        AnswerFault::Series { .. } => changes(SourceError::QueryLimit {
            limit: LimitName::MaxSeries,
            value: Some(keys.max_series),
            message: format!("The answer has more than the limit of {} series.", keys.max_series),
        }),
        AnswerFault::Rows { .. } => changes(ectx.rows()),
        AnswerFault::ResultBytes => changes(bytes_limit(keys)),
        AnswerFault::Warnings { message } => changes(query_error(ectx, Some("warnings".to_owned()), message)),
        AnswerFault::NativeHistogram => changes(query_error(
            ectx,
            None,
            "The answer holds native histogram samples; use a function such as histogram_quantile() to get numbers.",
        )),
        AnswerFault::LabelNames => changes(query_error(
            ectx,
            None,
            "The answer holds more than 256 label names; aggregate the series, for example with sum by (...).",
        )),
        AnswerFault::NotUtf8 => changes(query_error(ectx, None, "The answer holds a text that is not valid UTF-8.")),
        AnswerFault::BadResponse { message } => changes(ectx.bad_response(message)),
    }
}

fn bytes_limit(keys: KeyLimits) -> SourceError {
    SourceError::QueryLimit {
        limit: LimitName::MaxResultBytes,
        value: Some(keys.max_result_bytes),
        message: format!("The result is larger than the limit of {} bytes.", keys.max_result_bytes),
    }
}

/// Maps the failure of the client (8d.8).
pub(crate) fn map_client(ectx: &ErrorCtx<'_>, keys: KeyLimits, e: PromError) -> Mapped {
    match e.class {
        PromErrorClass::Timeout => changes(ectx.timeout()),
        PromErrorClass::TooLarge => changes(bytes_limit(keys)),
        PromErrorClass::Certificate => changes(ectx.misconfigured(CERTIFICATE_TEXT)),
        PromErrorClass::Redirect => map_status(ectx, e.status.unwrap_or(302), None),
        PromErrorClass::Tls => changes(ectx.unavailable(TLS_TEXT)),
        PromErrorClass::Network | PromErrorClass::Closed => changes(ectx.unavailable(e.message)),
        PromErrorClass::Encoding => changes(ectx.bad_response(e.message)),
        PromErrorClass::Request => changes(SourceError::Internal { message: e.message }),
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The map from a MySQL error to a `SourceError` (8e.9). The map reads the error number, never the message.

use crate::error::{ErrorCtx, SourceError, first_line};
use crate::mysql::conn::ConnError;
use crate::mysql::frame::Unsupported;
use crate::mysql::wire::ServerError;

/// The numbers of a time limit of the server and of a kill that Hune did not send for a client that left.
const TIMEOUT: [u16; 4] = [3024, 1969, 1317, 1205];
/// The numbers of the memory and the disk of the server.
const MEMORY: [u16; 5] = [1037, 1038, 1041, 1114, 3170];
/// The numbers of a refused access in a query.
const ACCESS: [u16; 5] = [1142, 1143, 1044, 1227, 1370];

/// The message of `source_unavailable` after a transport fault in a query. It holds no text of the server.
const LOST: &str = "The connection to the MySQL server failed during the query.";

/// Maps an ERR packet of a query (8e.9).
pub(crate) fn map_server(ectx: &ErrorCtx<'_>, e: &ServerError) -> SourceError {
    let message = first_line(&e.message);
    if TIMEOUT.contains(&e.code) {
        return ectx.timeout();
    }
    if MEMORY.contains(&e.code) {
        return SourceError::QueryMemoryLimit { message };
    }
    if ACCESS.contains(&e.code) {
        // The message of the server names the account and the address of Hune: the viewer gets a fixed text.
        let message =
            format!("The account of the source has no right to read an object of this query (MySQL error {}).", e.code);
        return SourceError::SourceAccessDenied { source: ectx.source.clone(), query_id: ectx.query_id, message };
    }
    SourceError::QueryMySqlError {
        source: ectx.source.clone(),
        mysql_code: Some(i64::from(e.code)),
        query_id: ectx.query_id,
        message,
    }
}

/// Maps a failure of a connection in a query, at a step other than the rows (8e.9). A packet above its cap at such a
/// step is a fault of the server: `source_bad_response` (8e.7, row "One packet").
pub(crate) fn map_conn(ectx: &ErrorCtx<'_>, e: &ConnError) -> SourceError {
    match e {
        ConnError::TooLarge => ectx.bad_response("A packet of the server is above the cap of its step."),
        _ => map_any(ectx, e),
    }
}

/// Maps a failure of a connection while Hune reads the rows. A row above the row cap gives the code of the byte limit
/// (8e.7).
pub(crate) fn map_row_conn(ectx: &ErrorCtx<'_>, e: &ConnError) -> SourceError {
    match e {
        ConnError::TooLarge => ectx.bytes(),
        _ => map_any(ectx, e),
    }
}

fn map_any(ectx: &ErrorCtx<'_>, e: &ConnError) -> SourceError {
    match e {
        ConnError::Server(s) => map_server(ectx, s),
        ConnError::Lost(_) => ectx.unavailable(LOST),
        ConnError::TooLarge => ectx.bytes(),
        ConnError::LocalInfile => ectx.bad_response("The server asked for a local file."),
        ConnError::TooManyColumns => {
            hune_error(ectx, "The result has more than 4096 columns, the limit of the source.")
        }
        ConnError::Protocol(m) => ectx.bad_response(format!("The server broke the protocol: {m}.")),
        ConnError::Certificate(_) | ConnError::Refused(_) => ectx.misconfigured(
            "The source is misconfigured. The log line source.misconfigured of the server holds the reason.",
        ),
    }
}

/// The error of a column of a type that 7.67 refuses.
pub(crate) fn unsupported_type(ectx: &ErrorCtx<'_>, u: &Unsupported) -> SourceError {
    hune_error(
        ectx,
        format!(
            "The column {} has the type {}, which the MySQL source does not read. Convert it in the SQL, for example with CAST or HEX.",
            short(&u.column),
            u.type_name
        ),
    )
}

/// A `query_error` of Hune: `mysql_code` is null.
pub(crate) fn hune_error(ectx: &ErrorCtx<'_>, message: impl Into<String>) -> SourceError {
    SourceError::QueryMySqlError {
        source: ectx.source.clone(),
        mysql_code: None,
        query_id: ectx.query_id,
        message: message.into(),
    }
}

/// A column name for a message: at most 64 characters, with the control characters replaced.
fn short(name: &str) -> String {
    let mut s: String = name.chars().take(64).map(|c| if c.is_control() { '?' } else { c }).collect();
    if name.chars().count() > 64 {
        s.push_str("...");
    }
    format!("{s:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{EffectiveLimits, Uuid};
    use hune_core::ids::SourceId;
    use std::time::Duration;

    fn limits(ceiling: bool) -> EffectiveLimits {
        EffectiveLimits {
            max_execution_time: Duration::from_secs(60),
            max_result_rows: 100,
            max_result_bytes: 1 << 20,
            max_query_size: 1 << 20,
            rows_from_ceiling: false,
            time_from_ceiling: ceiling,
        }
    }

    fn server(code: u16) -> ServerError {
        ServerError { code, state: "HY000".to_owned(), message: format!("message {code}\nsecond line") }
    }

    #[test]
    fn each_number_of_8e9_gives_its_code() {
        let source = SourceId::parse("shop").expect("id");
        let l = limits(false);
        let ectx = ErrorCtx { source: &source, query_id: Uuid::new_v7(1, [0; 10]), limits: &l };
        for code in [3024, 1969, 1317, 1205] {
            assert_eq!(map_server(&ectx, &server(code)).code(), "query_timeout", "{code}");
        }
        for code in [1037, 1038, 1041, 1114, 3170] {
            assert_eq!(map_server(&ectx, &server(code)).code(), "query_memory_limit", "{code}");
        }
        for code in [1142, 1143, 1044, 1227, 1370] {
            let e = map_server(&ectx, &server(code));
            assert_eq!(e.code(), "source_access_denied", "{code}");
            assert!(!e.message().contains("message") && e.message().contains(&code.to_string()), "{}", e.message());
        }
        for code in [1064, 1146, 1054, 1153, 1792, 1290] {
            let e = map_server(&ectx, &server(code));
            assert_eq!(e.code(), "query_error", "{code}");
            assert_eq!(e.mysql_code(), Some(Some(i64::from(code))));
            assert_eq!(e.message(), format!("message {code}"));
        }
        let l = limits(true);
        let ectx = ErrorCtx { source: &source, query_id: Uuid::new_v7(1, [0; 10]), limits: &l };
        assert_eq!(map_server(&ectx, &server(3024)).code(), "ceiling_exceeded");
        assert_eq!(map_conn(&ectx, &ConnError::Lost("x".to_owned())).code(), "source_unavailable");
        assert_eq!(map_conn(&ectx, &ConnError::TooLarge).code(), "source_bad_response");
        assert_eq!(map_row_conn(&ectx, &ConnError::TooLarge).code(), "query_limit");
        assert_eq!(map_conn(&ectx, &ConnError::LocalInfile).code(), "source_bad_response");
        let u = Unsupported { column: "c\nx".to_owned(), type_name: "blob".to_owned() };
        let e = unsupported_type(&ectx, &u);
        assert_eq!(e.mysql_code(), Some(None));
        assert!(e.message().contains("blob") && !e.message().contains('\n'));
    }
}

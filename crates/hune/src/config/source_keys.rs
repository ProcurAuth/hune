// SPDX-License-Identifier: MIT OR Apache-2.0
//! The key rows that the seven kinds of source share (13.12 to 13.12f): `label`, the timeouts, the bounds of a result,
//! the size of a query, the two pool keys, and `tls_mode` and `ca_file` of the kinds with a mode. One function makes each
//! row for every kind. A kind gives its block name,
//! its text and its reference value. The key table keeps the order of the rows.

use hclconf::{KeyDesc, Kind, Ref, Term, TextRule};

/// The mode key of the key `max_concurrent_per_subject`: the key exists only in the mode `authzen` (C9).
const AUTHZEN: &[Term] = &[Term { key: "access.mode", equals: "authzen" }];

/// The reference files that show the value of a shared key.
#[derive(Clone, Copy)]
pub(super) enum Shown {
    /// The two reference files and the reference document: the block exists in the example files.
    Files,
    /// The reference document only: the example files hold no block of this kind.
    Document,
}

/// Give the reference value of a row to the files that `shown` names.
const fn show(key: KeyDesc, shown: Shown, value: Ref) -> KeyDesc {
    match shown {
        Shown::Files => key.both(value),
        Shown::Document => key.doc_ref(value),
    }
}

/// The key `label` (the name in the page and in the action document).
pub(super) const fn label(path: &'static str, shown: Shown, example: &'static str) -> KeyDesc {
    let key = KeyDesc::new(
        path,
        Kind::Text { min: 1, max: 240, rule: TextRule::NoControl },
        "The label in the page and in the action document: 1 to 60 characters.",
    );
    show(key, shown, Ref::Str(example))
}

/// The key `connect_timeout`: 100 ms to 60 s, with the reference value 5 s.
pub(super) const fn connect_timeout(path: &'static str, shown: Shown, description: &'static str) -> KeyDesc {
    show(KeyDesc::new(path, Kind::Duration { min_ms: 100, max_ms: 60_000 }, description), shown, Ref::Str("5s"))
}

/// The key `max_execution_time`: 1 s to 1 h, in whole seconds.
pub(super) const fn max_execution_time(
    path: &'static str,
    shown: Shown,
    description: &'static str,
    reference: &'static str,
) -> KeyDesc {
    show(
        KeyDesc::new(path, Kind::Duration { min_ms: 1000, max_ms: 3_600_000 }, description),
        shown,
        Ref::Str(reference),
    )
}

/// The key `max_result_rows`: 1 to 1,000,000,000.
pub(super) const fn max_result_rows(
    path: &'static str,
    shown: Shown,
    description: &'static str,
    reference: u64,
) -> KeyDesc {
    show(KeyDesc::new(path, Kind::Integer { min: 1, max: 1_000_000_000 }, description), shown, Ref::Int(reference))
}

/// The key `max_result_bytes`: 1 MiB to 1 GiB.
pub(super) const fn max_result_bytes(
    path: &'static str,
    shown: Shown,
    description: &'static str,
    reference: u64,
) -> KeyDesc {
    show(KeyDesc::new(path, Kind::Size { min: 1_048_576, max: 1_073_741_824 }, description), shown, Ref::Int(reference))
}

/// The key `max_query_size`: the range and the text depend on the kind.
pub(super) const fn max_query_size(
    path: &'static str,
    shown: Shown,
    (min, max): (u64, u64),
    description: &'static str,
    reference: u64,
) -> KeyDesc {
    show(KeyDesc::new(path, Kind::Size { min, max }, description), shown, Ref::Int(reference))
}

/// The key `max_concurrent`: 1 to `max`, the pool of the source.
pub(super) const fn max_concurrent(
    path: &'static str,
    shown: Shown,
    max: u64,
    description: &'static str,
    reference: u64,
) -> KeyDesc {
    show(KeyDesc::new(path, Kind::Integer { min: 1, max }, description), shown, Ref::Int(reference))
}

/// The key `queue_wait`: 0 to 60 s, with the reference value 5 s.
pub(super) const fn queue_wait(path: &'static str, shown: Shown) -> KeyDesc {
    show(
        KeyDesc::new(path, Kind::Duration { min_ms: 0, max_ms: 60_000 }, "The longest wait for a place (12.16)."),
        shown,
        Ref::Str("5s"),
    )
}

/// The key `max_concurrent_per_subject`: 1 to `max`, only in the mode `authzen` (C9). The example file of the mode
/// `open` holds no value.
pub(super) const fn max_concurrent_per_subject(path: &'static str, shown: Shown, max: u64, reference: u64) -> KeyDesc {
    let key = KeyDesc::new(
        path,
        Kind::Integer { min: 1, max },
        "The most queries at one time for one subject on this source. It is at most `max_concurrent`.",
    )
    .when(AUTHZEN);
    match shown {
        Shown::Files => key.refs(Ref::Absent, Ref::Int(reference)),
        Shown::Document => key.doc_ref(Ref::Int(reference)),
    }
}

/// The key `tls_mode`: the value `verify-full` checks the certificate and the name, and the value `disable` uses no
/// TLS. The text of a PostgreSQL block says "the name", and the text of the other kinds says "the host name".
pub(super) const fn tls_mode(path: &'static str, host_name: bool) -> KeyDesc {
    let description = if host_name {
        "The value `verify-full` checks the certificate and the host name (12.14). It needs `ca_file`. The value `disable` uses no TLS."
    } else {
        "The value `verify-full` checks the certificate and the name (12.14). It needs `ca_file`. The value `disable` uses no TLS."
    };
    KeyDesc::new(path, Kind::Enum(&["verify-full", "disable"]), description).doc_ref(Ref::Str("verify-full"))
}

/// The key `ca_file` of a block with `tls_mode`: the key exists only with `tls_mode = "verify-full"` (the mode key
/// `mode`). The reference value is in the reference document only.
pub(super) const fn ca_file(path: &'static str, mode: &'static [Term], example: &'static str) -> KeyDesc {
    KeyDesc::new(path, Kind::Path, "A PEM file of CA certificates (13.13).").when(mode).doc_ref(Ref::Str(example))
}

/// Make the row of a shared key of the block `$kind`. The name of the function is the name of the key.
macro_rules! shared_key {
    (ca_file, $kind:literal, $example:expr) => {
        super::source_keys::ca_file(
            concat!($kind, ".ca_file"),
            &[hclconf::Term { key: concat!($kind, ".tls_mode"), equals: "verify-full" }],
            $example,
        )
    };
    ($key:ident, $kind:literal, $($argument:expr),+ $(,)?) => {
        super::source_keys::$key(concat!($kind, ".", stringify!($key)), $($argument),+)
    };
}
pub(super) use shared_key;

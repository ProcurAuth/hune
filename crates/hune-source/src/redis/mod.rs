// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Redis data source, network layer (section 8f). One kind serves Redis, KeyDB and Valkey. It reads data
//! and never writes.
//!
//! The client is code of Hune on RESP2. It uses no Redis crate. The query language and the plan live in
//! `hune_core::redis`. The network client stays behind the trait [`RedisClient`].
//!
//! # Modules and the sections that each one implements
//!
//! | Module | Sections | Job |
//! |---|---|---|
//! | `command` | 8f.5, 8f.17 | The closed enum [`RedisCommand`] and the constant [`COMMAND_NAMES`]. |
//! | `resp` | 8f.2, 8f.7, 8f.8 | The encoder of commands and the incremental decoder of replies, with their caps. |
//! | `iface` | 8f.17 | The trait [`RedisClient`], [`Reply`], [`RedisError`] and [`ReplyCaps`]. |
//! | `conn` | 8f.4, 8f.5 | One connection: TCP, TLS, the login, one pipeline at a time. |
//! | `pool` | 8f.10 | The idle connections of one source. |
//! | `client` | 8f.4, 8f.5, 8f.10 | The real client [`WireClient`]. |
//! | `errors` | 8f.9 | The map from the class and the prefix of an error to an [`Outcome`]. |
//! | `probe` | 8f.13, 8f.14 | The checks R0, R1 and the advice A1, and the probe runner. |
//! | `fake` | 8f.17 | A fake client with scripted replies, for the unit tests. |
//! | `fake_server` | 16.9r | A TCP server on the loopback address that answers scripted bytes. |
//! | `erased` | 8f.17 | A client behind a pointer: [`SharedClient`]. |
//! | `exec` | 8f.6, 8f.7, 8f.8, 8f.9 | The execution of a [`RedisPlan`](hune_core::redis::RedisPlan) on a client. |
//! | `source` | 8f.2, 8f.10, 8f.11, 8f.13 | The type [`RedisSource`]: the state, the admission and the probe. |
//!
//! # Status
//!
//! The client, the connections, the pool, the error map, the probe, the execution of the plans and the type
//! [`RedisSource`] are complete. The server builds no Redis source yet: the next lot connects it to the server.

pub mod client;
#[cfg(test)]
mod client_cases;
pub mod command;
mod conn;
pub mod erased;
pub mod errors;
mod exec;
pub mod fake;
pub mod fake_server;
pub mod iface;
mod pool;
pub mod probe;
pub mod resp;
mod source;
#[cfg(test)]
pub(crate) mod testkit;

pub use client::{IDLE_CLOSE, WireClient, WireConn};
pub use command::{COMMAND_NAMES, RedisCommand, Secret};
pub use erased::SharedClient;
pub use errors::{Effect, Outcome, map_error};
pub use fake::{FakeRedis, Step};
pub use iface::{ConnectOptions, RedisClient, RedisError, RedisErrorClass, RedisLimit, Reply, ReplyCaps};
pub use probe::{Advice, ProbeFailure, ProbeReport, probe_deadline, run_probe};
pub use source::RedisSource;

/// The SHA-256 of the compact JSON text of T1, in lower-case hex: the field `sql_sha256` of the log line
/// `query.run` (8f.12, 12.15).
pub fn t1_sha256(t1_json: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(t1_json.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

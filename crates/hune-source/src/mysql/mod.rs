// SPDX-License-Identifier: MIT OR Apache-2.0
//! The MySQL and MariaDB data source (section 8e). It reads data for panel queries and never writes.
//!
//! The client is code of Hune on the MySQL client protocol. It uses no MySQL crate (8e.17).

pub(crate) mod auth;
pub(crate) mod conn;
pub(crate) mod errors;
pub(crate) mod exec;
mod fake;
pub(crate) mod fixed;
pub(crate) mod frame;
pub(crate) mod grants;
pub(crate) mod probe;
pub(crate) mod session;
pub(crate) mod source;
#[cfg(test)]
mod source_tests;
pub(crate) mod version;
pub mod wire;

pub use fake::{
    FakeAnswer, FakeColumn, FakeMySql, FakeValue, Rule as FakeRule, Script as FakeScript, Seen as FakeSeen,
};
pub use frame::apply_time_series_rule;
pub use source::MySqlSource;

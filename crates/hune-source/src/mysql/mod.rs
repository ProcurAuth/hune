// SPDX-License-Identifier: MIT OR Apache-2.0
//! The MySQL and MariaDB data source (section 8e). It reads data for panel queries and never writes.
//!
//! The client is code of Hune on the MySQL client protocol. It uses no MySQL crate (8e.17).

#![allow(dead_code, reason = "The modules join in the steps of the build of the source.")]

pub(crate) mod auth;
pub(crate) mod conn;
pub(crate) mod errors;
pub(crate) mod exec;
pub(crate) mod fixed;
pub(crate) mod frame;
pub(crate) mod grants;
pub(crate) mod probe;
pub(crate) mod session;
pub(crate) mod source;
pub(crate) mod version;
pub mod wire;

pub use frame::apply_time_series_rule;
pub use source::MySqlSource;

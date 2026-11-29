// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Kafka data source (section 8c).
pub mod api;
pub mod batch;
pub mod client;
pub mod codecs;
mod conn;
mod erased;
pub mod errors;
mod fake;
#[cfg(test)]
mod fake_broker;
pub mod iface;
pub mod probe;
pub mod sasl;
#[cfg(test)]
mod wire_cases;
pub mod wire;

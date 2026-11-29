// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Kafka data source (section 8c).
pub mod api;
pub mod batch;
pub mod codecs;
mod erased;
pub mod errors;
mod fake;
pub mod iface;
pub mod probe;
pub mod sasl;
pub mod wire;

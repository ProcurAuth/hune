// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Prometheus data source (section 8d). One kind serves Prometheus and each server that copies its HTTP API.
//! It reads data for panel queries and never writes.
//!
//! The client is code of Hune on the HTTP client of 8.3 (`hyper`, `rustls`). It uses no Prometheus crate. The
//! query language (7.50 to 7.59), the plan, the decoder of the answer and the frames live in `hune_core::prom`.
//!
//! # Modules and the sections that each one implements
//!
//! | Module | Sections | Job |
//! |---|---|---|
//! | `request` | 8d.5, 8d.15 | The closed enum [`PromRequest`], the table [`PROM_REQUESTS`] and the builder of the HTTP request. |
//! | `client` | 8d.4, 8d.7, 8d.15 | The trait [`PromClient`] and the real client [`HttpClient`] on the pool of 8.7. |
//! | `fake` | 8d.15 | A fake client that scripts answers, errors and delays, for the tests. |
//! | `errors` | 8d.8 | The error map by fault, status and class of failure. |
//! | `probe` | 8d.11 | The checks P0, P1 and P2. |
//! | `source` | 8d.2, 8d.9, 8d.11 | The type [`PromSource`]: state gate, admission, the query and the probe. |

mod client;
mod errors;
mod fake;
mod probe;
mod request;
mod source;

pub use client::{HttpClient, PromAnswer, PromClient, PromError, PromErrorClass};
pub use fake::{FakeProm, FakePromReply, FakePromSeen};
pub use request::{LabelName, PROM_REQUESTS, PromKind, PromRequest, PromRequestDef, TimeText};
pub use source::PromSource;

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The routes of the alert module (section 30) and their access questions (section 27).
//!
//! - [`limits`]: the bounds of 30.21 that are not keys.
//! - [`session`]: the member `alerting` of `GET /api/session` (30.18).

pub mod limits;
pub mod session;

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Redis query model (sections 7.80 to 7.89). The module does no I/O, reads no clock and uses no Redis
//! code. One kind serves Redis, KeyDB and Valkey (8f.1).
//!
//! # Modules and the sections that each one implements
//!
//! | Module | Sections | Job |
//! |---|---|---|
//! | [`pattern`] | 7.83, 13.13 | The key patterns, the lists `keys` and `redact`, and the type [`Key`]. |
//! | [`plan`] | 7.82 to 7.86, 8f.6 | The typed plan [`RedisPlan`] of an expanded query: the input of the source. |
//! | [`limits`] | 7.81, 8f.5, 8f.7 | The constants of the parser, the grammar and the client. |
//! | [`json`] | 7.81 | The strict parser of the query text with the limits of 7.81. |
//! | [`grammar`] | 7.82 to 7.87 | The allowlists, the checks RQ1 to RQ8, the string leaves, the plan of T1. |
//! | [`expand`] | 7.87 | The placeholders, the typed insertion and the property PR. |
//! | [`check`] | 7.89 | The checks at save RQ1 to RQ8 and the warnings. |
//!
//! # Use
//!
//! - Run time: [`prepare`] takes the SQL lines, a [`RedisExpandRequest`] and the [`KeyLists`] of the source.
//!   It gives the [`RedisPlan`] with the inspect text, or a [`RedisExpandError`] (`sql_invalid`,
//!   `variable_value_refused`, `bad_request`).
//! - Save: [`save_checks`] takes the SQL lines and a [`SaveContext`]. It gives the faults of 7.89 and the
//!   warnings. [`save_checks_into`] puts them into the bounded lists of a [`crate::report::SaveReport`]
//!   (4.35).

pub mod check;
pub mod expand;
pub mod grammar;
pub mod json;
pub mod limits;
pub mod pattern;
pub mod plan;

pub use check::{RedisSaveResult, RedisSaveWarning, SaveContext, save_checks, save_checks_into, save_checks_text};
pub use expand::{InvalidKind, RedisExpandError, RedisExpandRequest, RedisInvalid, RedisPrepared, prepare};

pub use pattern::{Key, KeyLists, KeyPattern, KeyRefusal, PatternError, PatternUse};
pub use plan::{
    CountPlan, GetPlan, HashField, HashFieldType, HashPlan, InfoField, InfoFieldType, InfoPlan, InfoSection, KeyColumn,
    KeyType, ListPlan, ListRange, RedisPlan, ScanPlan, SetPlan, ValueMode, ZOrder, ZSetPlan,
};

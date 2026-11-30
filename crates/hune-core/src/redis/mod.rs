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
//! | [`frame`] | 7.84 to 7.86, 7.88, 8f.7 | The number rule, the cells, the count of bytes and the builders of the frames. |
//! | [`info`] | 7.84 | The reader of the reply of INFO and the frame of `info`. |
//! | [`walk`] | 7.85, 7.86, 8f.7 | The bounded sets of the walks of SCAN, HSCAN and SSCAN. |
//!
//! # Use
//!
//! - Run time: [`prepare`] takes the SQL lines, a [`RedisExpandRequest`] and the [`KeyLists`] of the source.
//!   It gives the [`RedisPlan`] with the inspect text, or a [`RedisExpandError`] (`sql_invalid`,
//!   `variable_value_refused`, `bad_request`).
//! - Save: [`save_checks`] takes the SQL lines and a [`SaveContext`]. It gives the faults of 7.89 and the
//!   warnings. [`save_checks_into`] puts them into the bounded lists of a [`crate::report::SaveReport`]
//!   (4.35).
//! - Frames: the source decodes each reply into bytes and integers and gives them to a builder of [`frame`],
//!   [`info`] or [`walk`]. Each builder gives a [`Frame`](crate::frame::Frame) or a [`BuildFault`] (8f.9).

pub mod check;
pub mod expand;
pub mod frame;
pub mod grammar;
pub mod info;
pub mod json;
pub mod limits;
pub mod pattern;
pub mod plan;
pub mod walk;

pub use check::{RedisSaveResult, RedisSaveWarning, SaveContext, save_checks, save_checks_into, save_checks_text};
pub use expand::{InvalidKind, RedisExpandError, RedisExpandRequest, RedisInvalid, RedisPrepared, prepare};

pub use frame::{
    BuildFault, FrameCaps, KeyReplies, KeyRowsBuilder, ListBuilder, SlowlogBuilder, SlowlogEntry, ZSetBuilder,
    count_frame, dbsize_frame, hash_fields_frame, integer_cell, number_cell, slowlog_frame, value_column,
};
pub use info::{InfoEntry, info_frame, parse_info, parse_info_within};
pub use pattern::{Key, KeyLists, KeyPattern, KeyRefusal, PatternError, PatternUse};
pub use plan::{
    CountPlan, GetPlan, HashField, HashFieldType, HashPlan, InfoField, InfoFieldType, InfoPlan, InfoSection, KeyColumn,
    KeyType, ListPlan, ListRange, RedisPlan, ScanPlan, SetPlan, ValueMode, ZOrder, ZSetPlan,
};
pub use walk::{CountSet, HashScanBuilder, ScanKeys, SetBuilder, WalkMap};

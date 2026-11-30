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

pub mod limits;
pub mod pattern;
pub mod plan;

pub use pattern::{Key, KeyLists, KeyPattern, KeyRefusal, PatternError, PatternUse};
pub use plan::{
    CountPlan, GetPlan, HashField, HashFieldType, HashPlan, InfoField, InfoFieldType, InfoPlan, InfoSection, KeyColumn,
    KeyType, ListPlan, ListRange, RedisPlan, ScanPlan, SetPlan, ValueMode, ZOrder, ZSetPlan,
};

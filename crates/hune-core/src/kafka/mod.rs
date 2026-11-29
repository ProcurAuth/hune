// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Kafka query model (sections 7.16f and 7.38 to 7.47). The module does no I/O, reads no clock and
//! uses no Kafka code. One kind serves Apache Kafka and Redpanda (8c.1).
//!
//! # Modules and the sections that each one implements
//!
//! | Module | Sections | Job |
//! |---|---|---|
//! | [`record`] | 8c.6, 8c.17 | The record model [`KafkaRecord`] that the client of `hune-source` gives. |
//! | [`plan`] | 7.40 to 7.43, 8c.6 | The typed plan [`KafkaPlan`] of an expanded query: the input of the source. |
//! | [`limits`] | 7.39 | The constants of the parser and of the grammar. |
//! | [`json`] | 7.39 | The strict parser of the query text, the tree [`KValue`] and the writer of T1. |
//! | [`grammar`] | 7.40 to 7.45 | The allowlists, the checks KQ1 to KQ8, the string leaves, the plan of T1. |
//! | [`expand`] | 7.45, 7.46 | The macros, the placeholders, the typed insertion and the property PK. |
//! | [`check`] | 7.47 | The checks at save KQ1 to KQ8 and the warnings. |
//! | [`jsondoc`] | 7.16f, 7.42 | The compact JSON text of a value and the pointer lookup on it. |
//! | [`filter`] | 7.42 | The filter of a record. |
//! | [`frame`] | 7.16f, 7.41, 7.43, 8c.7 | The frames of `messages`, `offsets` and `lag`. |
//!
//! # Use
//!
//! - Run time: [`prepare`] takes the SQL lines and a [`KafkaExpandRequest`]. It gives the [`KafkaPlan`]
//!   or a [`KafkaExpandError`] (`sql_invalid`, `variable_value_refused`, `bad_request`). The source reads
//!   the records, gives each one to a [`MessagesFrameBuilder`], and sends the frame.
//! - Save: [`save_checks`] takes the SQL lines and a [`SaveContext`]. It gives the faults of 7.47 and the
//!   warnings. [`save_checks_into`] puts them into the bounded lists of a [`crate::report::SaveReport`]
//!   (4.35).

pub mod check;
pub mod expand;
pub mod filter;
pub mod frame;
pub mod grammar;
pub mod json;
pub mod jsondoc;
pub mod limits;
pub mod plan;
pub mod record;

pub use check::{KafkaSaveResult, KafkaSaveWarning, SaveContext, save_checks, save_checks_into, save_checks_text};
pub use expand::{InvalidKind, KafkaExpandError, KafkaExpandRequest, KafkaInvalid, prepare};
pub use filter::{CompiledFilter, filter_holds};
pub use frame::{
    BuildFault, FrameCaps, LagCommit, LagEnd, LagGroup, LagInput, LagTopic, MessagesFrameBuilder, PartitionOffsets,
    lag_frame, offsets_frame,
};
pub use json::{KValue, parse_text, to_query_json};
pub use jsondoc::{JsonDoc, JsonKind, JsonRef};
pub use plan::{
    BaseColumn, BytesMatch, FieldSpec, FieldType, Filter, FromSpec, JsonMatch, JsonScalar, KafkaPlan, KeyMode, LagBy,
    LagPlan, MessagesPlan, OffsetsPlan, Order, PlanBody, Pointer, UntilSpec, ValueMode,
};
pub use record::{KafkaHeader, KafkaRecord};

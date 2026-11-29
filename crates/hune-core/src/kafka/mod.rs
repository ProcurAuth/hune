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

pub mod check;
pub mod expand;
pub mod filter;
pub mod grammar;
pub mod json;
pub mod jsondoc;
pub mod limits;
pub mod plan;
pub mod record;

pub use plan::{
    BaseColumn, BytesMatch, FieldSpec, FieldType, Filter, FromSpec, JsonMatch, JsonScalar, KafkaPlan, KeyMode, LagBy,
    LagPlan, MessagesPlan, OffsetsPlan, Order, PlanBody, Pointer, UntilSpec, ValueMode,
};
pub use record::{KafkaHeader, KafkaRecord};

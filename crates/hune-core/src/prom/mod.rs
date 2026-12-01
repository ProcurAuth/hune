// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Prometheus query model (sections 7.50 to 7.59). The module does no I/O and reads no clock. One kind serves
//! Prometheus and the servers that copy its HTTP API (8d.1).
//!
//! | Module | Sections | Job |
//! |---|---|---|
//! | [`plan`] | 7.51, 7.56, 7.58, 8d.5 | The plan of one request: the input of the source. |
//! | [`answer`] | 7.57, 7.58, 8d.6, 8d.11 | The decoder of an answer, the frame builder and the checks of the probe. |
//! | [`expand`] | 7.51 to 7.56 | The step, the macros, the placeholders, the escapes, the property PP and the plan. |
//! | `frame` | 7.57, 7.58, 8d.6 | The frame builders and the count of bytes. |
//! | `wire` | 8d.6 | The reader of the JSON of an answer. |
//! | [`check`] | 7.59 | The checks at save PR1 to PR6 and the warnings. |
//! | [`lexer`] | 7.52 | The PromQL lexer and the places of the strings. |
//! | [`macros`] | 7.54 | The macros and the text of a duration. |

pub mod answer;
pub mod check;
pub mod expand;
pub mod form;
mod frame;
pub mod lexer;
pub mod macros;
pub mod matcher;
pub mod plan;
mod wire;

pub use answer::{
    AnswerFault, FrameCaps, MAX_PROM_LABEL_COLUMNS, ProbeFault, check_buildinfo, check_flags, check_vector_one,
    decode_frame, decode_frame_owned,
};
pub use check::{
    PromItem, PromSaveResult, PromSaveWarning, PromWarning, SaveContext, instant_fault, save_checks, save_checks_adhoc,
    save_checks_into, save_checks_into_adhoc,
};
pub use expand::{MAX_PROM_URL_QUERY_BYTES, PromExpandError, PromExpandRequest, PromInvalid, PromUse, prepare};
pub use plan::{InstantPlan, LabelValuesPlan, LabelsPlan, PromPlan, RangePlan, seconds_text};

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The routes of the alert module (section 30) and their access questions (section 27).
//!
//! - [`gate`]: the questions of 27.7 to 27.18, the display filter of 27.14 and the flags of 27.15a.
//! - [`prepass`]: the pre-pass of 27.9.
//! - [`check`]: the checks of 22.4 in `spawn_blocking` and the check after the validation.
//! - [`list`], [`docs`]: the list and the document routes (30.4 to 30.11).
//! - [`status`]: the member `status` of an alert and the member `alerting` (30.4).
//! - [`limits`]: the bounds of 30.21 that are not keys.
//! - [`session`]: the member `alerting` of `GET /api/session` (30.18).

pub mod check;
pub mod common;
pub mod docs;
pub mod gate;
pub mod limits;
pub mod list;
pub mod prepass;
pub mod session;
pub mod status;

use crate::server::ctx::{Ctx, Request};
use crate::server::error::ApiError;
use crate::server::response::Response;
use crate::server::route::RouteId;

/// Calls the handler of a route of 30.3.
pub async fn dispatch(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    match ctx.route.id {
        RouteId::AlertsList => list::list(ctx, req).await,
        RouteId::AlertCreate => docs::create(ctx, req).await,
        RouteId::AlertGet => docs::get(ctx, req).await,
        RouteId::AlertSave => docs::save(ctx, req).await,
        RouteId::AlertDelete => docs::delete(ctx, req).await,
        RouteId::AlertHistory => docs::history(ctx, req).await,
        RouteId::AlertVersion => docs::version(ctx, req).await,
        RouteId::AlertRestore => docs::restore(ctx, req).await,
        RouteId::AlertMove => docs::move_to(ctx, req).await,
        RouteId::AlertControl => docs::control(ctx, req).await,
        RouteId::AlertValidate => docs::validate(ctx, req).await,
        _ => crate::server::handlers::stubs::todo(ctx, req).await,
    }
}

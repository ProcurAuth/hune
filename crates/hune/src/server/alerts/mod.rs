// SPDX-License-Identifier: MIT OR Apache-2.0
//! The routes of the alert module (section 30) and their access questions (section 27).
//!
//! - [`gate`]: the questions of 27.7 to 27.18, the display filter of 27.14 and the flags of 27.15a.
//! - [`prepass`]: the pre-pass of 27.9.
//! - [`check`]: the checks of 22.4 in `spawn_blocking` and the check after the validation.
//! - [`list`], [`docs`]: the list and the document routes (30.4 to 30.11).
//! - [`channels`], [`channel_test`], [`targets`]: the channel routes: the list, the sends, the test and the picker (30.17).
//! - [`status`]: the member `status` of an alert and the member `alerting` (30.4).
//! - [`limits`]: the bounds of 30.21 that are not keys.
//! - [`session`]: the member `alerting` of `GET /api/session` (30.18).

pub mod channel_test;
pub mod channels;
pub mod charts;
pub mod check;
pub mod common;
pub mod docs;
pub mod dry_run;
pub mod gate;
pub mod incidents;
pub mod limits;
pub mod list;
pub mod prepass;
pub mod run_query;
pub mod session;
pub mod silences;
pub mod status;
pub mod targets;
pub mod visibility;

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
        RouteId::AlertDryRun => dry_run::dry_run(ctx, req).await,
        RouteId::AlertRunQuery => run_query::run_query(ctx, req).await,
        RouteId::AlertValues => charts::values(ctx, req).await,
        RouteId::AlertRuns => charts::runs(ctx, req).await,
        RouteId::FolderValues => charts::folder_values(ctx, req).await,
        RouteId::IncidentsList => incidents::list(ctx, req).await,
        RouteId::IncidentGet => incidents::get(ctx, req).await,
        RouteId::SilencesList => silences::list(ctx, req).await,
        RouteId::SilenceCreate => silences::create(ctx, req).await,
        RouteId::SilenceCancel => silences::cancel(ctx, req).await,
        RouteId::ChannelsList => channels::list(ctx, req).await,
        RouteId::ChannelSends => channels::sends(ctx, req).await,
        RouteId::ChannelTest => channel_test::test(ctx, req).await,
        RouteId::ChannelTargets => targets::targets(ctx, req).await,
        RouteId::ChannelTargetsFind => targets::find(ctx, req).await,
        _ => Err(ApiError::internal()),
    }
}

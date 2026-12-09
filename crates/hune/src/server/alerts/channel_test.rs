// SPDX-License-Identifier: MIT OR Apache-2.0
//! The test send of a channel (28.10, 30.17): `POST /api/channels/{name}/test`.
//!
//! The body has three forms. The form `fixed` is `{}` for a fixed channel. The form `bot` is `{"to"}` for a bot with no
//! lock: it sends the fixed text of a bot page. The form `alert` is `{"to", "alert"}` for a bot, and `{"alert"}` for a
//! fixed channel with a template: it sends the real message of the draft with the marker TEST. The route has no free
//! text. The right is `channel.notify` on the channel, and no other right.
//!
//! The order of the checks is the order of 30.17: the body (size, JSON, members), then the name and the question, then
//! the block against the form (28.10 rule 13), then the draft `alert` with the validator of the alerts. The route takes
//! the place of the test and the spacing only after these checks, so a refused body never uses the spacing.

use super::channels::{Role, TestSend, path_channel, role_of};
use super::common::{self, rfc3339};
use super::gate;
use crate::alerting::channels::channel_type as type_of;
use crate::alerting::render::{self, BOT_TEST_TEXT};
use crate::server::ctx::{Ctx, Request};
use crate::server::error::{ApiError, Code};
use crate::server::json::{Member, Shape, parse_and_check};
use crate::server::response::{Response, json_response};
use http::StatusCode;
use hune_core::alert::message::ChannelType;
use hune_core::alert::template::{self, Member as Text};
use hune_core::alert::{Alert, class_s_write};
use hune_core::document::TextEnum;
use hune_core::error::{ErrorCode, ValidationError};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Instant;

static TEXT: Shape = Shape::Str { min_chars: 0, max_chars: 1_000 };
static ALERT_MEMBERS: [Member; 6] = [
    Member { name: "uid", shape: Shape::Str { min_chars: 0, max_chars: 100 }, required: true },
    Member { name: "title", shape: TEXT, required: true },
    Member { name: "unit", shape: Shape::Str { min_chars: 0, max_chars: 100 }, required: false },
    Member { name: "message", shape: TEXT, required: false },
    Member { name: "series_line", shape: TEXT, required: false },
    Member {
        name: "steps",
        shape: Shape::Int { min: 1, max: hune_core::limits::MAX_NOTIFY_STEPS as i64 },
        required: true,
    },
];
static TEST_MEMBERS: [Member; 2] = [
    Member { name: "to", shape: Shape::Str { min_chars: 0, max_chars: 64 }, required: false },
    Member { name: "alert", shape: Shape::Object(&ALERT_MEMBERS), required: false },
];
static TEST_SHAPE: Shape = Shape::Object(&TEST_MEMBERS);

/// The form of a test (28.10): the member `form` of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Fixed,
    Bot,
    Alert,
}

impl Form {
    fn as_str(self) -> &'static str {
        match self {
            Form::Fixed => "fixed",
            Form::Bot => "bot",
            Form::Alert => "alert",
        }
    }
}

#[derive(Serialize)]
struct TestAnswer<'a> {
    channel: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    form: &'static str,
    sent: bool,
    at: String,
    elapsed_ms: u64,
}

/// `400 bad_request` with one error at a pointer (28.10 rule 13).
fn bad(message: &str, pointer: &str, code: ErrorCode, detail: impl Into<String>) -> ApiError {
    ApiError::bad_request_errors(message, &[ValidationError::new(pointer, code, detail)])
}

/// The check of `to` against the form of the type of the bot (22.2 rule 9): `^-?[0-9]{1,20}$` for a Telegram chat, and
/// `^[0-9]{1,20}$` for a Discord channel.
fn check_to(to: &str, ty: ChannelType) -> Result<(), ApiError> {
    let ok = match ty {
        ChannelType::Telegram => crate::alerting::channels::is_chat_id(to),
        _ => crate::alerting::channels::is_channel_id(to),
    };
    if ok {
        return Ok(());
    }
    let form = if ty == ChannelType::Telegram { "^-?[0-9]{1,20}$" } else { "^[0-9]{1,20}$" };
    Err(bad("The member to is not valid.", "/to", ErrorCode::BadFormat, format!("to must match {form}")))
}

/// The form of the request for the block (28.10 rule 13): a bot with no lock needs `to`, and a block with a lock or a
/// fixed channel takes no `to`. A request with `alert` for a block of the type `portal` or `webhook` is refused,
/// because these types have no template (28.10 rule 14).
fn form_of(role: Role, ty: ChannelType, to: Option<&str>, has_alert: bool) -> Result<Form, ApiError> {
    if has_alert && matches!(ty, ChannelType::Portal | ChannelType::Webhook) {
        return Err(bad(
            "A channel of this type has no template.",
            "/alert",
            ErrorCode::NotPermitted,
            "alert is for a channel with a template: telegram, discord or email",
        ));
    }
    match (role, to, has_alert) {
        (Role::Bot, None, _) => {
            Err(bad("A bot needs the member to.", "/to", ErrorCode::MissingMember, "to is necessary for a bot"))
        }
        (Role::Bot, Some(_), false) => Ok(Form::Bot),
        (Role::Bot, Some(_), true) => Ok(Form::Alert),
        (Role::Locked | Role::Fixed, Some(_), _) => Err(bad(
            "This channel has no member to.",
            "/to",
            ErrorCode::NotPermitted,
            "a channel with a lock or a fixed channel takes no to",
        )),
        (Role::Locked | Role::Fixed, None, false) => Ok(Form::Fixed),
        (Role::Locked | Role::Fixed, None, true) => Ok(Form::Alert),
    }
}

/// The alert of the member `alert`: a draft that has the same members as the member `alert` of the body (30.17), in the
/// form of a document, with one query and one condition that no test reads, and one text item in each of `steps`
/// escalation steps. The class S checks of the validator (22.4) check each text of the draft with the rules of 22.2 and
/// of 28.3 rules 22 and 27, so the test and a save give the same errors.
fn draft(member: &Value) -> Value {
    let text = |name: &str| member.get(name).cloned().filter(Value::is_string);
    let steps = member.get("steps").and_then(Value::as_u64).unwrap_or(1).clamp(1, 4);
    let notify: Vec<Value> = (0..steps)
        .map(|i| json!({ "after": if i == 0 { "0m".to_owned() } else { format!("{i}m") }, "channels": [format!("step-{}", i + 1)] }))
        .collect();
    let mut doc = json!({
        "format_version": 1,
        "uid": text("uid").unwrap_or(Value::Null),
        "title": text("title").unwrap_or(Value::Null),
        "enabled": true,
        "unit": text("unit").unwrap_or_else(|| Value::from("none")),
        "every": "1m",
        "queries": [{ "ref": "A", "source": "draft", "format": "time_series", "sql": ["SELECT 1"],
            "time_from": "now-5m", "min_interval": null, "max_data_points": 10 }],
        "expressions": [
            { "ref": "B", "kind": "reduce", "input": "A", "function": "mean", "mode": "drop_non_numeric" },
            { "ref": "C", "kind": "threshold", "input": "B", "steps": [{ "severity": "warning", "is": "above", "values": [1] }] }
        ],
        "condition": "C",
        "fire_after": null,
        "keep_firing_for": null,
        "if_no_data": "error",
        "if_error": "error",
        "notify": notify,
    });
    if let (Some(map), Some(m)) = (doc.as_object_mut(), text("message")) {
        map.insert("message".to_owned(), m);
    }
    if let (Some(map), Some(l)) = (doc.as_object_mut(), text("series_line")) {
        map.insert("series_line".to_owned(), l);
    }
    doc
}

/// Checks the draft `alert` of the body with the validator of the alerts and gives the typed alert (28.10 rule 6). The
/// errors have the pointer of the member below `/alert`. The longest text of the Message and of the Line is checked
/// against the channel of the test (28.3 rules 27 and 28), as a save checks it against each channel of `notify`.
fn check_draft(member: &Value, name: &str, ty: ChannelType) -> Result<Alert, ApiError> {
    let bytes = serde_json::to_vec(&draft(member)).map_err(|_| ApiError::internal())?;
    let alert = match class_s_write(&bytes, None) {
        Ok(a) => a,
        Err(errors) => {
            let known = ["/uid", "/title", "/unit", "/message", "/series_line"];
            // An error of a part that the draft fills itself is a fault of Hune, never of the request.
            if errors.iter().any(|e| !known.iter().any(|k| e.pointer == *k || e.pointer.starts_with(&format!("{k}/"))))
            {
                return Err(ApiError::internal());
            }
            let errors: Vec<ValidationError> = errors
                .into_iter()
                .map(|mut e| {
                    e.pointer = format!("/alert{}", e.pointer);
                    e
                })
                .collect();
            return Err(ApiError::bad_request_errors("The member alert breaks a rule of the alert format.", &errors));
        }
    };
    for (member, text) in [(Text::Message, &alert.message), (Text::SeriesLine, &alert.series_line)] {
        let Some(text) = text else { continue };
        let Ok(parsed) = template::parse(text, member) else { continue };
        if let Some(fault) = template::first_length_fault(member, &parsed, [(name, ty)]) {
            return Err(bad(
                "The member alert breaks a rule of the alert format.",
                &format!("/alert{}", member.pointer()),
                ErrorCode::OutOfRange,
                fault.message(),
            ));
        }
    }
    Ok(alert)
}

/// `POST /api/channels/{name}/test` (30.17, 28.10): `channel.notify` on C(name) and no other question.
pub async fn test(ctx: Ctx, req: Request) -> Result<Response, ApiError> {
    let body = parse_and_check(&req.body, &TEST_SHAPE, &[])?;
    let keys = common::keys(&ctx)?;
    let channel = path_channel(&ctx, keys)?;
    gate::channel(&ctx, &channel.name).await?;
    let ty = type_of(&channel.kind);
    let to = body.value.get("to").and_then(Value::as_str);
    let alert = body.value.get("alert");
    let form = form_of(role_of(channel), ty, to, alert.is_some())?;
    if let Some(to) = to {
        check_to(to, ty)?;
    }
    let alert_text = match alert {
        Some(member) => {
            let draft = check_draft(member, &channel.name, ty)?;
            let k = hune_core::alert::message::Keys {
                public_url: &keys.public_url,
                max_series_listed: keys.max_series_listed,
            };
            Some(render::test_text(&draft, ty, &k, common::now()))
        }
        None => None,
    };
    let what = match (form, &alert_text) {
        (Form::Fixed, _) => TestSend::Fixed,
        (Form::Bot, _) => TestSend::Text { text: BOT_TEST_TEXT, to },
        (Form::Alert, Some(text)) => TestSend::Text { text, to },
        (Form::Alert, None) => return Err(ApiError::internal()),
    };
    let _place = ctx.state.channel_tests().take(&channel.name, 0)?;
    let at = common::now();
    let started = Instant::now();
    let attempt = ctx.state.test_sender().send(channel, at, what).await;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let kind = ty.as_str();
    let result = if attempt.failure.is_none() { "ok" } else { "failed" };
    ctx.state.metrics.alert.channel_tests.inc(&[channel.name.as_str(), result]);
    // 28.10 rule 11 and the fields of 26.19: a test has no incident, no message and no step, and one attempt.
    let event = |name: &'static str, level| {
        ctx.state
            .logger
            .event(level, name)
            .request_id(&ctx.request_id)
            .field("channel", channel.name.as_str())
            .field("channel_type", kind)
            .field("incident", Value::Null)
            .field("message", Value::Null)
            .field("kind", "test")
            .field("step", Value::Null)
            .field("attempt", 1)
    };
    let status = attempt.status.map_or(Value::Null, Value::from);
    let Some(failure) = attempt.failure else {
        event("notification.sent", crate::config::LogLevel::Info)
            .field("status", status)
            .field("duration_ms", elapsed_ms)
            .emit();
        let answer =
            TestAnswer { channel: &channel.name, kind, form: form.as_str(), sent: true, at: rfc3339(at), elapsed_ms };
        return Ok(json_response(StatusCode::OK, &answer));
    };
    let class = failure.class.as_str();
    event("notification.failed", crate::config::LogLevel::Warn)
        .field("final", true)
        .field("class", class)
        .field("status", status.clone())
        .opt_str("remote_code", attempt.remote_code.as_deref())
        .field("duration_ms", elapsed_ms)
        .emit();
    let message = match attempt.status {
        Some(s) => format!("The test message did not reach the channel: status {s}, class {class}."),
        None => format!("The test message did not reach the channel: class {class}."),
    };
    Err(ApiError::new(Code::ChannelFailed, message)
        .with("channel", channel.name.clone())
        .with("reason", class)
        .with("status", status)
        .with("remote_code", attempt.remote_code.map_or(Value::Null, Value::from)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(extra: Value) -> Value {
        let mut v = json!({ "uid": "orders-backlog", "title": "Orders backlog", "steps": 2 });
        for (k, x) in extra.as_object().cloned().unwrap_or_default() {
            v[k.as_str()] = x;
        }
        v
    }

    #[test]
    fn the_draft_is_a_valid_alert_for_each_count_of_steps() {
        for steps in 1..=4 {
            let m = member(
                json!({ "steps": steps, "unit": "percent", "message": "{{title}}: {{count}}", "series_line": "{{key}} is {{value}}" }),
            );
            let alert = check_draft(&m, "ops", ChannelType::Telegram).unwrap();
            assert_eq!(alert.notify.len(), steps);
            assert_eq!(alert.uid.as_str(), "orders-backlog");
            assert_eq!(alert.message.as_deref(), Some("{{title}}: {{count}}"));
        }
        let alert = check_draft(&member(json!({})), "ops", ChannelType::Discord).unwrap();
        assert_eq!((alert.unit.as_str(), alert.message.is_none(), alert.series_line.is_none()), ("none", true, true));
    }

    #[test]
    fn a_bad_value_gives_the_error_of_the_validator_below_alert() {
        let errors = |m: Value, ty| match check_draft(&m, "ops", ty) {
            Ok(_) => panic!("valid"),
            Err(e) => e.body()["error"]["errors"].as_array().cloned().unwrap_or_default(),
        };
        let at = |m: Value, ty| {
            let e = errors(m, ty);
            (e[0]["pointer"].as_str().unwrap().to_owned(), e[0]["code"].as_str().unwrap().to_owned())
        };
        assert_eq!(
            at(member(json!({ "uid": "Bad Uid" })), ChannelType::Telegram),
            ("/alert/uid".into(), "bad_format".into())
        );
        assert_eq!(at(member(json!({ "title": "" })), ChannelType::Telegram).0, "/alert/title");
        assert_eq!(at(member(json!({ "unit": "furlongs" })), ChannelType::Telegram).0, "/alert/unit");
        assert_eq!(
            at(member(json!({ "message": "{{lag}}" })), ChannelType::Telegram),
            ("/alert/message".into(), "bad_format".into())
        );
        assert_eq!(at(member(json!({ "series_line": "{{title}}{{" })), ChannelType::Telegram).0, "/alert/series_line");
        assert_eq!(at(member(json!({ "message": "x".repeat(501) })), ChannelType::Telegram).0, "/alert/message");
        // 28.3 rule 27: eight times `{{title}}` is 2,556 units on Discord and 1,532 on Telegram.
        let eight = ["{{title}}"; 8].join(" ");
        let discord = errors(member(json!({ "message": eight.clone() })), ChannelType::Discord);
        assert_eq!(discord[0]["code"], "out_of_range");
        assert_eq!(discord[0]["pointer"], "/alert/message");
        assert!(discord[0]["message"].as_str().unwrap().contains("2,556"), "{discord:?}");
        assert!(check_draft(&member(json!({ "message": eight })), "ops", ChannelType::Telegram).is_ok());
        // The email type has no limit.
        assert!(check_draft(&member(json!({ "message": eight })), "ops", ChannelType::Email).is_ok());
    }

    #[test]
    fn the_form_follows_the_block_and_the_body() {
        use ChannelType::{Discord, Email, Portal, Telegram, Webhook};
        let f = |role, ty, to, alert| {
            form_of(role, ty, to, alert).map_err(|e| e.body()["error"]["errors"][0]["pointer"].clone())
        };
        assert_eq!(f(Role::Fixed, Email, None, false), Ok(Form::Fixed));
        assert_eq!(f(Role::Locked, Telegram, None, false), Ok(Form::Fixed));
        assert_eq!(f(Role::Bot, Telegram, Some("-1"), false), Ok(Form::Bot));
        assert_eq!(f(Role::Bot, Discord, Some("1"), true), Ok(Form::Alert));
        assert_eq!(f(Role::Fixed, Email, None, true), Ok(Form::Alert));
        assert_eq!(f(Role::Locked, Discord, None, true), Ok(Form::Alert));
        assert_eq!(f(Role::Bot, Telegram, None, false), Err(json!("/to")));
        assert_eq!(f(Role::Bot, Telegram, None, true), Err(json!("/to")));
        assert_eq!(f(Role::Fixed, Email, Some("1"), false), Err(json!("/to")));
        assert_eq!(f(Role::Locked, Telegram, Some("1"), true), Err(json!("/to")));
        assert_eq!(f(Role::Fixed, Portal, None, true), Err(json!("/alert")));
        assert_eq!(f(Role::Fixed, Webhook, None, true), Err(json!("/alert")));
        assert_eq!(f(Role::Fixed, Portal, None, false), Ok(Form::Fixed));
    }

    #[test]
    fn to_has_the_form_of_the_type() {
        assert!(check_to("-1001234567890", ChannelType::Telegram).is_ok());
        assert!(check_to("311", ChannelType::Discord).is_ok());
        for bad in ["-311", "@name", "", "12345678901234567890123", "1 2", "0x1"] {
            assert!(check_to(bad, ChannelType::Discord).is_err(), "{bad}");
        }
        assert!(check_to("@name", ChannelType::Telegram).is_err());
        assert!(check_to("--1", ChannelType::Telegram).is_err());
    }
}

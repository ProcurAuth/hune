// SPDX-License-Identifier: MIT OR Apache-2.0
//! A fake client that returns scripted answers, errors and delays and records each request (8d.15).
//!
//! The fake acts as the real client does at its edges: a body above `max_body` is `TooLarge`, a status 3xx is
//! `Redirect`, a body of an answer with a status other than 200 is cut at 16 KiB, and a delay or a hang ends at the
//! deadline with `Timeout`. The unit tests of the source and of the server use it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::{Instant, sleep_until, timeout_at};

use crate::prometheus::client::{ERROR_BODY_CAP, PromAnswer, PromClient, PromError, PromErrorClass};
use crate::prometheus::request::{PromKind, PromRequest};

/// One scripted reply.
#[derive(Debug, Clone)]
pub enum FakePromReply {
    /// An answer with a status, a content type and a body.
    Answer {
        /// The HTTP status.
        status: u16,
        /// The `Content-Type`, or `None` for no header.
        content_type: Option<String>,
        /// The body.
        body: Vec<u8>,
    },
    /// A failure of the client.
    Error(PromError),
    /// The reply after a delay.
    Delay(Duration, Box<FakePromReply>),
    /// No answer: the request waits for its deadline.
    Hang,
}

impl FakePromReply {
    /// A status 200 with the type `application/json`.
    pub fn json(body: impl Into<String>) -> FakePromReply {
        FakePromReply::status(200, body)
    }

    /// An answer of `application/json` with a status.
    pub fn status(status: u16, body: impl Into<String>) -> FakePromReply {
        FakePromReply::Answer {
            status,
            content_type: Some("application/json".to_owned()),
            body: body.into().into_bytes(),
        }
    }

    /// An answer with a status, a content type and a body, as given.
    pub fn raw(status: u16, content_type: Option<&str>, body: &[u8]) -> FakePromReply {
        FakePromReply::Answer { status, content_type: content_type.map(str::to_owned), body: body.to_vec() }
    }

    /// A failure of the client.
    pub fn error(class: PromErrorClass, message: &str) -> FakePromReply {
        FakePromReply::Error(PromError::new(class, message))
    }

    /// This reply after `d`.
    pub fn after(self, d: Duration) -> FakePromReply {
        FakePromReply::Delay(d, Box::new(self))
    }
}

/// One request that the fake received.
#[derive(Debug, Clone)]
pub struct FakePromSeen {
    /// The request.
    pub request: PromRequest,
    /// The `max_body` of the call.
    pub max_body: u64,
    /// The deadline of the call.
    pub deadline: Instant,
}

#[derive(Default)]
struct State {
    queues: HashMap<PromKind, VecDeque<FakePromReply>>,
    defaults: HashMap<PromKind, FakePromReply>,
    seen: Vec<FakePromSeen>,
}

/// The fake client. A clone shares the script and the record.
#[derive(Clone, Default)]
pub struct FakeProm {
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for FakeProm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeProm").field("requests", &self.seen().len()).finish()
    }
}

impl FakeProm {
    /// Makes a fake with no script.
    pub fn new() -> FakeProm {
        FakeProm::default()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues a reply for the next request of `kind`.
    pub fn push(&self, kind: PromKind, reply: FakePromReply) {
        self.state().queues.entry(kind).or_default().push_back(reply);
    }

    /// Sets the reply for each request of `kind` that has no queued reply.
    pub fn set_default(&self, kind: PromKind, reply: FakePromReply) {
        self.state().defaults.insert(kind, reply);
    }

    /// Sets the replies of a healthy Prometheus: the three probe requests pass (8d.11).
    pub fn healthy(&self) {
        self.set_default(
            PromKind::BuildInfo,
            FakePromReply::json(r#"{"status":"success","data":{"version":"3.16.0"}}"#),
        );
        self.set_default(
            PromKind::Query,
            FakePromReply::json(
                r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1794212000,"1"]}]}}"#,
            ),
        );
        self.set_default(
            PromKind::Flags,
            FakePromReply::json(
                r#"{"status":"success","data":{"enable-feature":"","web.enable-admin-api":"false","web.enable-lifecycle":"false","web.enable-otlp-receiver":"false","web.enable-remote-write-receiver":"false"}}"#,
            ),
        );
    }

    /// Gives the requests received so far, oldest first.
    pub fn seen(&self) -> Vec<FakePromSeen> {
        self.state().seen.clone()
    }

    /// Gives the requests of one kind, oldest first.
    pub fn seen_of(&self, kind: PromKind) -> Vec<FakePromSeen> {
        self.seen().into_iter().filter(|s| s.request.kind() == kind).collect()
    }

    fn next_reply(&self, request: &PromRequest, max_body: u64, deadline: Instant) -> Option<FakePromReply> {
        let mut st = self.state();
        st.seen.push(FakePromSeen { request: request.clone(), max_body, deadline });
        let kind = request.kind();
        st.queues.get_mut(&kind).and_then(VecDeque::pop_front).or_else(|| st.defaults.get(&kind).cloned())
    }
}

impl PromClient for FakeProm {
    async fn send(&self, request: &PromRequest, max_body: u64, deadline: Instant) -> Result<PromAnswer, PromError> {
        let timeout = || PromError::new(PromErrorClass::Timeout, "The request passed its deadline.");
        let Some(mut reply) = self.next_reply(request, max_body, deadline) else {
            return Err(PromError::new(PromErrorClass::Network, "The fake client has no reply for this request."));
        };
        loop {
            match reply {
                FakePromReply::Delay(d, next) => {
                    if timeout_at(deadline, sleep_until(Instant::now() + d)).await.is_err() {
                        return Err(timeout());
                    }
                    reply = *next;
                }
                FakePromReply::Hang => {
                    tokio::time::sleep_until(deadline).await;
                    return Err(timeout());
                }
                FakePromReply::Error(e) => return Err(e),
                FakePromReply::Answer { status, content_type, mut body } => {
                    if (300..400).contains(&status) {
                        let mut e = PromError::new(PromErrorClass::Redirect, "The source answered with a redirect.");
                        e.status = Some(status);
                        return Err(e);
                    }
                    if status == 200 {
                        if body.len() as u64 > max_body {
                            return Err(PromError::new(
                                PromErrorClass::TooLarge,
                                format!("The answer is larger than the limit of {max_body} bytes."),
                            ));
                        }
                    } else {
                        body.truncate(max_body.min(ERROR_BODY_CAP) as usize);
                    }
                    return Ok(PromAnswer { status, content_type, body });
                }
            }
        }
    }
}

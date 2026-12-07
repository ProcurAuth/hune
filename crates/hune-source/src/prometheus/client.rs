// SPDX-License-Identifier: MIT OR Apache-2.0
//! The narrow client of a Prometheus source (8d.15) and the real client on the connections of 8.7.
//!
//! The trait [`PromClient`] has one operation: it sends one request of the closed enum and reads the body. The
//! real client [`HttpClient`] follows no redirect, reads the body with a cap, and stops at a deadline. A drop of
//! the future closes the connection, so the server stops the query (8d.7). A request goes again one time only,
//! and only when a reused connection failed before Hune wrote the request (8.7).

use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use http::header::{CONNECTION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE};
use http_body_util::BodyExt;
use tokio::time::{Instant, timeout_at};

use crate::config::PromSourceConfig;
use crate::conn::{Conn, ConnectError, Connector, IDLE_TIMEOUT, Pool};
use crate::error::SourceSetupError;
use crate::prometheus::fake::FakeProm;
use crate::prometheus::request::{PromRequest, PromTemplate};

/// The most bytes of the body of an answer with a status other than 200 that the client keeps (8d.8).
pub(crate) const ERROR_BODY_CAP: u64 = 16 * 1024;

/// The first capacity of the buffer of a body with no `Content-Length`.
const FIRST_BODY_CAPACITY: u64 = 16 * 1024;

/// The status and the body of one answer, before the decoder of `hune-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromAnswer {
    /// The HTTP status.
    pub status: u16,
    /// The value of the header `Content-Type`, when the answer has one.
    pub content_type: Option<String>,
    /// The body. For the status 200 it has `max_body` bytes at most. For another status the client keeps at most
    /// 16 KiB and cuts the rest.
    pub body: Vec<u8>,
}

/// The class of a failure of the client (8d.15). The error map of 8d.8 reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromErrorClass {
    /// A refused, reset or timed-out connection, or a broken HTTP exchange.
    Network,
    /// A TLS fault other than the certificate check.
    Tls,
    /// A failed certificate check.
    Certificate,
    /// The deadline passed.
    Timeout,
    /// The body is above `max_body`.
    TooLarge,
    /// The status is 3xx. The client follows no redirect.
    Redirect,
    /// The connection closed before the answer ended.
    Closed,
    /// The answer has a content encoding that Hune did not ask for.
    Encoding,
    /// Hune could not build the request.
    Request,
}

/// The failure of one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromError {
    /// The class.
    pub class: PromErrorClass,
    /// One English sentence. It holds no secret and no byte of the answer.
    pub message: String,
    /// The HTTP status, for the class `Redirect`.
    pub status: Option<u16>,
}

impl PromError {
    /// Makes an error of a class.
    pub fn new(class: PromErrorClass, message: impl Into<String>) -> PromError {
        PromError { class, message: message.into(), status: None }
    }
}

impl fmt::Display for PromError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.class, self.message)
    }
}

impl std::error::Error for PromError {}

impl From<ConnectError> for PromError {
    fn from(e: ConnectError) -> PromError {
        match e {
            ConnectError::Unavailable(m) => {
                let class =
                    if m.starts_with("The TLS handshake") { PromErrorClass::Tls } else { PromErrorClass::Network };
                PromError::new(class, m)
            }
            ConnectError::Misconfigured(m) => PromError::new(PromErrorClass::Certificate, m),
        }
    }
}

/// The narrow client of a Prometheus source. No method writes data.
pub trait PromClient: Send + Sync {
    /// Sends one request and reads the body, with at most `max_body` bytes and a stop at `deadline` (8d.7).
    fn send(
        &self,
        request: &PromRequest,
        max_body: u64,
        deadline: Instant,
    ) -> impl Future<Output = Result<PromAnswer, PromError>> + Send;
}

struct HttpInner {
    template: PromTemplate,
    connector: Connector,
    pool: Pool,
}

/// The real client: HTTP/1.1 on the pool of 8.7. A clone shares the pool.
#[derive(Clone)]
pub struct HttpClient {
    inner: Arc<HttpInner>,
}

impl fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClient").field("template", &self.inner.template).finish()
    }
}

impl HttpClient {
    /// Makes the client from the block. It opens no connection.
    ///
    /// # Errors
    /// The TLS settings do not match the scheme, or a name or a secret cannot go in an HTTP header.
    pub fn new(cfg: &PromSourceConfig) -> Result<HttpClient, SourceSetupError> {
        let template = PromTemplate::new(cfg)?;
        let connector = Connector::new(cfg)?;
        let pool = Pool::new(cfg.limits.max_concurrent as usize, IDLE_TIMEOUT);
        Ok(HttpClient { inner: Arc::new(HttpInner { template, connector, pool }) })
    }

    /// Gives the number of idle connections in the pool.
    pub fn idle_connections(&self) -> usize {
        self.inner.pool.idle_count()
    }

    /// Closes the idle connections. The source calls it when its state changes to `misconfigured` (8d.11).
    pub fn close_idle(&self) {
        self.inner.pool.clear();
    }

    async fn checkout(&self, fresh_only: bool) -> Result<(Conn, bool), ConnectError> {
        if !fresh_only && let Some(c) = self.inner.pool.take() {
            return Ok((c, true));
        }
        Ok((self.inner.connector.connect().await?, false))
    }
}

impl PromClient for HttpClient {
    async fn send(&self, request: &PromRequest, max_body: u64, deadline: Instant) -> Result<PromAnswer, PromError> {
        let inner = &*self.inner;
        let timeout = || PromError::new(PromErrorClass::Timeout, "The request passed its deadline.");
        // A request goes again one time only, and only when a reused connection failed before Hune wrote the
        // request (8.7).
        let mut retried = false;
        let mut fresh_only = false;
        let (conn, response) = loop {
            let (mut conn, reused) = match timeout_at(deadline, self.checkout(fresh_only)).await {
                Err(_) => return Err(timeout()),
                Ok(Err(e)) => return Err(e.into()),
                Ok(Ok(c)) => c,
            };
            if reused && conn.sender.ready().await.is_err() {
                continue;
            }
            let http = inner
                .template
                .build(request)
                .map_err(|_| PromError::new(PromErrorClass::Request, "Hune could not build the request."))?;
            match timeout_at(deadline, conn.sender.try_send_request(http)).await {
                Err(_) => return Err(timeout()),
                Ok(Ok(response)) => break (conn, response),
                Ok(Err(e)) => {
                    if reused && !retried && e.message().is_some() {
                        retried = true;
                        fresh_only = true;
                        continue;
                    }
                    return Err(PromError::new(
                        PromErrorClass::Closed,
                        "The connection to the source broke before the answer.",
                    ));
                }
            }
        };
        let (parts, mut body) = response.into_parts();
        let status = parts.status.as_u16();
        if parts.status.is_redirection() {
            // The connection goes away with `conn`: no byte of the redirect is read, and Hune follows nothing.
            let mut e = PromError::new(PromErrorClass::Redirect, "The source answered with a redirect.");
            e.status = Some(status);
            return Err(e);
        }
        if let Some(enc) = parts.headers.get(CONTENT_ENCODING)
            && !enc.as_bytes().eq_ignore_ascii_case(b"identity")
        {
            return Err(PromError::new(
                PromErrorClass::Encoding,
                "The answer has a content encoding that Hune did not ask for.",
            ));
        }
        let cap = if status == 200 { max_body } else { max_body.min(ERROR_BODY_CAP) };
        let declared =
            parts.headers.get(CONTENT_LENGTH).and_then(|h| h.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok());
        if status == 200 && declared.is_some_and(|n| n > cap) {
            return Err(too_large(cap));
        }
        let content_type = parts.headers.get(CONTENT_TYPE).and_then(|h| h.to_str().ok()).map(str::to_owned);
        // The buffer never takes more than the cap: a growth by doubling could take two times the cap.
        let mut buf = BodyBuffer::new(declared.unwrap_or(FIRST_BODY_CAPACITY).min(cap), cap);
        let mut cut = false;
        loop {
            match timeout_at(deadline, body.frame()).await {
                Err(_) => return Err(timeout()),
                Ok(None) => break,
                Ok(Some(Err(_))) => {
                    return Err(PromError::new(
                        PromErrorClass::Closed,
                        "The connection to the source broke while it sent the answer.",
                    ));
                }
                Ok(Some(Ok(frame))) => {
                    let Ok(data) = frame.into_data() else { continue };
                    let room = buf.room();
                    if data.len() as u64 > room {
                        if status == 200 {
                            return Err(too_large(cap));
                        }
                        buf.push(&data[..room as usize]);
                        cut = true;
                        break;
                    }
                    buf.push(&data);
                }
            }
        }
        let closes = parts
            .headers
            .get(CONNECTION)
            .is_some_and(|h| h.as_bytes().windows(5).any(|w| w.eq_ignore_ascii_case(b"close")));
        if !cut && !closes {
            inner.pool.put(conn);
        }
        Ok(PromAnswer { status, content_type, body: buf.into_vec() })
    }
}

/// The buffer of a body with a cap. Its capacity grows by doubling, but never past the cap.
struct BodyBuffer {
    bytes: Vec<u8>,
    cap: usize,
}

impl BodyBuffer {
    /// Makes a buffer with the capacity `first` and the cap `cap`. A cap above the address space is the address
    /// space.
    fn new(first: u64, cap: u64) -> BodyBuffer {
        let cap = usize::try_from(cap).unwrap_or(usize::MAX);
        let first = usize::try_from(first).unwrap_or(usize::MAX).min(cap);
        BodyBuffer { bytes: Vec::with_capacity(first), cap }
    }

    /// The bytes that the buffer can still take before the cap.
    fn room(&self) -> u64 {
        (self.cap - self.bytes.len()) as u64
    }

    /// Adds bytes. The caller checks [`BodyBuffer::room`] first, so the length stays at the cap or below.
    fn push(&mut self, data: &[u8]) {
        let need = self.bytes.len() + data.len();
        if need > self.bytes.capacity() {
            let target = self.bytes.capacity().saturating_mul(2).max(need).min(self.cap.max(need));
            self.bytes.reserve_exact(target - self.bytes.len());
        }
        self.bytes.extend_from_slice(data);
    }

    fn into_vec(self) -> Vec<u8> {
        self.bytes
    }
}

fn too_large(cap: u64) -> PromError {
    PromError::new(PromErrorClass::TooLarge, format!("The answer is larger than the limit of {cap} bytes."))
}

/// The client of a source: the real client, or the fake client of the tests. An enum, so the logic of the source
/// needs no `dyn` (R8).
#[derive(Debug, Clone)]
pub(crate) enum Backend {
    Http(HttpClient),
    Fake(FakeProm),
}

impl Backend {
    pub(crate) fn close_idle(&self) {
        if let Backend::Http(c) = self {
            c.close_idle();
        }
    }
}

impl PromClient for Backend {
    async fn send(&self, request: &PromRequest, max_body: u64, deadline: Instant) -> Result<PromAnswer, PromError> {
        match self {
            Backend::Http(c) => c.send(request, max_body, deadline).await,
            Backend::Fake(f) => f.send(request, max_body, deadline).await,
        }
    }
}

/// The time between the start of a request and its deadline: the effective `max_execution_time` plus 5 s (8d.7).
pub(crate) fn deadline_after(max_execution_time: Duration) -> Duration {
    Duration::from_secs(max_execution_time.as_secs() + u64::from(max_execution_time.subsec_nanos() > 0))
        + Duration::from_secs(5)
}

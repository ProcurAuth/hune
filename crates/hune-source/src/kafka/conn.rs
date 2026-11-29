// SPDX-License-Identifier: MIT OR Apache-2.0
//! One connection to one Kafka broker (8c.4).
//!
//! A new connection does the TCP connect (keepalive on, Nagle off), the TLS handshake, ApiVersions
//! and the login, all within `connect_timeout`. The TLS link trusts only the CA of the block and checks
//! the certificate against the host of the address that Hune connects to. The same host goes in SNI.
//! Hune sends no client certificate.
//!
//! A connection carries one request at a time. Each request has a new correlation id, and an answer
//! with another id stops the connection. The size prefix of an answer is checked against the cap of the
//! request BEFORE the body is read. The connection keeps its session lifetime (8c.4): the pool never
//! reuses it after 90 percent of the lifetime.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpSocket, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::Instant;
use tokio_rustls::TlsConnector;

use crate::config::{KafkaBroker, KafkaSaslMechanism, SourceTls};
use crate::kafka::api::{self, ApiVersionsAnswer, KafkaRequest};
use crate::kafka::errors::code;
use crate::kafka::iface::{KafkaError, KafkaErrorClass, KafkaLimit};
use crate::kafka::probe::check_k0;
use crate::kafka::sasl::{self, SaslError, ScramClient, ScramHash};
use crate::kafka::wire::{self, MAX_CONTROL_ANSWER_BYTES};

/// The share of the session lifetime that Hune uses (8c.4): 90 percent.
const SESSION_USE_PERCENT: u64 = 90;

/// The fixed text of a link fault.
const LINK: &str = "The connection to the Kafka broker failed.";

fn network(detail: &'static str) -> KafkaError {
    KafkaError::new(KafkaErrorClass::Network, detail)
}

/// The settings that all connections of a client share.
pub(crate) struct Settings {
    pub client_id: String,
    pub tls: Option<TlsConnector>,
    pub sasl: KafkaSaslMechanism,
    pub user: Option<String>,
    pub password: Option<String>,
    pub connect_timeout: Duration,
    /// Lets one SCRAM key derivation run at a time for this client (8c.4).
    pub scram_gate: Arc<ScramGate>,
}

/// The gate of the SCRAM key derivations of one client. A derivation runs on a thread for heavy work, and
/// a timeout drops the handle of the job but does not stop the job. The permit of the gate moves into the
/// job, so it stays taken until the job ends: abandoned jobs cannot pile up.
#[derive(Debug)]
pub(crate) struct ScramGate {
    permits: Arc<Semaphore>,
    /// The count of derivations that run now, and the most that ran at one time. The tests read them.
    pub(crate) running: AtomicUsize,
    pub(crate) peak: AtomicUsize,
}

impl ScramGate {
    pub(crate) fn new() -> ScramGate {
        ScramGate { permits: Arc::new(Semaphore::new(1)), running: AtomicUsize::new(0), peak: AtomicUsize::new(0) }
    }
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("client_id", &self.client_id)
            .field("tls", &self.tls.is_some())
            .field("sasl", &self.sasl)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "(hidden)"))
            .finish_non_exhaustive()
    }
}

/// Builds the TLS connector of a block: rustls with `ring`, TLS 1.2 and 1.3, and only the CA of the
/// block as trust root (8c.4).
///
/// # Errors
///
/// A `Certificate` error when the PEM bytes are not a valid CA list.
pub(crate) fn tls_connector(ca_pem: &[u8]) -> Result<TlsConnector, KafkaError> {
    let config = crate::conn::tls_client_config(&SourceTls { ca_pem: ca_pem.to_vec(), server_name: String::new() })
        .map_err(|_| {
            KafkaError::new(KafkaErrorClass::Certificate, "The CA certificates of the block are not valid.")
        })?;
    Ok(TlsConnector::from(Arc::new(config)))
}

/// A plain or a TLS stream.
enum Io {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Io {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Io {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_flush(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// The failure of one request on a connection.
#[derive(Debug)]
pub(crate) struct RequestFailure {
    /// The error.
    pub error: KafkaError,
    /// False when the failure came before the first byte of the request went out. The pool can then
    /// start again on a new connection, one time (8c.5).
    pub sent: bool,
}

/// One answer: the bytes of the frame after the size prefix. The first 4 bytes are the correlation id.
#[derive(Debug)]
pub(crate) struct Answer {
    frame: bytes::Bytes,
}

impl Answer {
    /// Makes an answer from a body: the tests use it. The correlation id is 0.
    #[cfg(test)]
    pub fn from_body(body: &[u8]) -> Answer {
        let mut frame = vec![0u8; 4];
        frame.extend_from_slice(body);
        Answer { frame: bytes::Bytes::from(frame) }
    }

    /// Gives the body of the answer, after the answer header.
    pub fn body(&self) -> &[u8] {
        &self.frame[4..]
    }

    /// Gives the body as shared bytes. A slice of it holds no copy of the answer.
    pub fn shared_body(&self) -> bytes::Bytes {
        self.frame.slice(4..)
    }

    /// Gives the size of the answer on the wire, with its size prefix.
    pub fn wire_bytes(&self) -> u64 {
        self.frame.len() as u64 + 4
    }
}

/// A connection that is open and logged in.
pub(crate) struct Conn {
    io: Io,
    next_correlation: i32,
    expires: Option<Instant>,
    /// The ranges of the ApiVersions answer of this connection.
    pub api_versions: ApiVersionsAnswer,
}

impl std::fmt::Debug for Conn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Conn")
    }
}

/// Finds a `rustls` error in the chain of causes of an error.
fn find_rustls<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a rustls::Error> {
    let mut current: Option<&'a (dyn std::error::Error + 'static)> = Some(error);
    while let Some(e) = current {
        if let Some(r) = e.downcast_ref::<rustls::Error>() {
            return Some(r);
        }
        if let Some(io) = e.downcast_ref::<io::Error>()
            && let Some(inner) = io.get_ref()
            && let Some(r) = inner.downcast_ref::<rustls::Error>()
        {
            return Some(r);
        }
        current = e.source();
    }
    None
}

/// Gives the error of a failed TLS handshake: a failed certificate check is `Certificate`, any other
/// fault is `Tls`.
fn tls_error(error: &io::Error) -> KafkaError {
    match find_rustls(error) {
        Some(rustls::Error::InvalidCertificate(_)) => {
            KafkaError::new(KafkaErrorClass::Certificate, "The certificate of the Kafka broker failed the check.")
        }
        _ => KafkaError::new(KafkaErrorClass::Tls, "The TLS link to the Kafka broker failed."),
    }
}

/// Opens one TCP connection to `host` and `port`: each address in turn, `TCP_NODELAY` and keepalive on.
async fn tcp_connect(host: &str, port: u16) -> Result<TcpStream, KafkaError> {
    let addrs: Vec<std::net::SocketAddr> =
        tokio::net::lookup_host((host, port)).await.map_err(|_| network(LINK))?.collect();
    let mut last = network("The host of the Kafka broker has no address.");
    for addr in addrs {
        let socket = if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() };
        let socket = match socket {
            Ok(s) => s,
            Err(_) => {
                last = network(LINK);
                continue;
            }
        };
        // The idle time of the keepalive is the one of the system.
        let _ = socket.set_keepalive(true);
        match socket.connect(addr).await {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(_) => last = network(LINK),
        }
    }
    Err(last)
}

/// Opens a connection to a broker within `connect_timeout`.
///
/// With `login` false the connection stops after ApiVersions. With `enforce_k0` true, a range that
/// does not hold a version of 8c.5 stops the connection with the code 35 (K0).
///
/// # Errors
///
/// A [`KafkaError`] of the class `Network`, `Tls`, `Certificate`, `Auth`, `Broker` or `Decode`.
pub(crate) async fn open(
    settings: &Settings,
    broker: &KafkaBroker,
    login: bool,
    enforce_k0: bool,
) -> Result<Conn, KafkaError> {
    match tokio::time::timeout(settings.connect_timeout, open_inner(settings, broker, login, enforce_k0)).await {
        Ok(r) => r,
        Err(_) => Err(network("The connection to the Kafka broker did not complete in time.")),
    }
}

async fn open_inner(
    settings: &Settings,
    broker: &KafkaBroker,
    login: bool,
    enforce_k0: bool,
) -> Result<Conn, KafkaError> {
    let tcp = tcp_connect(&broker.host, broker.port).await?;
    let io = match &settings.tls {
        None => Io::Plain(tcp),
        Some(connector) => {
            // The name that the certificate MUST hold is the host of the address of Hune, and SNI too.
            let name = ServerName::try_from(broker.host.clone())
                .map_err(|_| KafkaError::new(KafkaErrorClass::Tls, "The broker host is not a valid TLS name."))?;
            let stream = connector.connect(name, tcp).await.map_err(|e| tls_error(&e))?;
            Io::Tls(Box::new(stream))
        }
    };
    let mut conn = Conn { io, next_correlation: 1, expires: None, api_versions: ApiVersionsAnswer::default() };
    let answer = conn
        .request(&settings.client_id, &KafkaRequest::ApiVersions, MAX_CONTROL_ANSWER_BYTES)
        .await
        .map_err(|f| f.error)?;
    let versions = api::decode_api_versions(answer.body())
        .map_err(|_| KafkaError::decode("The ApiVersions answer is not valid."))?;
    if enforce_k0 && check_k0(&versions).is_err() {
        return Err(KafkaError {
            detail: "The broker does not support a version of a request that Hune sends.",
            ..KafkaError::broker(code::UNSUPPORTED_VERSION)
        });
    }
    conn.api_versions = versions;
    if login {
        conn.login(settings).await?;
    }
    Ok(conn)
}

impl Conn {
    /// Sends one request and reads its answer. The size prefix of the answer is checked against `cap`
    /// before the body is read. The correlation id of the answer MUST be the id of the request.
    pub(crate) async fn request(
        &mut self,
        client_id: &str,
        request: &KafkaRequest,
        cap: usize,
    ) -> Result<Answer, RequestFailure> {
        let before = |error: KafkaError| RequestFailure { error, sent: false };
        let after = |error: KafkaError| RequestFailure { error, sent: true };
        let body =
            request.encode_body().map_err(|_| before(KafkaError::decode("A request of Hune is too long to send.")))?;
        let correlation = self.next_correlation;
        self.next_correlation = self.next_correlation.wrapping_add(1);
        let frame = wire::encode_request(request.api(), correlation, client_id, &body)
            .map_err(|_| before(KafkaError::decode("A request of Hune is too long to send.")))?;

        // Write the frame. A failure with no byte written is a failure before the first byte.
        let mut written = 0usize;
        while written < frame.len() {
            match self.io.write(&frame[written..]).await {
                Ok(0) => return Err(RequestFailure { error: network(LINK), sent: written > 0 }),
                Ok(n) => written += n,
                Err(_) => return Err(RequestFailure { error: network(LINK), sent: written > 0 }),
            }
        }
        self.io.flush().await.map_err(|_| after(network(LINK)))?;

        let mut size = [0u8; 4];
        self.io.read_exact(&mut size).await.map_err(|_| after(network(LINK)))?;
        let size = i32::from_be_bytes(size);
        let size = match wire::check_answer_size(size, cap) {
            Ok(size) => size,
            // A broker sends a first batch that is larger than the request (KIP-74). A Fetch answer above the cap
            // of `max_batch_bytes` plus the room for the headers is such a batch (8c.6, 8c.7): `query_limit`.
            Err(_) if request.api() == wire::ApiKey::Fetch && usize::try_from(size).is_ok_and(|s| s > cap) => {
                return Err(after(KafkaError::limit(KafkaLimit::MaxBatchBytes)));
            }
            Err(_) => return Err(after(KafkaError::decode("The size of a broker answer is not valid."))),
        };
        let mut buf = vec![0u8; size];
        self.io.read_exact(&mut buf).await.map_err(|_| after(network(LINK)))?;
        let (id, _) =
            wire::split_answer_header(&buf).map_err(|_| after(KafkaError::decode("An answer has no header.")))?;
        if id != correlation {
            return Err(after(KafkaError::decode("An answer has another correlation id.")));
        }
        Ok(Answer { frame: bytes::Bytes::from(buf) })
    }

    /// Tells if the connection can serve a new request: the session lifetime has not passed, and the
    /// peer has not closed the link while the connection was idle. The check reads no byte.
    pub(crate) fn is_usable(&self) -> bool {
        if self.expires.is_some_and(|e| Instant::now() >= e) {
            return false;
        }
        let tcp = match &self.io {
            Io::Plain(s) => s,
            Io::Tls(s) => s.get_ref().0,
        };
        let mut cx = Context::from_waker(Waker::noop());
        let mut byte = [0u8; 1];
        let mut buf = ReadBuf::new(&mut byte);
        match tcp.poll_peek(&mut cx, &mut buf) {
            Poll::Pending => true,
            Poll::Ready(Ok(0)) | Poll::Ready(Err(_)) => false,
            // Bytes on an idle link. On TLS 1.3 they can be a session ticket: the link is alive. On a
            // plain link they are not valid, and the link is not usable.
            Poll::Ready(Ok(_)) => matches!(self.io, Io::Tls(_)),
        }
    }

    /// The login of 8c.4: SaslHandshake, and then the messages of the mechanism in SaslAuthenticate.
    async fn login(&mut self, settings: &Settings) -> Result<(), KafkaError> {
        let mechanism = settings.sasl;
        if mechanism == KafkaSaslMechanism::None {
            return Ok(());
        }
        let (Some(user), Some(password)) = (settings.user.as_deref(), settings.password.as_deref()) else {
            return Err(KafkaError::new(KafkaErrorClass::Auth, "The block has no user or password."));
        };
        let answer = self
            .request(&settings.client_id, &KafkaRequest::SaslHandshake { mechanism }, MAX_CONTROL_ANSWER_BYTES)
            .await
            .map_err(|f| f.error)?;
        let handshake = api::decode_sasl_handshake(answer.body())
            .map_err(|_| KafkaError::decode("The SaslHandshake answer is not valid."))?;
        if handshake.error_code != 0 {
            return Err(KafkaError::broker(handshake.error_code));
        }
        let lifetime_ms = match mechanism {
            KafkaSaslMechanism::None => 0,
            KafkaSaslMechanism::Plain => {
                let reply = self.authenticate(settings, sasl::plain_message(user, password)).await?;
                reply.session_lifetime_ms
            }
            KafkaSaslMechanism::ScramSha256 => self.scram(settings, ScramHash::Sha256, user, password).await?,
            KafkaSaslMechanism::ScramSha512 => self.scram(settings, ScramHash::Sha512, user, password).await?,
        };
        if let Ok(ms) = u64::try_from(lifetime_ms)
            && ms > 0
        {
            self.expires = Some(Instant::now() + Duration::from_millis(ms / 100 * SESSION_USE_PERCENT));
        }
        Ok(())
    }

    /// One SaslAuthenticate. An error code other than 0 stops the login with that code (58 and others).
    async fn authenticate(
        &mut self,
        settings: &Settings,
        bytes: Vec<u8>,
    ) -> Result<api::SaslAuthenticateAnswer, KafkaError> {
        let answer = self
            .request(&settings.client_id, &KafkaRequest::SaslAuthenticate { bytes }, MAX_CONTROL_ANSWER_BYTES)
            .await
            .map_err(|f| f.error)?;
        let reply = api::decode_sasl_authenticate(answer.body())
            .map_err(|_| KafkaError::decode("The SaslAuthenticate answer is not valid."))?;
        if reply.error_code != 0 {
            return Err(KafkaError::broker(reply.error_code));
        }
        Ok(reply)
    }

    /// The SCRAM exchange (RFC 5802). Gives the session lifetime of the last answer.
    async fn scram(
        &mut self,
        settings: &Settings,
        hash: ScramHash,
        user: &str,
        password: &str,
    ) -> Result<i64, KafkaError> {
        let auth = |e: SaslError| match e {
            SaslError::Random => KafkaError::new(KafkaErrorClass::Network, "The system gave no random bytes."),
            SaslError::BadServerSignature => {
                KafkaError::new(KafkaErrorClass::Auth, "The server did not prove that it knows the password.")
            }
            SaslError::Iterations => KafkaError::new(
                KafkaErrorClass::Auth,
                "The SCRAM iteration count of the broker is outside the accepted range.",
            ),
            SaslError::Refused | SaslError::Protocol(_) => {
                KafkaError::new(KafkaErrorClass::Auth, "A SCRAM message of the broker is not valid.")
            }
        };
        let (mut client, first) = ScramClient::new(hash, user, password).map_err(auth)?;
        let server_first = self.authenticate(settings, first).await?;
        // The derivation of the key is heavy: a worker thread for heavy work runs it. One derivation runs at a
        // time for each client. The permit moves into the job: a timeout drops the handle of the job but not
        // the job, so the permit stays taken until the job ends.
        let permit = Arc::clone(&settings.scram_gate.permits)
            .acquire_owned()
            .await
            .map_err(|_| KafkaError::new(KafkaErrorClass::Auth, "The SCRAM derivation did not start."))?;
        let gate = Arc::clone(&settings.scram_gate);
        let (client, final_message) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let now = gate.running.fetch_add(1, Ordering::SeqCst) + 1;
            gate.peak.fetch_max(now, Ordering::SeqCst);
            let r = client.client_final(&server_first.auth_bytes);
            gate.running.fetch_sub(1, Ordering::SeqCst);
            (client, r)
        })
        .await
        .map_err(|_| KafkaError::new(KafkaErrorClass::Auth, "The SCRAM derivation did not finish."))?;
        let final_message = final_message.map_err(auth)?;
        let server_final = self.authenticate(settings, final_message).await?;
        client.verify_server_final(&server_final.auth_bytes).map_err(auth)?;
        Ok(server_final.session_lifetime_ms)
    }
}

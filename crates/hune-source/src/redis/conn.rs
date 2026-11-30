// SPDX-License-Identifier: MIT OR Apache-2.0
//! One connection to a Redis, KeyDB or Valkey server (8f.4, 8f.5).
//!
//! A new connection does the TCP connect (keepalive on, Nagle off), the TLS handshake and the login, all within
//! `connect_timeout`. The TLS link trusts only the CA of the block and checks the certificate against the host
//! of the block. The same host goes in SNI when it is a DNS name. Hune sends no client certificate. The first
//! command of a connection is `AUTH <user> <password>`, and the reply MUST be `+OK`. Hune never sends HELLO or
//! PING. The refusal of the login follows 8f.4: `WRONGPASS` and `NOAUTH` are a refusal of the account (class
//! `Auth`). Another error reply, or a close, is a fault of the moment (class `Network`), for example at
//! `maxclients`. A reply of another type is a fault of the format (class `Decode`).
//!
//! A connection carries one pipeline at a time. [`Conn::request`] writes the commands as one block, and then
//! it reads one reply for each command, in order. After the last reply the reader MUST hold no byte: else the
//! server sent more than Hune asked for, and the request fails.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpSocket, TcpStream};
use tokio_rustls::TlsConnector;

use crate::config::SourceTls;
use crate::redis::command::{RedisCommand, Secret};
use crate::redis::iface::{RedisError, RedisErrorClass, Reply, ReplyCaps};
use crate::redis::resp::{ReplyReader, encode_pipeline};

/// The fixed text of a link fault.
const LINK: &str = "The connection to the Redis server failed.";

/// The settings that all connections of a client share.
pub(crate) struct Settings {
    pub host: String,
    pub port: u16,
    pub tls: Option<TlsConnector>,
    pub user: String,
    pub password: Secret,
    pub connect_timeout: Duration,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls.is_some())
            .field("user", &self.user)
            .field("password", &self.password)
            .finish_non_exhaustive()
    }
}

/// Builds the TLS connector of a block: rustls with `ring`, TLS 1.2 and 1.3, and only the CA of the block as
/// trust root (8f.4).
///
/// # Errors
///
/// A `Certificate` error when the PEM bytes are not a valid CA list.
pub(crate) fn tls_connector(ca_pem: &[u8]) -> Result<TlsConnector, RedisError> {
    let config = crate::conn::tls_client_config(&SourceTls { ca_pem: ca_pem.to_vec(), server_name: String::new() })
        .map_err(|_| {
            RedisError::new(RedisErrorClass::Certificate, "The CA certificates of the block are not valid.")
        })?;
    Ok(TlsConnector::from(Arc::new(config)))
}

/// A plain or a TLS stream.
pub(crate) enum Io {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
    /// A stream of the unit tests.
    #[cfg(test)]
    Mock(tokio::io::DuplexStream),
}

impl AsyncRead for Io {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
            #[cfg(test)]
            Io::Mock(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Io {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
            #[cfg(test)]
            Io::Mock(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_flush(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
            #[cfg(test)]
            Io::Mock(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
            #[cfg(test)]
            Io::Mock(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// The failure of one request on a connection.
#[derive(Debug)]
pub(crate) struct Failure {
    /// The error.
    pub error: RedisError,
    /// False when the failure came before the first byte of the request went out. A reused connection can
    /// then start again on a new connection, one time (8f.5).
    pub sent: bool,
}

/// A connection that is open and logged in.
pub(crate) struct Conn {
    io: Io,
    reader: ReplyReader,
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

/// Gives the error of a failed TLS handshake: a failed certificate check is `Certificate`, any other fault is
/// `Tls`.
fn tls_error(error: &io::Error) -> RedisError {
    match find_rustls(error) {
        Some(rustls::Error::InvalidCertificate(_)) => {
            RedisError::new(RedisErrorClass::Certificate, "The certificate of the Redis server failed the check.")
        }
        _ => RedisError::new(RedisErrorClass::Tls, "The TLS link to the Redis server failed."),
    }
}

/// The host without the brackets of an IPv6 address.
fn bare_host(host: &str) -> &str {
    host.trim_start_matches('[').trim_end_matches(']')
}

/// Opens one TCP connection to `host` and `port`: each address in turn, `TCP_NODELAY` and keepalive on. The
/// name resolves at each new connection (8f.4).
async fn tcp_connect(host: &str, port: u16) -> Result<TcpStream, RedisError> {
    let addrs: Vec<std::net::SocketAddr> =
        tokio::net::lookup_host((bare_host(host), port)).await.map_err(|_| RedisError::network(LINK))?.collect();
    let mut last = RedisError::network("The host of the Redis server has no address.");
    for addr in addrs {
        let socket = if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() };
        let Ok(socket) = socket else {
            last = RedisError::network(LINK);
            continue;
        };
        // The idle time of the keepalive is the one of the system.
        let _ = socket.set_keepalive(true);
        match socket.connect(addr).await {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(_) => last = RedisError::network(LINK),
        }
    }
    Err(last)
}

/// Opens a connection within `connect_timeout`: TCP, TLS and the login.
///
/// # Errors
///
/// A [`RedisError`] of the class `Network`, `Tls`, `Certificate`, `Auth` or `Timeout`.
pub(crate) async fn open(settings: &Settings) -> Result<Conn, RedisError> {
    match tokio::time::timeout(settings.connect_timeout, open_inner(settings)).await {
        Ok(r) => r,
        Err(_) => Err(RedisError::new(
            RedisErrorClass::Timeout,
            "The connection to the Redis server did not complete in time.",
        )),
    }
}

async fn open_inner(settings: &Settings) -> Result<Conn, RedisError> {
    let tcp = tcp_connect(&settings.host, settings.port).await?;
    let io = match &settings.tls {
        None => Io::Plain(tcp),
        Some(connector) => {
            // The name that the certificate MUST hold is the host of the block, and SNI too.
            let name = ServerName::try_from(bare_host(&settings.host).to_owned())
                .map_err(|_| RedisError::new(RedisErrorClass::Tls, "The host of the block is not a valid TLS name."))?;
            let stream = connector.connect(name, tcp).await.map_err(|e| tls_error(&e))?;
            Io::Tls(Box::new(stream))
        }
    };
    let mut conn = Conn::new(io);
    conn.login(settings).await?;
    Ok(conn)
}

impl Conn {
    pub(crate) fn new(io: Io) -> Conn {
        Conn { io, reader: ReplyReader::new() }
    }

    /// Sends the pipeline bytes `wire` and reads `replies` replies, each with `caps`. The sum of the replies has
    /// the cap `run_bytes` of `caps` (8f.7).
    ///
    /// After the last reply, the reader MUST hold no byte. A fault leaves the connection in an unknown state:
    /// the caller closes it.
    pub(crate) async fn request(
        &mut self,
        wire: &[u8],
        replies: usize,
        caps: &ReplyCaps,
    ) -> Result<Vec<Reply>, Failure> {
        let link = |sent: bool| Failure { error: RedisError::network(LINK), sent };
        let mut written = 0usize;
        while written < wire.len() {
            match self.io.write(&wire[written..]).await {
                Ok(0) | Err(_) => return Err(link(written > 0)),
                Ok(n) => written += n,
            }
        }
        self.io.flush().await.map_err(|_| link(true))?;
        let mut out = Vec::with_capacity(replies);
        self.reader.begin_run();
        for _ in 0..replies {
            let reply =
                self.reader.read_reply(&mut self.io, caps).await.map_err(|error| Failure { error, sent: true })?;
            out.push(reply);
        }
        if self.reader.buffered() != 0 {
            return Err(Failure {
                error: RedisError::decode("The Redis server sent more bytes than Hune asked for."),
                sent: true,
            });
        }
        Ok(out)
    }

    /// Tells if an idle connection can serve a new request (8f.10). RESP2 sends nothing without a command, so an
    /// idle connection with something to read is broken: a byte in the reader, a byte that TLS holds, a byte or
    /// the end of the stream on the socket, a TLS `close_notify`, or a fault.
    ///
    /// The check polls one read with no waker. TLS reads each record that waits on the socket: a record with no
    /// data, such as a session ticket of TLS 1.3, leaves the link usable. A connection that fails the check is
    /// closed, so a byte that the check takes is never lost for a request.
    pub(crate) fn is_usable(&mut self) -> bool {
        if self.reader.buffered() != 0 {
            return false;
        }
        let mut cx = Context::from_waker(Waker::noop());
        let mut byte = [0u8; 1];
        let mut buf = ReadBuf::new(&mut byte);
        matches!(Pin::new(&mut self.io).poll_read(&mut cx, &mut buf), Poll::Pending)
    }

    /// The login of 8f.4: `AUTH <user> <password>`. The reply MUST be `+OK`. The error prefixes `WRONGPASS` and
    /// `NOAUTH` give the class `Auth` (`502 source_misconfigured`). Another error reply gives the class `Network`
    /// with its prefix (`503 source_unavailable`), as a close does. A reply of another type, or a reply that breaks
    /// the format, gives the class `Decode` (`502 source_bad_response`).
    async fn login(&mut self, settings: &Settings) -> Result<(), RedisError> {
        let command = RedisCommand::Auth { user: settings.user.clone(), password: settings.password.clone() };
        let mut wire = encode_pipeline(std::slice::from_ref(&command))?;
        let result = self.request(&wire, 1, &ReplyCaps::control()).await;
        // The password was in the buffer: a best effort to wipe it.
        wire.fill(0);
        let refused = |prefix: Option<String>| RedisError {
            class: RedisErrorClass::Auth,
            prefix,
            limit: None,
            detail: "The Redis server refused the login.",
        };
        match result {
            Ok(mut replies) => match replies.pop() {
                Some(Reply::Simple(ok)) if ok.as_ref() == b"OK" => Ok(()),
                Some(Reply::Error(prefix)) if matches!(prefix.as_deref(), Some("WRONGPASS" | "NOAUTH")) => {
                    Err(refused(prefix))
                }
                Some(Reply::Error(prefix)) => Err(RedisError {
                    class: RedisErrorClass::Network,
                    prefix,
                    limit: None,
                    detail: "The Redis server did not take the login now.",
                }),
                _ => Err(RedisError::decode("The reply of AUTH is not +OK or an error.")),
            },
            Err(f) => match f.error.class {
                RedisErrorClass::Limit => Err(RedisError::decode("The reply of AUTH is above a cap.")),
                _ => Err(f.error),
            },
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! One HTTP request of a channel (28.2 rules 4 to 9): `hyper` and `rustls` with the provider `ring`, HTTP/1.1, TLS 1.2
//! or TLS 1.3 with the roots of `alerting.ca_file` only, or no TLS layer for a channel with an `http` URL. No
//! proxy, no redirect, no environment variable. Each attempt opens one connection and closes it after the answer. The
//! caller sets the deadline of the attempt.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use bytes::Bytes;
use http::header::{CONNECTION, CONTENT_TYPE, HOST, USER_AGENT};
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpSocket, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::TlsConnector;

use super::{CHANNEL_RESPONSE_MAX, Class};

/// The parts of the URL of a channel: the scheme, the host, the port and the path. The configuration checks the URL
/// (29.7): no user information, no query and no fragment.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// `true` for `https`.
    pub https: bool,
    /// The host, with no brackets.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The path, from `/`.
    pub path: String,
}

impl std::fmt::Debug for Target {
    // A URL of a channel can hold a token (28.6, 28.7): the debug text shows no part of it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Target(value hidden)")
    }
}

impl Target {
    /// Reads `http://host[:port][/path]` or `https://host[:port][/path]`. A query, a fragment or user information
    /// gives `None`, as does an empty host.
    pub fn parse(url: &str) -> Option<Target> {
        let (https, rest) = match url.strip_prefix("https://") {
            Some(r) => (true, r),
            None => (false, url.strip_prefix("http://")?),
        };
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if authority.is_empty() || authority.contains(['@', '\\']) || path.contains(['?', '#']) {
            return None;
        }
        let default_port = if https { 443 } else { 80 };
        let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
            let (host, after) = inner.split_once(']')?;
            let port = match after {
                "" => default_port,
                p => p.strip_prefix(':')?.parse::<u16>().ok()?,
            };
            (host, port)
        } else {
            match authority.split_once(':') {
                Some((h, p)) => (h, p.parse::<u16>().ok()?),
                None => (authority, default_port),
            }
        };
        if host.is_empty() || port == 0 || path.bytes().any(|b| b <= b' ' || b == 0x7f) {
            return None;
        }
        Some(Target { https, host: host.to_owned(), port, path: path.to_owned() })
    }

    /// The value of the header `Host`.
    fn host_header(&self) -> String {
        let default_port = if self.https { 443 } else { 80 };
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == default_port { host } else { format!("{host}:{}", self.port) }
    }
}

/// The answer of a channel: the status and the body, at most [`CHANNEL_RESPONSE_MAX`] bytes (28.2 rule 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The body.
    pub body: Vec<u8>,
    /// The value of the header `Retry-After`, as the server sent it. Only the discovery of Discord reads it (28.7).
    pub retry_after: Option<String>,
}

/// The failure of a request with no answer that Hune can read: the class of 28.9 rule 1, and the status of an answer
/// that Hune read in part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Failed {
    /// `dns`, `connect`, `tls` or `protocol`.
    pub class: Class,
    /// The status of an answer whose body is not valid or too long.
    pub status: Option<u16>,
}

fn fail(class: Class) -> Failed {
    Failed { class, status: None }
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

/// Stops the task that drives the connection when the request ends: the drop closes the socket.
struct DriverGuard(JoinHandle<()>);

impl Drop for DriverGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The name lookup and the TCP connection: `dns` when the name does not resolve, `connect` when no address answers.
pub(crate) async fn tcp(host: &str, port: u16) -> Result<TcpStream, Class> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|_| Class::Dns)?.collect();
    if addrs.is_empty() {
        return Err(Class::Dns);
    }
    for addr in addrs {
        let socket = match if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() } {
            Ok(s) => s,
            Err(_) => continue,
        };
        if let Ok(stream) = socket.connect(addr).await {
            let _ = stream.set_nodelay(true);
            return Ok(stream);
        }
    }
    Err(Class::Connect)
}

/// The TLS handshake with the check of the certificate and of the name `host` (28.2 rule 2).
pub(crate) async fn tls(
    connector: &TlsConnector,
    host: &str,
    tcp: TcpStream,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, Class> {
    let name = ServerName::try_from(host.to_owned()).map_err(|_| Class::Tls)?;
    connector.connect(name, tcp).await.map_err(|_| Class::Tls)
}

/// Sends one `POST` to `target` with the headers `Host`, `Content-Type: application/json`, `User-Agent`,
/// `Connection: close` and the headers of the type, and reads the answer. A channel with TLS gives its connector; a
/// channel with an `http` URL gives `None` and an `http` target. A header value with a control character never
/// goes out (28.2 rule 9): the request fails with `protocol` before the connection.
pub(crate) async fn post(
    target: &Target,
    connector: Option<&TlsConnector>,
    user_agent: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Result<Answer, Failed> {
    request(http::Method::POST, target, connector, user_agent, headers, body, CHANNEL_RESPONSE_MAX).await.map_err(|e| {
        match e {
            RequestError::Failed(f) => f,
            RequestError::TooLarge { status } => Failed { class: Class::Protocol, status: Some(status) },
        }
    })
}

/// A request that gave no answer that Hune can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestError {
    /// The class of 28.9 rule 1.
    Failed(Failed),
    /// The body of the answer is longer than the bound of the request. The status is the one that came.
    TooLarge {
        /// The HTTP status.
        status: u16,
    },
}

/// Sends one request with the rules of [`post`] and reads at most `max_body` bytes of the answer. `max_body` is
/// [`CHANNEL_RESPONSE_MAX`] for the send of a message, and the bound of one answer for the discovery of Discord (28.7).
pub(crate) async fn request(
    method: http::Method,
    target: &Target,
    connector: Option<&TlsConnector>,
    user_agent: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
    max_body: usize,
) -> Result<Answer, RequestError> {
    let failed = |class: Class| RequestError::Failed(fail(class));
    let mut request = http::Request::builder()
        .method(method)
        .uri(target.path.as_str())
        .header(HOST, target.host_header())
        .header(CONTENT_TYPE, "application/json")
        .header(USER_AGENT, user_agent)
        .header(CONNECTION, "close");
    for (name, value) in headers {
        if value.chars().any(char::is_control) || name.chars().any(char::is_control) {
            return Err(failed(Class::Protocol));
        }
        request = request.header(*name, *value);
    }
    let request = request.body(Full::new(Bytes::from(body))).map_err(|_| failed(Class::Protocol))?;
    let tcp = tcp(&target.host, target.port).await.map_err(failed)?;
    let io = match (target.https, connector) {
        (true, Some(c)) => Io::Tls(Box::new(tls(c, &target.host, tcp).await.map_err(failed)?)),
        (false, None) => Io::Plain(tcp),
        // A channel with TLS needs the roots of `alerting.ca_file` (C40), and a plain channel has an `http` URL
        // (B3: the scheme is the choice). Another pair never sends.
        _ => return Err(failed(Class::Tls)),
    };
    let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(max_body.max(CHANNEL_RESPONSE_MAX))
        .handshake::<_, Full<Bytes>>(TokioIo::new(io))
        .await
        .map_err(|_| failed(Class::Protocol))?;
    let _guard = DriverGuard(tokio::spawn(async move {
        let _ = connection.await;
    }));
    let response = sender.send_request(request).await.map_err(|_| failed(Class::Protocol))?;
    let status = response.status().as_u16();
    // The client accepts any status of three digits. A status is 100 to 599 (RFC 9110 section 15), so another answer
    // is not HTTP (28.9 rule 1), and `last_status` keeps no such value (26.3).
    if !(100..=599).contains(&status) {
        return Err(failed(Class::Protocol));
    }
    let retry_after =
        response.headers().get(http::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let mut incoming = response.into_body();
    let mut out: Vec<u8> = Vec::new();
    while let Some(frame) = incoming.frame().await {
        let frame = frame.map_err(|_| RequestError::Failed(Failed { class: Class::Protocol, status: Some(status) }))?;
        if let Some(data) = frame.data_ref() {
            if out.len() + data.len() > max_body {
                return Err(RequestError::TooLarge { status });
            }
            out.extend_from_slice(data);
        }
    }
    Ok(Answer { status, body: out, retry_after })
}

/// The client configuration of `rustls` for the channels with TLS: the provider `ring`, TLS 1.2 and 1.3, and the
/// certificates of `alerting.ca_file` as the only roots (28.2 rule 2, 12.14). It reads no file and no system store.
pub(crate) fn tls_config(ca_pem: &[u8]) -> Result<Arc<rustls::ClientConfig>, String> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let mut roots = rustls::RootCertStore::empty();
    for item in CertificateDer::pem_slice_iter(ca_pem) {
        let cert = item.map_err(|e| format!("alerting.ca_file: the PEM text is not valid: {e}"))?;
        roots.add(cert).map_err(|e| format!("alerting.ca_file: a certificate is not valid: {e}"))?;
    }
    if roots.is_empty() {
        return Err("alerting.ca_file: the PEM text holds no CERTIFICATE block".to_owned());
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| format!("alerting: the TLS versions are not supported: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_has_the_parts_of_its_url_and_hides_them_in_debug() {
        let t = Target::parse("https://api.telegram.org/botSECRET/sendMessage").unwrap();
        assert_eq!(
            (t.https, t.host.as_str(), t.port, t.path.as_str()),
            (true, "api.telegram.org", 443, "/botSECRET/sendMessage")
        );
        assert!(!format!("{t:?}").contains("SECRET"));
        let t = Target::parse("http://[::1]:8080").unwrap();
        assert_eq!((t.https, t.host.as_str(), t.port, t.path.as_str()), (false, "::1", 8080, "/"));
        assert_eq!(t.host_header(), "[::1]:8080");
        for bad in
            ["ftp://x", "https://", "https://u@x/", "https://x/?q", "https://x/#f", "https://x:0/", "https://x/a b"]
        {
            assert!(Target::parse(bad).is_none(), "{bad}");
        }
    }
}

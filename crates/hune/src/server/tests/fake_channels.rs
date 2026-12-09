// SPDX-License-Identifier: MIT OR Apache-2.0
//! The fake servers of the channel types for the tests of 32.7 (AL-C): one HTTP server for `portal`, `webhook`, the
//! Bot API of Telegram and the webhooks of Discord, with or without TLS, and one SMTP server for implicit TLS and for
//! `STARTTLS`. Each server records what it gets, and a test sets its answers.
//!
//! The certificates are the synthetic fixtures of `hune-source`: `server.pem` holds the names `clickhouse-test` and
//! `127.0.0.1`, and `ca.pem` signs it. `other-ca.pem` signs nothing that the servers show.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

/// The CA that signs the certificate of the fake servers.
pub const CA: &[u8] = include_bytes!("../../../../hune-source/tests/fixtures/tls/ca.pem");
/// A CA that signs no certificate of the fake servers.
pub const OTHER_CA: &[u8] = include_bytes!("../../../../hune-source/tests/fixtures/tls/other-ca.pem");
const CERT: &[u8] = include_bytes!("../../../../hune-source/tests/fixtures/tls/server.pem");
const KEY: &[u8] = include_bytes!("../../../../hune-source/tests/fixtures/tls/server.key");

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The acceptor of the fake servers with TLS.
pub fn acceptor() -> TlsAcceptor {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(CERT).map(|c| c.unwrap()).collect();
    let key = PrivateKeyDer::from_pem_slice(KEY).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    TlsAcceptor::from(Arc::new(cfg))
}

/// A plain or a TLS stream of a fake server.
enum SrvIo {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::server::TlsStream<TcpStream>>),
}

impl AsyncRead for SrvIo {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            SrvIo::Plain(s) => Pin::new(s).poll_read(cx, buf),
            SrvIo::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for SrvIo {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            SrvIo::Plain(s) => Pin::new(s).poll_write(cx, buf),
            SrvIo::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            SrvIo::Plain(s) => Pin::new(s).poll_flush(cx),
            SrvIo::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            SrvIo::Plain(s) => Pin::new(s).poll_shutdown(cx),
            SrvIo::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

// ------------------------------------------------------------------ HTTP

/// One request that the fake HTTP server got.
#[derive(Debug, Clone)]
pub struct Request {
    /// The method.
    pub method: String,
    /// The request target.
    pub path: String,
    /// The headers, with lower-case names, in their order.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Request {
    /// The value of a header, by its lower-case name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// The body as JSON.
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }
}

/// The answer of the fake HTTP server to one request.
#[derive(Debug, Clone)]
pub enum Reply {
    /// A status with a body and more headers.
    Status { status: u16, body: Vec<u8>, headers: Vec<(String, String)> },
    /// The headers of a status, then a body that stops for a time and never ends.
    SlowBody { status: u16 },
    /// Bytes that are not HTTP.
    Raw(Vec<u8>),
    /// A wait, then the answer.
    Delay(Duration, Box<Reply>),
}

impl Reply {
    /// A status with a body.
    pub fn status(status: u16, body: &str) -> Reply {
        Reply::Status { status, body: body.as_bytes().to_vec(), headers: Vec::new() }
    }
}

/// The fake HTTP server.
pub struct FakeHttp {
    /// The address of the listener on `127.0.0.1`.
    pub addr: SocketAddr,
    requests: Arc<Mutex<Vec<Request>>>,
    script: Arc<Mutex<VecDeque<Reply>>>,
    fallback: Arc<Mutex<Reply>>,
    routes: Arc<Mutex<Routes>>,
    task: JoinHandle<()>,
}

/// The answers of the fake server by request target, with the query (`GET /a?b=1`), and, for a route with a condition,
/// the text that the body of the request holds. A route with a condition comes first.
type Routes = Vec<(String, Option<String>, Reply)>;

impl Drop for FakeHttp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeHttp {
    /// Starts a server. With `tls`, each connection starts with the handshake of the certificate of the fixtures.
    /// The answer of a request is the next answer that [`FakeHttp::push`] gave, else `fallback`.
    pub async fn start(tls: bool, fallback: Reply) -> FakeHttp {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let script = Arc::new(Mutex::new(VecDeque::new()));
        let fallback = Arc::new(Mutex::new(fallback));
        let routes: Arc<Mutex<Routes>> = Arc::new(Mutex::new(Vec::new()));
        let acceptor = tls.then(acceptor);
        let (r, s, f, t) = (requests.clone(), script.clone(), fallback.clone(), routes.clone());
        let task = tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (r, s, f, t, acceptor) = (r.clone(), s.clone(), f.clone(), t.clone(), acceptor.clone());
                tokio::spawn(async move {
                    let io = match acceptor {
                        Some(a) => match a.accept(tcp).await {
                            Ok(t) => SrvIo::Tls(Box::new(t)),
                            Err(_) => return,
                        },
                        None => SrvIo::Plain(tcp),
                    };
                    serve_http(io, r, s, f, t).await;
                });
            }
        });
        FakeHttp { addr, requests, script, fallback, routes, task }
    }

    /// The answer of the next request.
    pub fn push(&self, reply: Reply) {
        lock(&self.script).push_back(reply);
    }

    /// The answer of each request to the target `path` (with its query), in place of a pushed answer and of the
    /// fallback. A later call for the same target replaces the answer.
    pub fn route(&self, path: &str, reply: Reply) {
        let mut routes = lock(&self.routes);
        routes.retain(|(p, w, _)| !(p == path && w.is_none()));
        routes.push((path.to_owned(), None, reply));
    }

    /// The answer of each request to the target `path` whose body holds the text `needle`. The Bot API of Telegram has
    /// one path for each method, and the body names the chat. A later call for the same pair replaces the answer.
    pub fn route_body(&self, path: &str, needle: &str, reply: Reply) {
        let mut routes = lock(&self.routes);
        routes.retain(|(p, w, _)| !(p == path && w.as_deref() == Some(needle)));
        routes.push((path.to_owned(), Some(needle.to_owned()), reply));
    }

    /// The answer of each request after the pushed answers.
    pub fn set_fallback(&self, reply: Reply) {
        *lock(&self.fallback) = reply;
    }

    /// The requests, in their order.
    pub fn requests(&self) -> Vec<Request> {
        lock(&self.requests).clone()
    }

    /// The URL of a path on this server.
    pub fn url(&self, https: bool, path: &str) -> String {
        format!("{}://{}{path}", if https { "https" } else { "http" }, self.addr)
    }
}

async fn serve_http(
    mut io: SrvIo,
    requests: Arc<Mutex<Vec<Request>>>,
    script: Arc<Mutex<VecDeque<Reply>>>,
    fallback: Arc<Mutex<Reply>>,
    routes: Arc<Mutex<Routes>>,
) {
    let mut buf = Vec::new();
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let mut chunk = [0u8; 4096];
        match io.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if buf.len() > 1 << 20 {
            return;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length: usize =
        headers.iter().find(|(n, _)| n == "content-length").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < length {
        let mut chunk = [0u8; 4096];
        match io.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&body).into_owned();
    lock(&requests).push(Request {
        method: first.first().copied().unwrap_or("").to_owned(),
        path: first.get(1).copied().unwrap_or("").to_owned(),
        headers,
        body,
    });
    let target = first.get(1).copied().unwrap_or("");
    let routed = {
        let routes = lock(&routes);
        let on_body =
            routes.iter().find(|(p, w, _)| p == target && w.as_ref().is_some_and(|w| text.contains(w.as_str())));
        let on_path = routes.iter().find(|(p, w, _)| p == target && w.is_none());
        on_body.or(on_path).map(|(_, _, r)| r.clone())
    };
    let mut reply = routed.or_else(|| lock(&script).pop_front()).unwrap_or_else(|| lock(&fallback).clone());
    loop {
        match reply {
            Reply::Delay(d, next) => {
                tokio::time::sleep(d).await;
                reply = *next;
            }
            Reply::Raw(bytes) => {
                let _ = io.write_all(&bytes).await;
                let _ = io.shutdown().await;
                return;
            }
            Reply::SlowBody { status } => {
                let head = format!("HTTP/1.1 {status} X\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{{");
                let _ = io.write_all(head.as_bytes()).await;
                let _ = io.flush().await;
                tokio::time::sleep(Duration::from_secs(3600)).await;
                return;
            }
            Reply::Status { status, body, headers } => {
                let mut out = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
                for (n, v) in headers {
                    out.push_str(&format!("{n}: {v}\r\n"));
                }
                out.push_str("\r\n");
                let mut bytes = out.into_bytes();
                bytes.extend_from_slice(&body);
                let _ = io.write_all(&bytes).await;
                let _ = io.shutdown().await;
                return;
            }
        }
    }
}

// ------------------------------------------------------------------ SMTP

/// The mode of the fake SMTP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpMode {
    /// TLS at the connection.
    Implicit,
    /// TLS after `STARTTLS`, which the reply to `EHLO` offers.
    Starttls,
    /// A server with no TLS and no `STARTTLS` in its reply to `EHLO`.
    NoStarttls,
}

/// The fake SMTP server. Its log holds each line that it got, `<tls>` at the start of TLS, and `<data>` with the
/// message after `DATA`.
pub struct FakeSmtp {
    /// The address of the listener on `127.0.0.1`.
    pub addr: SocketAddr,
    log: Arc<Mutex<Vec<String>>>,
    replies: Arc<Mutex<Vec<(String, String)>>>,
    task: JoinHandle<()>,
}

impl Drop for FakeSmtp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeSmtp {
    /// Starts a server in a mode.
    pub async fn start(mode: SmtpMode) -> FakeSmtp {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let replies: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let (l, r) = (log.clone(), replies.clone());
        let task = tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (l, r) = (l.clone(), r.clone());
                tokio::spawn(async move {
                    let _ = serve_smtp(tcp, mode, l, r).await;
                });
            }
        });
        FakeSmtp { addr, log, replies, task }
    }

    /// The reply to each command line that starts with `prefix`, in place of the normal reply. `DATA.` is the end of
    /// the data.
    pub fn reply(&self, prefix: &str, reply: &str) {
        lock(&self.replies).push((prefix.to_owned(), reply.to_owned()));
    }

    /// The lines that the server got.
    pub fn log(&self) -> Vec<String> {
        lock(&self.log).clone()
    }
}

async fn read_line(io: &mut SrvIo, buf: &mut Vec<u8>) -> Option<String> {
    loop {
        if let Some(i) = buf.windows(2).position(|w| w == b"\r\n") {
            let line: Vec<u8> = buf.drain(..i + 2).collect();
            return Some(String::from_utf8_lossy(&line[..i]).into_owned());
        }
        let mut chunk = [0u8; 4096];
        match io.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
}

async fn serve_smtp(
    tcp: TcpStream,
    mode: SmtpMode,
    log: Arc<Mutex<Vec<String>>>,
    replies: Arc<Mutex<Vec<(String, String)>>>,
) -> io::Result<()> {
    let tls = acceptor();
    let mut io = if mode == SmtpMode::Implicit {
        lock(&log).push("<tls>".to_owned());
        SrvIo::Tls(Box::new(tls.accept(tcp).await?))
    } else {
        SrvIo::Plain(tcp)
    };
    let custom = |line: &str| -> Option<String> {
        lock(&replies).iter().find(|(p, _)| line.starts_with(p.as_str())).map(|(_, r)| format!("{r}\r\n"))
    };
    io.write_all(b"220 fake.example.org ESMTP\r\n").await?;
    let mut buf = Vec::new();
    while let Some(line) = read_line(&mut io, &mut buf).await {
        lock(&log).push(line.clone());
        let upper = line.to_ascii_uppercase();
        let normal = if upper.starts_with("EHLO ") {
            let starttls = mode == SmtpMode::Starttls && matches!(io, SrvIo::Plain(_));
            if starttls {
                "250-fake.example.org\r\n250-STARTTLS\r\n250 AUTH PLAIN\r\n".to_owned()
            } else {
                "250-fake.example.org\r\n250 AUTH PLAIN\r\n".to_owned()
            }
        } else if upper == "STARTTLS" {
            io.write_all(b"220 2.0.0 Ready to start TLS\r\n").await?;
            let SrvIo::Plain(tcp) = io else { return Ok(()) };
            lock(&log).push("<tls>".to_owned());
            io = SrvIo::Tls(Box::new(tls.accept(tcp).await?));
            continue;
        } else if upper.starts_with("AUTH PLAIN ") {
            "235 2.7.0 Authentication successful\r\n".to_owned()
        } else if upper.starts_with("MAIL FROM:") || upper.starts_with("RCPT TO:") {
            "250 2.1.0 Ok\r\n".to_owned()
        } else if upper == "DATA" {
            if let Some(r) = custom(&line) {
                io.write_all(r.as_bytes()).await?;
                continue;
            }
            io.write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n").await?;
            let mut data = String::new();
            loop {
                let Some(l) = read_line(&mut io, &mut buf).await else { return Ok(()) };
                if l == "." {
                    break;
                }
                data.push_str(&l);
                data.push_str("\r\n");
            }
            lock(&log).push(format!("<data>{data}"));
            let reply = custom("DATA.").unwrap_or_else(|| "250 2.0.0 Ok: queued\r\n".to_owned());
            io.write_all(reply.as_bytes()).await?;
            continue;
        } else if upper == "QUIT" {
            io.write_all(b"221 2.0.0 Bye\r\n").await?;
            return Ok(());
        } else {
            "502 5.5.2 Error: command not recognized\r\n".to_owned()
        };
        let reply = custom(&line).unwrap_or(normal);
        io.write_all(reply.as_bytes()).await?;
    }
    Ok(())
}

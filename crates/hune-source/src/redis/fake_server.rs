// SPDX-License-Identifier: MIT OR Apache-2.0
//! A fake server for the tests: a tokio TCP server on the loopback address. It reads commands in the RESP2 form
//! (arrays of bulk strings) and answers with the bytes that a handler gives. It records each command (16.9r,
//! RD12).
//!
//! The handler sees one command at a time and chooses an [`Action`]. The action is bytes to write as they are,
//! a close of the connection, no answer at all, an answer after a delay, an answer in small pieces, or an
//! answer and then a TLS `close_notify` on a link that stays open. A TLS server records the SNI name of each
//! connection.
//! The server never checks the bytes that the handler gives. A test can thus send RESP3 bytes, a huge length,
//! a count of 2^62, five levels of arrays, a cursor that is not digits, `MOVED`, `NOPERM`, `LOADING`, a key
//! outside the prefix, or an endless cursor. The module [`replies`] makes the bytes of the usual replies.
//!
//! The module is for tests. It reads each command with a strict parser: [`parse_command`].

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_rustls::{LazyConfigAcceptor, TlsAcceptor};

/// The most arguments of a command that the server accepts.
const MAX_ARGS: usize = 1_024;
/// The most bytes of one argument that the server accepts.
const MAX_ARG_BYTES: usize = 16 * 1024 * 1024;

/// One command that the server received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The arguments, the command name first.
    pub args: Vec<Vec<u8>>,
    /// The index of the connection, from 0.
    pub connection: usize,
    /// The index of the command on its connection, from 0.
    pub sequence: usize,
}

impl Request {
    /// The command name in upper case: the first argument.
    pub fn name(&self) -> String {
        self.args.first().map(|a| String::from_utf8_lossy(a).to_ascii_uppercase()).unwrap_or_default()
    }

    /// True when the first argument is this name, without regard to case.
    pub fn is(&self, name: &str) -> bool {
        self.name() == name
    }

    /// The argument `i` as text, or an empty text.
    pub fn arg(&self, i: usize) -> String {
        self.args.get(i).map(|a| String::from_utf8_lossy(a).into_owned()).unwrap_or_default()
    }
}

/// What the server does with a command.
#[derive(Debug, Clone)]
pub enum Action {
    /// Writes these bytes as they are.
    Reply(Vec<u8>),
    /// Writes these bytes and then closes the connection.
    ReplyAndClose(Vec<u8>),
    /// Closes the connection with no answer.
    Close,
    /// Reads the command and never answers. The server waits for the close of the client.
    Hang,
    /// Writes these bytes after a delay.
    Delayed(Duration, Vec<u8>),
    /// Writes these bytes in pieces of `chunk` bytes, with a delay after each piece.
    Drip { chunk: usize, delay: Duration, bytes: Vec<u8> },
    /// Writes these bytes, and after the delay sends a TLS `close_notify` with no close of the socket. The
    /// server then waits for the close of the client. A plain link gets the bytes only.
    ReplyThenCloseNotify { delay: Duration, bytes: Vec<u8> },
}

/// The function that chooses the action.
pub type Handler = Arc<dyn Fn(&Request) -> Action + Send + Sync>;

/// Makes a handler from a closure.
pub fn handler(f: impl Fn(&Request) -> Action + Send + Sync + 'static) -> Handler {
    Arc::new(f)
}

/// Makes a handler that answers `AUTH <user> <password>` and gives each other command to `inner`. A wrong user
/// or password gets the `WRONGPASS` error of the servers. A command before a good login gets `NOAUTH`.
pub fn with_login(user: &str, password: &str, inner: Handler) -> Handler {
    let (user, password) = (user.to_owned(), password.to_owned());
    let logged: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
    handler(move |req| {
        let mut logged = logged.lock().unwrap_or_else(PoisonError::into_inner);
        if req.is("AUTH") {
            return if req.args.len() == 3 && req.arg(1) == user && req.arg(2) == password {
                logged.push(req.connection);
                Action::Reply(replies::ok())
            } else {
                Action::Reply(replies::error("WRONGPASS invalid username-password pair or user is disabled."))
            };
        }
        if !logged.contains(&req.connection) {
            return Action::Reply(replies::error("NOAUTH Authentication required."));
        }
        drop(logged);
        inner(req)
    })
}

/// The bytes of the usual replies.
pub mod replies {
    /// `+OK`.
    pub fn ok() -> Vec<u8> {
        b"+OK\r\n".to_vec()
    }

    /// A simple string.
    pub fn simple(text: &str) -> Vec<u8> {
        format!("+{text}\r\n").into_bytes()
    }

    /// An error line: the text starts with the prefix.
    pub fn error(text: &str) -> Vec<u8> {
        format!("-{text}\r\n").into_bytes()
    }

    /// An integer.
    pub fn integer(value: i64) -> Vec<u8> {
        format!(":{value}\r\n").into_bytes()
    }

    /// A bulk string.
    pub fn bulk(bytes: &[u8]) -> Vec<u8> {
        let mut out = format!("${}\r\n", bytes.len()).into_bytes();
        out.extend_from_slice(bytes);
        out.extend_from_slice(b"\r\n");
        out
    }

    /// A null bulk string.
    pub fn null() -> Vec<u8> {
        b"$-1\r\n".to_vec()
    }

    /// An array of the given encoded items.
    pub fn array(items: &[Vec<u8>]) -> Vec<u8> {
        let mut out = format!("*{}\r\n", items.len()).into_bytes();
        for i in items {
            out.extend_from_slice(i);
        }
        out
    }

    /// The reply of SCAN: the cursor as a bulk string of digits, and an array of keys.
    pub fn scan(cursor: &str, keys: &[&[u8]]) -> Vec<u8> {
        let items: Vec<Vec<u8>> = keys.iter().map(|k| bulk(k)).collect();
        array(&[bulk(cursor.as_bytes()), array(&items)])
    }
}

/// One command that [`parse_command`] read, and the count of bytes that it took.
pub type Parsed = (Vec<Vec<u8>>, usize);

/// Reads one command from the start of `bytes`: `*<n>\r\n` and then `n` bulk strings. It gives the arguments
/// and the count of bytes that the command took, or `None` when the bytes are not a whole command yet.
///
/// # Errors
///
/// A text when the bytes are not a command in the array form (an inline command is an error).
pub fn parse_command(bytes: &[u8]) -> Result<Option<Parsed>, String> {
    fn line(bytes: &[u8], from: usize) -> Option<(&[u8], usize)> {
        let rest = bytes.get(from..)?;
        let i = rest.windows(2).position(|w| w == b"\r\n")?;
        Some((&rest[..i], from + i + 2))
    }
    fn number(text: &[u8]) -> Result<usize, String> {
        std::str::from_utf8(text).ok().and_then(|t| t.parse::<usize>().ok()).ok_or_else(|| "bad number".to_owned())
    }
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes[0] != b'*' {
        return Err("a command is not an array".to_owned());
    }
    let Some((head, mut pos)) = line(bytes, 1) else { return Ok(None) };
    let count = number(head)?;
    if count == 0 || count > MAX_ARGS {
        return Err("bad argument count".to_owned());
    }
    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        match bytes.get(pos) {
            None => return Ok(None),
            Some(b'$') => {}
            Some(_) => return Err("an argument is not a bulk string".to_owned()),
        }
        let Some((head, next)) = line(bytes, pos + 1) else { return Ok(None) };
        let len = number(head)?;
        if len > MAX_ARG_BYTES {
            return Err("an argument is too long".to_owned());
        }
        let end = next + len;
        if bytes.len() < end + 2 {
            return Ok(None);
        }
        if &bytes[end..end + 2] != b"\r\n" {
            return Err("a bulk string does not end with CR LF".to_owned());
        }
        args.push(bytes[next..end].to_vec());
        pos = end + 2;
    }
    Ok(Some((args, pos)))
}

/// Reads each command that `bytes` holds. The bytes MUST end at the end of a command.
///
/// # Errors
///
/// A text when the bytes are not a list of whole commands.
pub fn parse_commands(bytes: &[u8]) -> Result<Vec<Vec<Vec<u8>>>, String> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        match parse_command(rest)? {
            Some((args, used)) => {
                out.push(args);
                rest = &rest[used..];
            }
            None => return Err("the bytes end inside a command".to_owned()),
        }
    }
    Ok(out)
}

trait Stream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {
    /// Queues a TLS alert `close_notify`. A plain link has none.
    fn close_notify(&mut self) {}
}
impl Stream for TcpStream {}
impl Stream for tokio_rustls::server::TlsStream<TcpStream> {
    fn close_notify(&mut self) {
        self.get_mut().1.send_close_notify();
    }
}

/// The fake server.
pub struct FakeServer {
    /// The address that the server listens on.
    pub addr: SocketAddr,
    requests: Arc<Mutex<Vec<Request>>>,
    connections: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
    kill: Arc<Notify>,
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
    server_names: Arc<Mutex<Vec<Option<String>>>>,
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        for t in self.tasks.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            t.abort();
        }
    }
}

async fn serve(
    mut stream: Box<dyn Stream>,
    index: usize,
    handler: Handler,
    requests: Arc<Mutex<Vec<Request>>>,
    closed: Arc<AtomicUsize>,
    kill: Arc<Notify>,
) {
    let mut buf: Vec<u8> = Vec::new();
    let mut sequence = 0usize;
    'conn: loop {
        // Read until a whole command is in the buffer.
        let (args, used) = loop {
            match parse_command(&buf) {
                Ok(Some(found)) => break found,
                Ok(None) => {}
                Err(_) => break 'conn,
            }
            let mut chunk = [0u8; 4096];
            let n = tokio::select! {
                r = stream.read(&mut chunk) => match r { Ok(n) if n > 0 => n, _ => break 'conn },
                () = kill.notified() => break 'conn,
            };
            buf.extend_from_slice(&chunk[..n]);
        };
        buf.drain(..used);
        let req = Request { args, connection: index, sequence };
        sequence += 1;
        requests.lock().unwrap_or_else(PoisonError::into_inner).push(req.clone());
        match handler(&req) {
            Action::Reply(b) => {
                if stream.write_all(&b).await.is_err() {
                    break;
                }
            }
            Action::ReplyAndClose(b) => {
                let _ = stream.write_all(&b).await;
                let _ = stream.flush().await;
                break;
            }
            Action::Close => break,
            Action::Hang => {
                // Read until the client closes the link, so that the server sees the close.
                let mut byte = [0u8; 1];
                tokio::select! {
                    () = kill.notified() => {}
                    _ = stream.read(&mut byte) => {}
                }
                break;
            }
            Action::Delayed(d, b) => {
                tokio::time::sleep(d).await;
                if stream.write_all(&b).await.is_err() {
                    break;
                }
            }
            Action::Drip { chunk, delay, bytes } => {
                for piece in bytes.chunks(chunk.max(1)) {
                    if stream.write_all(piece).await.is_err() || stream.flush().await.is_err() {
                        break 'conn;
                    }
                    tokio::time::sleep(delay).await;
                }
            }
            Action::ReplyThenCloseNotify { delay, bytes } => {
                if stream.write_all(&bytes).await.is_err() || stream.flush().await.is_err() {
                    break;
                }
                tokio::time::sleep(delay).await;
                stream.close_notify();
                let _ = stream.flush().await;
                // The socket stays open until the client closes it or sends a byte.
                let mut byte = [0u8; 1];
                tokio::select! {
                    () = kill.notified() => {}
                    _ = stream.read(&mut byte) => {}
                }
                break;
            }
        }
    }
    closed.fetch_add(1, Ordering::SeqCst);
}

impl FakeServer {
    /// Starts a server with no TLS.
    pub async fn start(handler: Handler) -> FakeServer {
        FakeServer::start_with(handler, None).await
    }

    /// Starts a server that speaks TLS with the acceptor.
    pub async fn start_tls(handler: Handler, acceptor: TlsAcceptor) -> FakeServer {
        FakeServer::start_with(handler, Some(acceptor)).await
    }

    /// Starts a server that speaks TLS with the acceptor, on a free port of the address `ip`.
    ///
    /// # Panics
    ///
    /// When the address cannot take a listener.
    pub async fn start_tls_at(ip: std::net::IpAddr, handler: Handler, acceptor: TlsAcceptor) -> FakeServer {
        FakeServer::start_at(SocketAddr::new(ip, 0), handler, Some(acceptor)).await
    }

    async fn start_with(handler: Handler, acceptor: Option<TlsAcceptor>) -> FakeServer {
        FakeServer::start_at(SocketAddr::from(([127, 0, 0, 1], 0)), handler, acceptor).await
    }

    async fn start_at(bind: SocketAddr, handler: Handler, acceptor: Option<TlsAcceptor>) -> FakeServer {
        let listener = TcpListener::bind(bind).await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicUsize::new(0));
        let kill = Arc::new(Notify::new());
        let tasks: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        let server_names: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let accept = {
            let (requests, connections, closed, kill, tasks, names) = (
                requests.clone(),
                connections.clone(),
                closed.clone(),
                kill.clone(),
                tasks.clone(),
                server_names.clone(),
            );
            tokio::spawn(async move {
                loop {
                    let Ok((tcp, _)) = listener.accept().await else { break };
                    let index = connections.fetch_add(1, Ordering::SeqCst);
                    let (handler, requests, closed, kill, names) =
                        (handler.clone(), requests.clone(), closed.clone(), kill.clone(), names.clone());
                    let acceptor = acceptor.clone();
                    let task = tokio::spawn(async move {
                        let stream: Box<dyn Stream> = match acceptor {
                            None => Box::new(tcp) as Box<dyn Stream>,
                            Some(a) => {
                                // The ClientHello first: the SNI name is recorded even when the handshake fails.
                                let accepted =
                                    match LazyConfigAcceptor::new(rustls::server::Acceptor::default(), tcp).await {
                                        Ok(start) => {
                                            let name = start.client_hello().server_name().map(str::to_owned);
                                            names.lock().unwrap_or_else(PoisonError::into_inner).push(name);
                                            start.into_stream(a.config().clone()).await.ok()
                                        }
                                        Err(_) => None,
                                    };
                                match accepted {
                                    Some(s) => Box::new(s),
                                    None => {
                                        closed.fetch_add(1, Ordering::SeqCst);
                                        return;
                                    }
                                }
                            }
                        };
                        serve(stream, index, handler, requests, closed, kill).await;
                    });
                    tasks.lock().unwrap_or_else(PoisonError::into_inner).push(task);
                }
            })
        };
        tasks.lock().unwrap_or_else(PoisonError::into_inner).push(accept);
        FakeServer { addr, requests, connections, closed, kill, tasks, server_names }
    }

    /// The SNI name of each TLS connection, in the order of the ClientHello: `None` for a connection with no
    /// SNI. An IP address never goes in SNI (RFC 6066).
    pub fn server_names(&self) -> Vec<Option<String>> {
        self.server_names.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The port that the server listens on.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The commands that the server received, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The commands with this name, in order.
    pub fn requests_named(&self, name: &str) -> Vec<Request> {
        self.requests().into_iter().filter(|r| r.is(name)).collect()
    }

    /// The count of connections that the server accepted.
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    /// The count of connections that are closed now.
    pub fn closed(&self) -> usize {
        self.closed.load(Ordering::SeqCst)
    }

    /// Closes each connection that waits for a command.
    pub fn close_connections(&self) {
        self.kill.notify_waiters();
    }

    /// Waits until the server has seen `n` closed connections, or 3 s.
    pub async fn wait_closed(&self, n: usize) -> bool {
        for _ in 0..300 {
            if self.closed() >= n {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parser_reads_arrays_of_bulk_strings_and_refuses_inline_commands() {
        let (args, used) = parse_command(b"*2\r\n$4\r\nPING\r\n$1\r\nx\r\nrest").unwrap().unwrap();
        assert_eq!(args, vec![b"PING".to_vec(), b"x".to_vec()]);
        assert_eq!(used, 21);
        assert_eq!(parse_command(b"*2\r\n$4\r\nPING\r\n$1\r\n").unwrap(), None);
        assert!(parse_command(b"PING\r\n").is_err());
        assert!(parse_command(b"*1\r\n:1\r\n").is_err());
        assert!(parse_command(b"*1\r\n$1\r\nxyz\r\n").is_err());
        assert!(parse_command(b"*0\r\n").is_err());
        // A bulk with a CR LF inside stays one argument.
        let (args, _) = parse_command(b"*1\r\n$4\r\na\r\nb\r\n").unwrap().unwrap();
        assert_eq!(args, vec![b"a\r\nb".to_vec()]);
        assert_eq!(parse_commands(b"*1\r\n$1\r\na\r\n*1\r\n$1\r\nb\r\n").unwrap().len(), 2);
        assert!(parse_commands(b"*1\r\n$1\r\na").is_err());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! One connection to one MySQL or MariaDB server (8e.4, 8e.6, 8e.17).
//!
//! A connection does the TCP connect, the optional TLS upgrade and the login. It carries one command at a
//! time. The reader checks the size of each packet against its cap BEFORE it reads the body. After an error
//! the connection is `broken` and refuses each new command: the caller closes it.
//!
//! The client never sets `CLIENT_LOCAL_FILES`, and an answer that starts with 0xFB (a request for a file)
//! stops the connection with [`ConnError::LocalInfile`]. The commands are the closed list of `wire::COMMANDS`.
//! The text of a caller goes only through [`Conn::prepare`] (`COM_STMT_PREPARE`). `COM_QUERY` takes a value
//! of `fixed::Fixed` only ([`Conn::run_fixed`]).
//!
//! # Time limits
//!
//! This module has no timer. The caller (`session::Connector`, `exec`, `kill`) wraps each call in a timeout.
//! A future that a timeout drops leaves the connection in an unknown state: the caller drops the connection.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpSocket, TcpStream};
use tokio_rustls::TlsConnector;

use crate::mysql::auth::{Auth, AuthError, Plugin, Step};
use crate::mysql::fixed::Fixed;
use crate::mysql::wire::{
    self, Assembler, Column, Handshake, Head, Initial, LOGIN_CAP, Login, OkPacket, STEP_CAP, ServerError, WireError,
    cap, com,
};

/// The most rows that a constant statement of the probe can give (8e.13).
pub(crate) const FIXED_MAX_ROWS: usize = 4096;

/// The most bytes of rows that one constant statement can give: 1 MiB in all (8e.7).
pub(crate) const FIXED_MAX_BYTES: usize = 1 << 20;

/// The most bytes of column definitions that one answer can hold: 4 MiB.
const METADATA_CAP: usize = 4 << 20;

/// The longest packet with the sequence id 0 that Hune reads to see if it is the error 4031.
const IDLE_ERR_MAX: usize = 4096;

/// The error number that MySQL sends by itself when it closes an idle connection (8e.4).
const ER_CLIENT_INTERACTION_TIMEOUT: u16 = 4031;

/// The failure of one call on a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConnError {
    /// The transport failed or closed, or the server closed an idle connection. The text names the kind.
    Lost(String),
    /// The server sent an ERR packet.
    Server(ServerError),
    /// The server sent bytes that the protocol does not permit. The text is fixed.
    Protocol(&'static str),
    /// A packet is above its cap. The caller decides the code: the bytes limit or a bad response.
    TooLarge,
    /// The server asked for a local file (8e.17). The client sent no byte of a file.
    LocalInfile,
    /// The certificate of the server failed the check (8e.4).
    Certificate(String),
    /// The client refuses what the server offers or asks: a plugin, TLS, a capability. The text is fixed.
    Refused(&'static str),
    /// A prepared statement has more than 4096 columns or parameters (8e.7). The connection is closed: Hune did not
    /// read the definitions.
    TooManyColumns,
}

impl std::fmt::Display for ConnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnError::Lost(w) => write!(f, "connection lost: {w}"),
            ConnError::Server(e) => write!(f, "server error {}", e.code),
            ConnError::Protocol(w) => write!(f, "protocol fault: {w}"),
            ConnError::TooLarge => f.write_str("packet above its cap"),
            ConnError::LocalInfile => f.write_str("request for a local file"),
            ConnError::Certificate(w) => write!(f, "certificate: {w}"),
            ConnError::Refused(w) => write!(f, "refused: {w}"),
            ConnError::TooManyColumns => f.write_str("more than 4096 columns"),
        }
    }
}

impl std::error::Error for ConnError {}

type R<T> = Result<T, ConnError>;

/// Names an I/O error without a path or an address.
fn io_kind(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::ConnectionRefused => "connection refused".to_owned(),
        io::ErrorKind::ConnectionReset => "connection reset".to_owned(),
        io::ErrorKind::ConnectionAborted => "connection aborted".to_owned(),
        io::ErrorKind::UnexpectedEof => "the server closed the connection".to_owned(),
        io::ErrorKind::BrokenPipe => "broken pipe".to_owned(),
        io::ErrorKind::TimedOut => "timed out".to_owned(),
        io::ErrorKind::NotFound => "host not found".to_owned(),
        k => format!("{k}"),
    }
}

fn lost(e: &io::Error) -> ConnError {
    ConnError::Lost(io_kind(e))
}

impl From<WireError> for ConnError {
    fn from(e: WireError) -> ConnError {
        match e {
            WireError::TooLarge { .. } => ConnError::TooLarge,
            WireError::Short(w) | WireError::Bad(w) => ConnError::Protocol(w),
            WireError::Sequence { .. } => ConnError::Protocol("the sequence id of a packet is not the next one"),
            WireError::Version(_) => ConnError::Protocol("the protocol version is not 10"),
            WireError::UnknownType(_) => ConnError::Protocol("a column has a type code that the client does not know"),
        }
    }
}

/// The TLS part of the settings: the connector and the name that the certificate MUST hold.
#[derive(Clone)]
pub(crate) struct TlsSettings {
    /// The connector with the CA of the block as the only trust root.
    pub connector: TlsConnector,
    /// The name for the check and for SNI: the `host` of the block.
    pub server_name: ServerName<'static>,
}

/// What a connection needs (8e.4).
#[derive(Clone)]
pub(crate) struct Target {
    /// The one host of the block.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The user name.
    pub user: String,
    /// The password. It never goes to a log.
    pub password: Vec<u8>,
    /// The default database.
    pub database: String,
    /// The one plugin of the login.
    pub plugin: Plugin,
    /// TLS, or `None` for `tls_mode = "disable"`.
    pub tls: Option<TlsSettings>,
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("password", &"(hidden)")
            .field("database", &self.database)
            .field("plugin", &self.plugin)
            .field("tls", &self.tls.is_some())
            .finish()
    }
}

enum Io {
    /// Holds the place of the stream during the TLS upgrade.
    Gone,
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Io {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Gone => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
            Io::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Io {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Io::Gone => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
            Io::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Gone => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
            Io::Plain(s) => Pin::new(s).poll_flush(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Gone => Poll::Ready(Ok(())),
            Io::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// Opens one TCP connection to `host` and `port`: each address in turn, keepalive on, Nagle off (8e.4).
pub(crate) async fn tcp_connect(host: &str, port: u16) -> R<TcpStream> {
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|e| lost(&e))?.collect();
    let mut last = ConnError::Lost("host not found".to_owned());
    for addr in addrs {
        let socket = if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() };
        let socket = match socket {
            Ok(s) => s,
            Err(e) => {
                last = lost(&e);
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
            Err(e) => last = lost(&e),
        }
    }
    Err(last)
}

/// A prepared statement. Hune sends no parameter, so `params` MUST be 0 to run it.
#[derive(Debug, Clone)]
pub(crate) struct Prepared {
    /// The id of the statement.
    pub id: u32,
    /// The number of parameters.
    pub params: u16,
    /// The columns of the result. Empty for a statement that gives no result set.
    pub columns: Vec<Column>,
}

/// The rows of a constant statement. A value is raw bytes, or `None` for NULL.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TextRows {
    /// The rows.
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
}

/// The answer to a constant statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    /// An OK packet.
    Ok,
    /// A result set in the text form.
    Rows(TextRows),
}

/// The first answer to `COM_STMT_EXECUTE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExecHead {
    /// An OK packet: the statement gave no result set.
    NoResult,
    /// A result set with these columns.
    Columns(Vec<Column>),
}

/// One packet after the column definitions of a result set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RowPacket {
    /// The payload of a binary row.
    Row(Vec<u8>),
    /// The end of the result set.
    End(OkPacket),
}

/// A connection.
pub(crate) struct Conn {
    io: Io,
    seq: u8,
    tls: bool,
    broken: bool,
    connection_id: u32,
    server_version: String,
    peer: Option<SocketAddr>,
}

impl std::fmt::Debug for Conn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conn").field("connection_id", &self.connection_id).field("tls", &self.tls).finish()
    }
}

impl Conn {
    /// Connects and logs in. The caller applies `connect_timeout` to the call.
    ///
    /// # Errors
    ///
    /// The transport fails, the certificate fails, the server or the client refuses a flag, a plugin or TLS,
    /// the login fails, or a packet breaks the protocol.
    pub(crate) async fn open(t: &Target) -> R<Conn> {
        let tcp = tcp_connect(&t.host, t.port).await?;
        Conn::start(t, tcp).await
    }

    /// Connects to one address and logs in, with the TLS name and SNI of `host`. The kill of a query uses the address
    /// of the query connection, so it reaches the server that runs the statement (8e.8).
    ///
    /// # Errors
    ///
    /// As [`Conn::open`].
    pub(crate) async fn open_at(t: &Target, addr: SocketAddr) -> R<Conn> {
        let socket = if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() }.map_err(|e| lost(&e))?;
        let _ = socket.set_keepalive(true);
        let tcp = socket.connect(addr).await.map_err(|e| lost(&e))?;
        let _ = tcp.set_nodelay(true);
        Conn::start(t, tcp).await
    }

    async fn start(t: &Target, tcp: TcpStream) -> R<Conn> {
        let peer = tcp.peer_addr().ok();
        let mut c = Conn {
            io: Io::Plain(tcp),
            seq: 0,
            tls: false,
            broken: false,
            connection_id: 0,
            server_version: String::new(),
            peer,
        };
        let first = c.read_packet(LOGIN_CAP).await?;
        let hs = match wire::parse_initial(&first)? {
            Initial::Hello(h) => h,
            Initial::Err(e) => return Err(ConnError::Server(e)),
        };
        c.login(t, hs).await?;
        Ok(c)
    }

    async fn login(&mut self, t: &Target, hs: Handshake) -> R<()> {
        if hs.caps & cap::REQUIRED != cap::REQUIRED {
            return Err(ConnError::Refused("the server lacks a capability flag that the client needs"));
        }
        self.connection_id = hs.connection_id;
        self.server_version = hs.server_version.clone();
        let flags = cap::client_flags(t.tls.is_some());
        if let Some(tls) = &t.tls {
            if hs.caps & cap::SSL == 0 {
                return Err(ConnError::Refused("the server does not offer TLS"));
            }
            self.write_packet(&wire::ssl_request(flags)).await?;
            self.upgrade(tls).await?;
        }
        let mut auth = Auth::new(t.plugin, &t.password, self.tls);
        let first_answer = auth.first_answer(&hs.scramble);
        let resp = wire::handshake_response(&Login {
            caps: flags,
            user: &t.user,
            auth: &first_answer,
            database: &t.database,
            plugin: auth.plugin().name(),
        })?;
        self.write_packet(&resp).await?;
        loop {
            let p = self.read_packet(LOGIN_CAP).await?;
            match auth.on_packet(&p) {
                Ok(Step::Done) => return Ok(()),
                Ok(Step::Wait) => {}
                Ok(Step::Send(bytes)) => self.write_packet(&bytes).await?,
                Err(AuthError::Server(e)) => return Err(self.fail(ConnError::Server(e))),
                Err(AuthError::Refused(w)) => return Err(self.fail(ConnError::Refused(w))),
                Err(AuthError::Bad(w)) => return Err(self.fail(ConnError::Protocol(w))),
            }
        }
    }

    fn fail(&mut self, e: ConnError) -> ConnError {
        self.broken = true;
        e
    }

    async fn upgrade(&mut self, t: &TlsSettings) -> R<()> {
        let Io::Plain(tcp) = std::mem::replace(&mut self.io, Io::Gone) else {
            return Err(self.fail(ConnError::Protocol("the link is already inside TLS")));
        };
        match t.connector.connect(t.server_name.clone(), tcp).await {
            Ok(s) => {
                self.io = Io::Tls(Box::new(s));
                self.tls = true;
                Ok(())
            }
            Err(e) => {
                self.broken = true;
                Err(match crate::conn::classify_tls_error(&e) {
                    crate::conn::ConnectError::Misconfigured(m) => ConnError::Certificate(m),
                    crate::conn::ConnectError::Unavailable(m) => ConnError::Lost(m),
                })
            }
        }
    }

    // -- packets --

    /// Reads one message: the parts of a split packet are joined. The cap is checked at each header, before
    /// the body is read. A packet with the sequence id 0 and the error 4031 is a lost connection (8e.4).
    pub(crate) async fn read_packet(&mut self, cap_bytes: usize) -> R<Vec<u8>> {
        let r = self.read_packet_inner(cap_bytes).await;
        if r.is_err() {
            self.broken = true;
        }
        r
    }

    async fn read_packet_inner(&mut self, cap_bytes: usize) -> R<Vec<u8>> {
        let mut asm = Assembler::new(cap_bytes, self.seq);
        let mut out = Vec::new();
        loop {
            let mut h = [0u8; 4];
            self.io.read_exact(&mut h).await.map_err(|e| lost(&e))?;
            let len = match asm.header(h) {
                Ok(len) => len,
                Err(WireError::Sequence { got: 0, .. }) if out.is_empty() => return self.idle_error(h).await,
                Err(e) => return Err(e.into()),
            };
            let at = out.len();
            out.resize(at + len, 0);
            self.io.read_exact(&mut out[at..]).await.map_err(|e| lost(&e))?;
            if !Assembler::more(len) {
                break;
            }
        }
        self.seq = asm.seq();
        Ok(out)
    }

    /// Reads the body of a packet with the sequence id 0 where another id is due. When it is the ERR packet
    /// 4031, the server closed an idle connection: a lost connection. Else it is a protocol fault.
    async fn idle_error(&mut self, header: [u8; 4]) -> R<Vec<u8>> {
        let len = u32::from_le_bytes([header[0], header[1], header[2], 0]) as usize;
        if len > IDLE_ERR_MAX {
            return Err(ConnError::Protocol("the sequence id of a packet is not the next one"));
        }
        let mut body = vec![0u8; len];
        self.io.read_exact(&mut body).await.map_err(|e| lost(&e))?;
        match wire::parse_err(&body) {
            Ok(e) if e.code == ER_CLIENT_INTERACTION_TIMEOUT => {
                Err(ConnError::Lost("the server closed an idle connection".to_owned()))
            }
            _ => Err(ConnError::Protocol("the sequence id of a packet is not the next one")),
        }
    }

    /// Writes one message with the 16 MiB split. The sequence id continues from the last packet.
    async fn write_packet(&mut self, payload: &[u8]) -> R<()> {
        let mut buf = Vec::with_capacity(payload.len() + 4);
        wire::put_packets(&mut buf, &mut self.seq, payload);
        let r = async {
            self.io.write_all(&buf).await?;
            self.io.flush().await
        }
        .await;
        r.map_err(|e| {
            self.broken = true;
            lost(&e)
        })
    }

    /// Sends a command. The sequence id restarts at 0.
    async fn send_command(&mut self, payload: &[u8]) -> R<()> {
        if self.broken {
            return Err(ConnError::Lost("the connection is closed".to_owned()));
        }
        debug_assert!(wire::COMMANDS.contains(&payload[0]));
        self.seq = 0;
        self.write_packet(payload).await
    }

    // -- accessors --

    /// Gives the connection id of the handshake. `KILL QUERY` uses it (8e.8).
    pub(crate) fn connection_id(&self) -> u32 {
        self.connection_id
    }

    /// Gives the address of the server at the TCP level. The kill of a query goes to this address (8e.8).
    pub(crate) fn peer(&self) -> Option<SocketAddr> {
        self.peer
    }

    /// Gives the version text of the handshake.
    pub(crate) fn server_version(&self) -> &str {
        &self.server_version
    }

    /// Tells if an error left the connection in an unknown state. A broken connection never goes back to a pool.
    pub(crate) fn is_broken(&self) -> bool {
        self.broken
    }

    // -- commands --

    /// Runs one constant statement by `COM_QUERY` and reads its answer. A result set holds at most
    /// [`FIXED_MAX_ROWS`] rows and [`FIXED_MAX_BYTES`] bytes of rows.
    pub(crate) async fn run_fixed(&mut self, f: Fixed) -> R<Reply> {
        self.send_command(&f.payload()).await?;
        let p = self.read_packet(STEP_CAP).await?;
        match wire::parse_head(&p).map_err(|e| self.fail(e.into()))? {
            Head::Err(e) => Err(ConnError::Server(e)),
            Head::LocalInfile => Err(self.fail(ConnError::LocalInfile)),
            Head::Ok(ok) => self.finish_ok(ok).map(|()| Reply::Ok),
            Head::ResultSet(n) => {
                let columns = self.read_columns(usize::from(n)).await?;
                let mut rows = Vec::new();
                let mut total = 0usize;
                loop {
                    let p = self.read_packet(STEP_CAP).await?;
                    total += p.len();
                    if total > FIXED_MAX_BYTES {
                        return Err(self.fail(ConnError::Protocol("a constant statement gave more than 1 MiB of rows")));
                    }
                    if wire::is_end_marker(&p) {
                        let end = wire::parse_end(&p).map_err(|e| self.fail(e.into()))?;
                        self.finish_ok(end)?;
                        return Ok(Reply::Rows(TextRows { rows }));
                    }
                    if p.first() == Some(&0xFF) {
                        let e = wire::parse_err(&p).map_err(|e| self.fail(e.into()))?;
                        return Err(ConnError::Server(e));
                    }
                    if rows.len() >= FIXED_MAX_ROWS {
                        return Err(self.fail(ConnError::Protocol("a constant statement gave too many rows")));
                    }
                    let row = wire::parse_text_row(&p, columns.len()).map_err(|e| self.fail(e.into()))?;
                    rows.push(row.into_iter().map(|v| v.map(<[u8]>::to_vec)).collect());
                }
            }
        }
    }

    fn finish_ok(&mut self, ok: OkPacket) -> R<()> {
        if ok.status & wire::status::MORE_RESULTS_EXISTS != 0 {
            return Err(self.fail(ConnError::Protocol("the server has more than one result set")));
        }
        Ok(())
    }

    async fn read_columns(&mut self, n: usize) -> R<Vec<Column>> {
        let mut columns = Vec::with_capacity(n);
        let mut total = 0usize;
        for _ in 0..n {
            let p = self.read_packet(STEP_CAP).await?;
            total += p.len();
            if total > METADATA_CAP {
                return Err(self.fail(ConnError::Protocol("the column definitions are too large")));
            }
            columns.push(wire::parse_column(&p).map_err(|e| self.fail(e.into()))?);
        }
        Ok(columns)
    }

    /// Prepares a statement by `COM_STMT_PREPARE` and reads the definitions of the parameters and of the
    /// columns. This is the only path of the text of a caller (8e.6, step 6).
    pub(crate) async fn prepare(&mut self, text: &str) -> R<Prepared> {
        self.send_command(&wire::com_text(com::STMT_PREPARE, text)).await?;
        let p = self.read_packet(STEP_CAP).await?;
        if p.first() == Some(&0xFF) {
            let e = wire::parse_err(&p).map_err(|e| self.fail(e.into()))?;
            return Err(ConnError::Server(e));
        }
        let ok = wire::parse_prepare_ok(&p).map_err(|e| self.fail(e.into()))?;
        if u64::from(ok.columns) > wire::MAX_COLUMNS || u64::from(ok.params) > wire::MAX_COLUMNS {
            return Err(self.fail(ConnError::TooManyColumns));
        }
        // The definitions of the parameters carry no value that Hune reads.
        self.read_columns(usize::from(ok.params)).await?;
        let columns = self.read_columns(usize::from(ok.columns)).await?;
        Ok(Prepared { id: ok.stmt_id, params: ok.params, columns })
    }

    /// Sends `COM_STMT_EXECUTE` with no parameter and no cursor, and reads the first answer. A statement with
    /// parameters is refused before any byte goes out.
    pub(crate) async fn execute(&mut self, st: &Prepared) -> R<ExecHead> {
        if st.params != 0 {
            return Err(ConnError::Refused("the statement has parameters"));
        }
        self.send_command(&wire::com_execute(st.id)).await?;
        let p = self.read_packet(STEP_CAP).await?;
        match wire::parse_head(&p).map_err(|e| self.fail(e.into()))? {
            Head::Err(e) => Err(ConnError::Server(e)),
            Head::LocalInfile => Err(self.fail(ConnError::LocalInfile)),
            Head::Ok(ok) => self.finish_ok(ok).map(|()| ExecHead::NoResult),
            Head::ResultSet(n) => self.read_columns(usize::from(n)).await.map(ExecHead::Columns),
        }
    }

    /// Reads the next packet of a result set: a row, or the end. An ERR packet is an error. `cap_bytes` is the
    /// cap of one row (8e.7).
    pub(crate) async fn next_row(&mut self, cap_bytes: usize) -> R<RowPacket> {
        let p = self.read_packet(cap_bytes).await?;
        if wire::is_end_marker(&p) {
            let end = wire::parse_end(&p).map_err(|e| self.fail(e.into()))?;
            self.finish_ok(end)?;
            return Ok(RowPacket::End(end));
        }
        if p.first() == Some(&0xFF) {
            let e = wire::parse_err(&p).map_err(|e| self.fail(e.into()))?;
            return Err(ConnError::Server(e));
        }
        Ok(RowPacket::Row(p))
    }

    /// Closes a prepared statement. The server sends no answer.
    pub(crate) async fn close_statement(&mut self, id: u32) -> R<()> {
        self.send_command(&wire::com_close(id)).await
    }

    /// Resets the session on the server by `COM_RESET_CONNECTION` (8e.10).
    pub(crate) async fn reset(&mut self) -> R<()> {
        self.send_command(&[com::RESET_CONNECTION]).await?;
        let p = self.read_packet(STEP_CAP).await?;
        match wire::parse_head(&p).map_err(|e| self.fail(e.into()))? {
            Head::Ok(ok) => self.finish_ok(ok),
            Head::Err(e) => Err(ConnError::Server(e)),
            _ => Err(self.fail(ConnError::Protocol("COM_RESET_CONNECTION did not give an OK packet"))),
        }
    }

    /// Sends `COM_QUIT` and closes the socket.
    pub(crate) async fn quit(mut self) {
        if self.send_command(&[com::QUIT]).await.is_ok() {
            let _ = self.io.shutdown().await;
        }
    }
}

/// Makes a TLS connector from the settings of the block. The CA of the block is the only trust root (8e.4).
pub(crate) fn tls_settings(ca_pem: &[u8], host: &str) -> Result<TlsSettings, crate::error::SourceSetupError> {
    let cfg = crate::conn::tls_client_config(&crate::config::SourceTls {
        ca_pem: ca_pem.to_vec(),
        server_name: host.to_owned(),
    })?;
    let server_name = ServerName::try_from(host.to_owned())
        .map_err(|_| crate::error::SourceSetupError::new("host: the value is not a valid name for a certificate"))?;
    Ok(TlsSettings { connector: TlsConnector::from(Arc::new(cfg)), server_name })
}

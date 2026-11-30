// SPDX-License-Identifier: MIT OR Apache-2.0
//! The pure codec of the MySQL client protocol (8e.4, 8e.17).
//!
//! Each function takes bytes and gives a value, or takes a value and gives bytes. The module does
//! no I/O and holds no socket. Each reader is total: it never panics, and it never allocates for a
//! length that the bytes left cannot hold. The fuzz target `mysql_wire_decode` gives random bytes to
//! these readers (16.16).
//!
//! The client always sets `CLIENT_DEPRECATE_EOF`. The end of a result set is thus an OK packet with
//! the header byte 0xFE ([`parse_end`]), and the client has no reader for the old EOF packet.

use std::fmt;

/// The largest payload of one packet. A payload of this size means that another part follows.
pub const MAX_PART: usize = 0x00FF_FFFF;

/// The most columns of a result set that the reader accepts. MySQL allows 4096 columns in a table.
pub const MAX_COLUMNS: u64 = 4096;

/// The largest packet of the login phase and of each step that is not a row (8e.7): 1 MiB.
pub const STEP_CAP: usize = 1 << 20;

/// The largest packet of the handshake and of the login messages: 64 KiB.
pub const LOGIN_CAP: usize = 64 * 1024;

/// The error of a codec function. The text never holds a value of the data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// The bytes end before the field ends.
    Short(&'static str),
    /// A field has a value that the protocol does not permit.
    Bad(&'static str),
    /// A packet part would take the payload above the cap.
    TooLarge {
        /// The cap that the caller gave.
        cap: usize,
        /// The size of the payload with the new part.
        seen: usize,
    },
    /// The sequence id of a packet is not the expected one.
    Sequence {
        /// The id that the client expects.
        expected: u8,
        /// The id of the packet.
        got: u8,
    },
    /// The server speaks another protocol version than 10.
    Version(u8),
    /// A column has a type code that the reader does not know.
    UnknownType(u8),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::Short(w) => write!(f, "the packet ends inside {w}"),
            WireError::Bad(w) => write!(f, "bad packet: {w}"),
            WireError::TooLarge { cap, seen } => write!(f, "packet of {seen} bytes above the cap of {cap}"),
            WireError::Sequence { expected, got } => write!(f, "sequence id {got}, expected {expected}"),
            WireError::Version(v) => write!(f, "protocol version {v}, expected 10"),
            WireError::UnknownType(t) => write!(f, "unknown column type {t}"),
        }
    }
}

impl std::error::Error for WireError {}

type R<T> = Result<T, WireError>;

/// The capability flags of the handshake (8e.4).
pub mod cap {
    /// `CLIENT_CONNECT_WITH_DB`.
    pub const CONNECT_WITH_DB: u32 = 1 << 3;
    /// `CLIENT_COMPRESS`. The client never sets it.
    pub const COMPRESS: u32 = 1 << 5;
    /// `CLIENT_LOCAL_FILES`. The client never sets it.
    pub const LOCAL_FILES: u32 = 1 << 7;
    /// `CLIENT_PROTOCOL_41`.
    pub const PROTOCOL_41: u32 = 1 << 9;
    /// `CLIENT_SSL`.
    pub const SSL: u32 = 1 << 11;
    /// `CLIENT_TRANSACTIONS`.
    pub const TRANSACTIONS: u32 = 1 << 13;
    /// `CLIENT_SECURE_CONNECTION`.
    pub const SECURE_CONNECTION: u32 = 1 << 15;
    /// `CLIENT_MULTI_STATEMENTS`. The client never sets it.
    pub const MULTI_STATEMENTS: u32 = 1 << 16;
    /// `CLIENT_MULTI_RESULTS`. The client never sets it.
    pub const MULTI_RESULTS: u32 = 1 << 17;
    /// `CLIENT_PLUGIN_AUTH`.
    pub const PLUGIN_AUTH: u32 = 1 << 19;
    /// `CLIENT_CONNECT_ATTRS`. The client never sets it.
    pub const CONNECT_ATTRS: u32 = 1 << 20;
    /// `CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA`.
    pub const PLUGIN_AUTH_LENENC_CLIENT_DATA: u32 = 1 << 21;
    /// `CLIENT_DEPRECATE_EOF`.
    pub const DEPRECATE_EOF: u32 = 1 << 24;
    /// `CLIENT_QUERY_ATTRIBUTES`. The client never sets it.
    pub const QUERY_ATTRIBUTES: u32 = 1 << 27;

    /// The flags that the server MUST offer. The client sets the same flags (8e.4).
    pub const REQUIRED: u32 =
        PROTOCOL_41 | SECURE_CONNECTION | PLUGIN_AUTH | PLUGIN_AUTH_LENENC_CLIENT_DATA | TRANSACTIONS | DEPRECATE_EOF;

    /// The flags that the client never sets (8e.4).
    pub const REFUSED: u32 =
        LOCAL_FILES | MULTI_STATEMENTS | MULTI_RESULTS | COMPRESS | CONNECT_ATTRS | QUERY_ATTRIBUTES;

    /// Gives the flags of `SSLRequest` and of `HandshakeResponse41`: both packets carry the same value,
    /// because the server reads the flags of the first packet.
    pub const fn client_flags(tls: bool) -> u32 {
        let base = REQUIRED | CONNECT_WITH_DB;
        if tls { base | SSL } else { base }
    }
}

/// The server status flags that the client reads.
pub mod status {
    /// A transaction is open.
    pub const IN_TRANS: u16 = 1;
    /// Another result set follows.
    pub const MORE_RESULTS_EXISTS: u16 = 8;
}

/// The column flags that the client reads.
pub mod colflag {
    /// The column is `NOT NULL`.
    pub const NOT_NULL: u16 = 1;
    /// The column is unsigned.
    pub const UNSIGNED: u16 = 32;
    /// The column is an `ENUM`.
    pub const ENUM: u16 = 256;
    /// The column is a `SET`.
    pub const SET: u16 = 2048;
}

/// The column type codes of the protocol.
pub mod ty {
    /// `DECIMAL` (old).
    pub const DECIMAL: u8 = 0;
    /// `TINY`.
    pub const TINY: u8 = 1;
    /// `SHORT`.
    pub const SHORT: u8 = 2;
    /// `LONG`.
    pub const LONG: u8 = 3;
    /// `FLOAT`.
    pub const FLOAT: u8 = 4;
    /// `DOUBLE`.
    pub const DOUBLE: u8 = 5;
    /// `NULL`.
    pub const NULL: u8 = 6;
    /// `TIMESTAMP`.
    pub const TIMESTAMP: u8 = 7;
    /// `LONGLONG`.
    pub const LONGLONG: u8 = 8;
    /// `INT24`.
    pub const INT24: u8 = 9;
    /// `DATE`.
    pub const DATE: u8 = 10;
    /// `TIME`.
    pub const TIME: u8 = 11;
    /// `DATETIME`.
    pub const DATETIME: u8 = 12;
    /// `YEAR`.
    pub const YEAR: u8 = 13;
    /// `NEWDATE`.
    pub const NEWDATE: u8 = 14;
    /// `VARCHAR`.
    pub const VARCHAR: u8 = 15;
    /// `BIT`.
    pub const BIT: u8 = 16;
    /// `VECTOR` (MySQL 9.x).
    pub const VECTOR: u8 = 242;
    /// `JSON` (MySQL).
    pub const JSON: u8 = 245;
    /// `NEWDECIMAL`.
    pub const NEWDECIMAL: u8 = 246;
    /// `ENUM`.
    pub const ENUM: u8 = 247;
    /// `SET`.
    pub const SET: u8 = 248;
    /// `TINY_BLOB`.
    pub const TINY_BLOB: u8 = 249;
    /// `MEDIUM_BLOB`.
    pub const MEDIUM_BLOB: u8 = 250;
    /// `LONG_BLOB`.
    pub const LONG_BLOB: u8 = 251;
    /// `BLOB`.
    pub const BLOB: u8 = 252;
    /// `VAR_STRING`.
    pub const VAR_STRING: u8 = 253;
    /// `STRING`.
    pub const STRING: u8 = 254;
    /// `GEOMETRY`.
    pub const GEOMETRY: u8 = 255;
}

/// The command bytes that the client sends (8e.17).
pub mod com {
    /// `COM_QUIT`.
    pub const QUIT: u8 = 0x01;
    /// `COM_QUERY`. Only `fixed.rs` builds it.
    pub const QUERY: u8 = 0x03;
    /// `COM_STMT_PREPARE`.
    pub const STMT_PREPARE: u8 = 0x16;
    /// `COM_STMT_EXECUTE`.
    pub const STMT_EXECUTE: u8 = 0x17;
    /// `COM_STMT_CLOSE`.
    pub const STMT_CLOSE: u8 = 0x19;
    /// `COM_RESET_CONNECTION`.
    pub const RESET_CONNECTION: u8 = 0x1f;
}

/// The closed list of the command bytes that the encoder sends (8e.17). A policy check reads it.
pub const COMMANDS: [u8; 6] =
    [com::QUIT, com::QUERY, com::STMT_PREPARE, com::STMT_EXECUTE, com::STMT_CLOSE, com::RESET_CONNECTION];

/// The collation id that the client announces: `utf8mb4_general_ci` (8e.4).
pub const COLLATION_UTF8MB4_GENERAL_CI: u8 = 45;

/// The character set id of a binary string (7.67).
pub const CHARSET_BINARY: u16 = 63;

/// A reader over a byte slice.
#[derive(Debug)]
pub struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    /// Makes a reader.
    pub fn new(buf: &'a [u8]) -> Reader<'a> {
        Reader { buf }
    }

    /// Gives the number of bytes left.
    pub fn remaining(&self) -> usize {
        self.buf.len()
    }

    /// Takes all the bytes left.
    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.buf)
    }

    /// Gives the next byte without a move.
    pub fn peek(&self) -> Option<u8> {
        self.buf.first().copied()
    }

    /// Takes `n` bytes.
    pub fn take(&mut self, n: usize, what: &'static str) -> R<&'a [u8]> {
        if self.buf.len() < n {
            return Err(WireError::Short(what));
        }
        let (a, b) = self.buf.split_at(n);
        self.buf = b;
        Ok(a)
    }

    /// Takes one byte.
    pub fn u8(&mut self, what: &'static str) -> R<u8> {
        Ok(self.take(1, what)?[0])
    }

    /// Takes a little endian `u16`.
    pub fn u16(&mut self, what: &'static str) -> R<u16> {
        let b = self.take(2, what)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// Takes a little endian 3-byte integer.
    pub fn u24(&mut self, what: &'static str) -> R<u32> {
        let b = self.take(3, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], 0]))
    }

    /// Takes a little endian `u32`.
    pub fn u32(&mut self, what: &'static str) -> R<u32> {
        let b = self.take(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Takes a little endian `u64`.
    pub fn u64(&mut self, what: &'static str) -> R<u64> {
        let b = self.take(8, what)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }

    /// Takes a text that ends with a NUL byte. The NUL byte is not part of the text.
    pub fn nul_str(&mut self, what: &'static str) -> R<&'a [u8]> {
        let pos = self.buf.iter().position(|&b| b == 0).ok_or(WireError::Short(what))?;
        let s = &self.buf[..pos];
        self.buf = &self.buf[pos + 1..];
        Ok(s)
    }

    /// Takes a length-encoded integer. The bytes 0xFB (NULL) and 0xFF (ERR) are errors here.
    pub fn lenenc_int(&mut self, what: &'static str) -> R<u64> {
        match self.u8(what)? {
            n @ 0..=0xFA => Ok(u64::from(n)),
            0xFC => Ok(u64::from(self.u16(what)?)),
            0xFD => Ok(u64::from(self.u24(what)?)),
            0xFE => self.u64(what),
            _ => Err(WireError::Bad("length-encoded integer starts with 0xFB or 0xFF")),
        }
    }

    /// Takes a length-encoded byte string. The length MUST fit in the bytes left.
    pub fn lenenc_bytes(&mut self, what: &'static str) -> R<&'a [u8]> {
        let n = self.lenenc_int(what)?;
        let n = usize::try_from(n).map_err(|_| WireError::Short(what))?;
        self.take(n, what)
    }

    /// Takes a length-encoded byte string of a text row, where the byte 0xFB means NULL.
    pub fn lenenc_opt_bytes(&mut self, what: &'static str) -> R<Option<&'a [u8]>> {
        if self.buf.first() == Some(&0xFB) {
            self.buf = &self.buf[1..];
            return Ok(None);
        }
        self.lenenc_bytes(what).map(Some)
    }
}

/// Appends a length-encoded integer.
pub fn put_lenenc(out: &mut Vec<u8>, n: u64) {
    match n {
        0..=0xFA => out.push(n as u8),
        0xFB..=0xFFFF => {
            out.push(0xFC);
            out.extend_from_slice(&(n as u16).to_le_bytes());
        }
        0x1_0000..=0xFF_FFFF => {
            out.push(0xFD);
            out.extend_from_slice(&(n as u32).to_le_bytes()[..3]);
        }
        _ => {
            out.push(0xFE);
            out.extend_from_slice(&n.to_le_bytes());
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Packets.

/// Checks the headers of the packets of one message and joins the parts under a cap (8e.4, 8e.7).
///
/// The caller reads the 4 bytes of a header, calls [`Assembler::header`], and reads the body that it
/// names. The check of the cap happens BEFORE the caller reads the body.
#[derive(Debug)]
pub struct Assembler {
    cap: usize,
    seq: u8,
    total: usize,
}

impl Assembler {
    /// Makes an assembler. `seq` is the sequence id that the next packet MUST carry.
    pub fn new(cap: usize, seq: u8) -> Assembler {
        Assembler { cap, seq, total: 0 }
    }

    /// Gives the sequence id that the next packet MUST carry.
    pub fn seq(&self) -> u8 {
        self.seq
    }

    /// Checks one header and gives the length of the body to read.
    ///
    /// # Errors
    ///
    /// The sequence id is not the next one, or the payload with this part is above the cap.
    pub fn header(&mut self, h: [u8; 4]) -> R<usize> {
        let len = u32::from_le_bytes([h[0], h[1], h[2], 0]) as usize;
        if h[3] != self.seq {
            return Err(WireError::Sequence { expected: self.seq, got: h[3] });
        }
        let seen = self.total.saturating_add(len);
        if seen > self.cap {
            return Err(WireError::TooLarge { cap: self.cap, seen });
        }
        self.seq = self.seq.wrapping_add(1);
        self.total = seen;
        Ok(len)
    }

    /// Tells if another part follows a body of `len` bytes.
    pub fn more(len: usize) -> bool {
        len == MAX_PART
    }
}

/// Appends the packets of one payload, with the 16 MiB split. `seq` advances for each packet.
pub fn put_packets(out: &mut Vec<u8>, seq: &mut u8, payload: &[u8]) {
    let mut last_full = false;
    for c in payload.chunks(MAX_PART) {
        put_header(out, seq, c.len());
        out.extend_from_slice(c);
        last_full = c.len() == MAX_PART;
    }
    if payload.is_empty() || last_full {
        put_header(out, seq, 0);
    }
}

fn put_header(out: &mut Vec<u8>, seq: &mut u8, len: usize) {
    out.extend_from_slice(&(len as u32).to_le_bytes()[..3]);
    out.push(*seq);
    *seq = seq.wrapping_add(1);
}

// ---------------------------------------------------------------------------------------------------------
// OK, ERR and the end of a result set.

/// An error of the server: an ERR packet.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerError {
    /// The error number of MySQL. Hune maps an error by this number (8e.9).
    pub code: u16,
    /// The SQLSTATE of five characters, or empty.
    pub state: String,
    /// The message of the server. It can hold a value of the data: Hune never logs it.
    pub message: String,
}

impl fmt::Debug for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The message can hold a value of the data or a line of a grant: the Debug text hides it.
        f.debug_struct("ServerError").field("code", &self.code).field("state", &self.state).finish_non_exhaustive()
    }
}

/// Parses an ERR packet. The header byte 0xFF is part of the packet.
pub fn parse_err(p: &[u8]) -> R<ServerError> {
    let mut r = Reader::new(p);
    if r.u8("err header")? != 0xFF {
        return Err(WireError::Bad("not an ERR packet"));
    }
    let code = r.u16("err code")?;
    let mut state = String::new();
    if r.peek() == Some(b'#') {
        r.u8("err marker")?;
        state = String::from_utf8_lossy(r.take(5, "err sqlstate")?).into_owned();
    }
    Ok(ServerError { code, state, message: String::from_utf8_lossy(r.rest()).into_owned() })
}

/// The fields of an OK packet, or of the OK packet that ends a result set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OkPacket {
    /// The number of rows that a write changed.
    pub affected_rows: u64,
    /// The last generated id.
    pub last_insert_id: u64,
    /// The status flags of the server.
    pub status: u16,
    /// The number of warnings.
    pub warnings: u16,
}

/// Parses an OK packet. The header byte is 0x00, or 0xFE at the end of a result set.
pub fn parse_ok(p: &[u8]) -> R<OkPacket> {
    let mut r = Reader::new(p);
    match r.u8("ok header")? {
        0x00 | 0xFE => {}
        _ => return Err(WireError::Bad("not an OK packet")),
    }
    let affected_rows = r.lenenc_int("ok affected rows")?;
    let last_insert_id = r.lenenc_int("ok last insert id")?;
    let status = r.u16("ok status")?;
    let warnings = r.u16("ok warnings")?;
    Ok(OkPacket { affected_rows, last_insert_id, status, warnings })
}

/// Tells if a packet of a result set is the end marker: header 0xFE and a payload below 16 MiB - 1.
pub fn is_end_marker(p: &[u8]) -> bool {
    p.first() == Some(&0xFE) && p.len() < MAX_PART
}

/// Parses the end marker of a result set. With `CLIENT_DEPRECATE_EOF` it is an OK packet with the header 0xFE.
pub fn parse_end(p: &[u8]) -> R<OkPacket> {
    if p.first() != Some(&0xFE) {
        return Err(WireError::Bad("not the end of a result set"));
    }
    parse_ok(p)
}

// ---------------------------------------------------------------------------------------------------------
// The handshake.

/// The initial handshake packet, protocol version 10 (8e.4).
#[derive(Clone, PartialEq, Eq)]
pub struct Handshake {
    /// The version text of the server. It decides the product (8e.4).
    pub server_version: String,
    /// The connection id. `KILL QUERY` uses it (8e.8).
    pub connection_id: u32,
    /// The 20 bytes of the scramble, without the final NUL.
    pub scramble: Vec<u8>,
    /// The capability flags that the server offers.
    pub caps: u32,
    /// The name of the default plugin of the server.
    pub plugin: String,
}

impl fmt::Debug for Handshake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handshake")
            .field("server_version", &self.server_version)
            .field("connection_id", &self.connection_id)
            .field("caps", &format_args!("{:#010x}", self.caps))
            .field("plugin", &self.plugin)
            .finish_non_exhaustive()
    }
}

/// The first packet of a connection: a handshake or an ERR packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Initial {
    /// The handshake of protocol version 10.
    Hello(Handshake),
    /// The server refused the connection.
    Err(ServerError),
}

/// Parses the first packet of the server.
///
/// # Errors
///
/// The protocol version is not 10, a field is short, or the scramble does not have 20 bytes.
pub fn parse_initial(p: &[u8]) -> R<Initial> {
    let mut r = Reader::new(p);
    match r.u8("protocol version")? {
        10 => {}
        0xFF => return parse_err(p).map(Initial::Err),
        v => return Err(WireError::Version(v)),
    }
    let server_version = String::from_utf8_lossy(r.nul_str("server version")?).into_owned();
    let connection_id = r.u32("connection id")?;
    let mut scramble = r.take(8, "scramble part 1")?.to_vec();
    r.u8("filler")?;
    let low = u32::from(r.u16("capabilities low")?);
    r.u8("charset")?;
    r.u16("status")?;
    let high = u32::from(r.u16("capabilities high")?);
    let caps = low | high << 16;
    let auth_len = usize::from(r.u8("auth data length")?);
    r.take(10, "reserved")?;
    if caps & cap::SECURE_CONNECTION == 0 || caps & cap::PLUGIN_AUTH == 0 {
        return Err(WireError::Bad("the server lacks SECURE_CONNECTION or PLUGIN_AUTH"));
    }
    let part2 = r.take(auth_len.saturating_sub(8).max(13), "scramble part 2")?;
    scramble.extend_from_slice(&part2[..part2.len() - 1]);
    if scramble.len() != 20 {
        return Err(WireError::Bad("the scramble does not have 20 bytes"));
    }
    // Some servers send the plugin name with no final NUL byte.
    let plugin = match r.nul_str("plugin name") {
        Ok(s) => s.to_vec(),
        Err(_) => r.rest().to_vec(),
    };
    Ok(Initial::Hello(Handshake {
        server_version,
        connection_id,
        scramble,
        caps,
        plugin: String::from_utf8_lossy(&plugin).into_owned(),
    }))
}

/// Builds the 32-byte `SSLRequest` payload (8e.4).
pub fn ssl_request(caps: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    out.extend_from_slice(&caps.to_le_bytes());
    out.extend_from_slice(&(1u32 << 24).to_le_bytes());
    out.push(COLLATION_UTF8MB4_GENERAL_CI);
    out.extend_from_slice(&[0u8; 23]);
    out
}

/// The fields of the `HandshakeResponse41` packet.
#[derive(Debug)]
pub struct Login<'a> {
    /// The capability flags. They MUST equal the flags of `SSLRequest`.
    pub caps: u32,
    /// The user name.
    pub user: &'a str,
    /// The answer of the plugin.
    pub auth: &'a [u8],
    /// The default database.
    pub database: &'a str,
    /// The name of the plugin of the answer.
    pub plugin: &'a str,
}

/// Builds the `HandshakeResponse41` payload (8e.4).
///
/// # Errors
///
/// A text field holds a NUL byte.
pub fn handshake_response(l: &Login<'_>) -> R<Vec<u8>> {
    if l.user.contains('\0') || l.plugin.contains('\0') || l.database.contains('\0') {
        return Err(WireError::Bad("NUL byte in a login field"));
    }
    let mut out = ssl_request(l.caps);
    out.extend_from_slice(l.user.as_bytes());
    out.push(0);
    put_lenenc(&mut out, l.auth.len() as u64);
    out.extend_from_slice(l.auth);
    out.extend_from_slice(l.database.as_bytes());
    out.push(0);
    out.extend_from_slice(l.plugin.as_bytes());
    out.push(0);
    Ok(out)
}

/// The reply of the server during the login.
#[derive(Debug, PartialEq, Eq)]
pub enum AuthReply<'a> {
    /// The login succeeded.
    Ok(OkPacket),
    /// The login failed.
    Err(ServerError),
    /// `AuthSwitchRequest`: the plugin name and the data (the new scramble, with its final NUL).
    Switch {
        /// The name of the plugin.
        plugin: &'a [u8],
        /// The data of the plugin.
        data: &'a [u8],
    },
    /// `AuthMoreData`. For `caching_sha2_password`, `[3]` is the fast path and `[4]` asks for the full path.
    More(&'a [u8]),
}

/// Parses one packet of the login phase.
pub fn parse_auth_reply(p: &[u8]) -> R<AuthReply<'_>> {
    match p.first() {
        Some(0x00) => parse_ok(p).map(AuthReply::Ok),
        Some(0xFF) => parse_err(p).map(AuthReply::Err),
        Some(0x01) => Ok(AuthReply::More(&p[1..])),
        Some(0xFE) if p.len() > 1 => {
            let mut r = Reader::new(&p[1..]);
            let plugin = r.nul_str("switch plugin name")?;
            Ok(AuthReply::Switch { plugin, data: r.rest() })
        }
        Some(0xFE) => Err(WireError::Bad("old authentication switch")),
        _ => Err(WireError::Bad("unknown login packet")),
    }
}

// ---------------------------------------------------------------------------------------------------------
// Commands.

/// Builds the payload of a command with a text argument: `COM_QUERY` or `COM_STMT_PREPARE`.
pub fn com_text(command: u8, text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    out.push(command);
    out.extend_from_slice(text.as_bytes());
    out
}

/// Builds the payload of `COM_STMT_EXECUTE` with no parameter and no cursor.
pub fn com_execute(stmt_id: u32) -> Vec<u8> {
    let mut out = vec![com::STMT_EXECUTE];
    out.extend_from_slice(&stmt_id.to_le_bytes());
    // The flags: CURSOR_TYPE_NO_CURSOR.
    out.push(0);
    // The iteration count.
    out.extend_from_slice(&1u32.to_le_bytes());
    out
}

/// Builds the payload of `COM_STMT_CLOSE`. The server sends no answer.
pub fn com_close(stmt_id: u32) -> Vec<u8> {
    let mut out = vec![com::STMT_CLOSE];
    out.extend_from_slice(&stmt_id.to_le_bytes());
    out
}

/// The answer to `COM_STMT_PREPARE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrepareOk {
    /// The id of the statement.
    pub stmt_id: u32,
    /// The number of columns of the result.
    pub columns: u16,
    /// The number of parameters.
    pub params: u16,
    /// The number of warnings.
    pub warnings: u16,
}

/// Parses the first packet of the answer to `COM_STMT_PREPARE`.
pub fn parse_prepare_ok(p: &[u8]) -> R<PrepareOk> {
    let mut r = Reader::new(p);
    if r.u8("prepare header")? != 0 {
        return Err(WireError::Bad("not a prepare OK"));
    }
    let stmt_id = r.u32("statement id")?;
    let columns = r.u16("column count")?;
    let params = r.u16("parameter count")?;
    r.u8("filler")?;
    let warnings = r.u16("warning count")?;
    Ok(PrepareOk { stmt_id, columns, params, warnings })
}

/// The first packet of the answer to `COM_QUERY` or `COM_STMT_EXECUTE`.
#[derive(Debug, PartialEq, Eq)]
pub enum Head {
    /// An OK packet: the statement gives no result set.
    Ok(OkPacket),
    /// An ERR packet.
    Err(ServerError),
    /// The server asks for a local file. The client never sets the flag, so this is a protocol fault (8e.17).
    LocalInfile,
    /// A result set with this many columns.
    ResultSet(u16),
}

/// Parses the first packet of the answer to a command.
pub fn parse_head(p: &[u8]) -> R<Head> {
    match p.first() {
        Some(0x00) => parse_ok(p).map(Head::Ok),
        Some(0xFF) => parse_err(p).map(Head::Err),
        Some(0xFB) => Ok(Head::LocalInfile),
        Some(_) => {
            let mut r = Reader::new(p);
            let n = r.lenenc_int("column count")?;
            if r.remaining() != 0 || n == 0 || n > MAX_COLUMNS {
                return Err(WireError::Bad("column count"));
            }
            Ok(Head::ResultSet(n as u16))
        }
        None => Err(WireError::Short("answer head")),
    }
}

// ---------------------------------------------------------------------------------------------------------
// Columns and rows.

/// One column definition (`Protocol::ColumnDefinition41`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// The name of the column.
    pub name: String,
    /// The character set id. The id 63 is `binary`.
    pub charset: u16,
    /// The length of the column. For `BIT` it is the number of bits.
    pub length: u32,
    /// The type code.
    pub type_code: u8,
    /// The flags.
    pub flags: u16,
    /// The number of decimals.
    pub decimals: u8,
}

impl Column {
    /// Tells if the column is unsigned.
    pub fn is_unsigned(&self) -> bool {
        self.flags & colflag::UNSIGNED != 0
    }

    /// Tells if the column holds a binary string and not text, by the character set 63 (7.67).
    pub fn is_binary(&self) -> bool {
        self.charset == CHARSET_BINARY
    }
}

/// Parses a column definition.
pub fn parse_column(p: &[u8]) -> R<Column> {
    let mut r = Reader::new(p);
    r.lenenc_bytes("catalog")?;
    r.lenenc_bytes("schema")?;
    r.lenenc_bytes("table")?;
    r.lenenc_bytes("org table")?;
    let name = String::from_utf8_lossy(r.lenenc_bytes("name")?).into_owned();
    r.lenenc_bytes("org name")?;
    if r.lenenc_int("fixed length")? < 12 {
        return Err(WireError::Bad("column fixed block"));
    }
    let charset = r.u16("charset")?;
    let length = r.u32("column length")?;
    let type_code = r.u8("type")?;
    let flags = r.u16("flags")?;
    let decimals = r.u8("decimals")?;
    Ok(Column { name, charset, length, type_code, flags, decimals })
}

/// The date of a `DATE`, `DATETIME` or `TIMESTAMP` value. A zero date has zero fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    /// The year, 0 to 9999.
    pub year: u16,
    /// The month, 0 to 12.
    pub month: u8,
    /// The day, 0 to 31.
    pub day: u8,
    /// The hour.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
    /// The microsecond.
    pub micro: u32,
}

/// The value of a `TIME` column. The hours above 23 are in `days`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    /// True for a negative value.
    pub negative: bool,
    /// The days. One day is 24 hours.
    pub days: u32,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
    /// The microsecond.
    pub micro: u32,
}

/// One value of a binary row. A string borrows from the packet.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    /// A NULL.
    Null,
    /// A signed integer.
    Int(i64),
    /// An unsigned integer.
    UInt(u64),
    /// A `FLOAT`.
    Float(f32),
    /// A `DOUBLE`.
    Double(f64),
    /// `DECIMAL` as text, strings, `BIT`, `JSON`, `ENUM`, `SET`, `GEOMETRY` and `VECTOR`, as raw bytes.
    Bytes(&'a [u8]),
    /// A `DATE`.
    Date(DateTime),
    /// A `DATETIME` or a `TIMESTAMP`.
    DateTime(DateTime),
    /// A `TIME`.
    Time(Time),
    /// A `YEAR`.
    Year(u16),
}

/// Parses one text row: one length-encoded string, or NULL, for each column.
///
/// # Errors
///
/// A value is short, or bytes follow the last value.
pub fn parse_text_row(p: &[u8], columns: usize) -> R<Vec<Option<&[u8]>>> {
    let mut r = Reader::new(p);
    let mut row = Vec::with_capacity(columns.min(p.len()));
    for _ in 0..columns {
        row.push(r.lenenc_opt_bytes("text value")?);
    }
    if r.remaining() != 0 {
        return Err(WireError::Bad("bytes after the last value of a text row"));
    }
    Ok(row)
}

/// Parses one binary row: the header 0x00, the NULL bitmap (offset 2), then each value that is not NULL.
///
/// The bitmap has `(n + 7 + 2) / 8` bytes. This holds on MySQL and on MariaDB (measure M3).
///
/// # Errors
///
/// The row is short, a value does not fit its type, a type is unknown, or bytes follow the last value.
pub fn parse_binary_row<'a>(p: &'a [u8], columns: &[Column]) -> R<Vec<Value<'a>>> {
    let mut r = Reader::new(p);
    if r.u8("binary row header")? != 0 {
        return Err(WireError::Bad("binary row header is not 0"));
    }
    let bitmap = r.take((columns.len() + 9) / 8, "null bitmap")?;
    let mut row = Vec::with_capacity(columns.len());
    for (i, c) in columns.iter().enumerate() {
        let bit = i + 2;
        if bitmap[bit / 8] & (1 << (bit % 8)) != 0 {
            row.push(Value::Null);
        } else {
            row.push(binary_value(&mut r, c)?);
        }
    }
    if r.remaining() != 0 {
        return Err(WireError::Bad("bytes after the last value of a binary row"));
    }
    Ok(row)
}

fn binary_value<'a>(r: &mut Reader<'a>, c: &Column) -> R<Value<'a>> {
    let uns = c.is_unsigned();
    Ok(match c.type_code {
        ty::TINY => {
            let b = r.u8("tiny")?;
            if uns { Value::UInt(u64::from(b)) } else { Value::Int(i64::from(b as i8)) }
        }
        ty::SHORT => {
            let v = r.u16("short")?;
            if uns { Value::UInt(u64::from(v)) } else { Value::Int(i64::from(v as i16)) }
        }
        ty::YEAR => Value::Year(r.u16("year")?),
        ty::LONG | ty::INT24 => {
            let v = r.u32("long")?;
            if uns { Value::UInt(u64::from(v)) } else { Value::Int(i64::from(v as i32)) }
        }
        ty::LONGLONG => {
            let v = r.u64("longlong")?;
            if uns { Value::UInt(v) } else { Value::Int(v as i64) }
        }
        ty::FLOAT => Value::Float(f32::from_le_bytes(array(r.take(4, "float")?, "float")?)),
        ty::DOUBLE => Value::Double(f64::from_le_bytes(array(r.take(8, "double")?, "double")?)),
        ty::DATE => Value::Date(binary_datetime(r)?),
        ty::DATETIME | ty::TIMESTAMP => Value::DateTime(binary_datetime(r)?),
        ty::TIME => Value::Time(binary_time(r)?),
        ty::DECIMAL
        | ty::NEWDECIMAL
        | ty::VARCHAR
        | ty::VAR_STRING
        | ty::STRING
        | ty::ENUM
        | ty::SET
        | ty::TINY_BLOB
        | ty::MEDIUM_BLOB
        | ty::LONG_BLOB
        | ty::BLOB
        | ty::BIT
        | ty::JSON
        | ty::GEOMETRY
        | ty::VECTOR => Value::Bytes(r.lenenc_bytes("string value")?),
        ty::NULL => Value::Null,
        t => return Err(WireError::UnknownType(t)),
    })
}

fn array<const N: usize>(b: &[u8], what: &'static str) -> R<[u8; N]> {
    b.try_into().map_err(|_| WireError::Short(what))
}

fn binary_datetime(r: &mut Reader<'_>) -> R<DateTime> {
    let len = r.u8("date length")?;
    let mut d = DateTime { year: 0, month: 0, day: 0, hour: 0, minute: 0, second: 0, micro: 0 };
    if !matches!(len, 0 | 4 | 7 | 11) {
        return Err(WireError::Bad("date length is not 0, 4, 7 or 11"));
    }
    if len >= 4 {
        d.year = r.u16("year")?;
        d.month = r.u8("month")?;
        d.day = r.u8("day")?;
    }
    if len >= 7 {
        d.hour = r.u8("hour")?;
        d.minute = r.u8("minute")?;
        d.second = r.u8("second")?;
    }
    if len == 11 {
        d.micro = r.u32("microsecond")?;
    }
    if d.year > 9999 || d.month > 12 || d.day > 31 || d.hour > 23 || d.minute > 59 || d.second > 59 || d.micro > 999_999
    {
        return Err(WireError::Bad("date field out of range"));
    }
    Ok(d)
}

fn binary_time(r: &mut Reader<'_>) -> R<Time> {
    let len = r.u8("time length")?;
    let mut t = Time { negative: false, days: 0, hour: 0, minute: 0, second: 0, micro: 0 };
    if !matches!(len, 0 | 8 | 12) {
        return Err(WireError::Bad("time length is not 0, 8 or 12"));
    }
    if len >= 8 {
        t.negative = r.u8("time sign")? != 0;
        t.days = r.u32("time days")?;
        t.hour = r.u8("time hour")?;
        t.minute = r.u8("time minute")?;
        t.second = r.u8("time second")?;
    }
    if len == 12 {
        t.micro = r.u32("time microsecond")?;
    }
    // MySQL gives at most 34 days and 22 hours: 838:59:59.
    if t.days > 34 || t.hour > 23 || t.minute > 59 || t.second > 59 || t.micro > 999_999 {
        return Err(WireError::Bad("time field out of range"));
    }
    Ok(t)
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;

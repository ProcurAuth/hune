// SPDX-License-Identifier: MIT OR Apache-2.0
//! The RESP2 codec of the Redis source (8f.2, 8f.7, 8f.8). It is the only file that writes the bytes of a
//! command.
//!
//! # Encoder
//!
//! [`encode_pipeline`] writes each command as an array of bulk strings with exact lengths. It never writes an
//! inline command. A key, a field or a pattern is one bulk string, whatever bytes it holds: a CR LF, a `*`, a
//! `$` or a NUL byte stays inside its bulk. The name of the command comes from `COMMAND_NAMES`.
//!
//! # Decoder
//!
//! [`ReplyReader`] reads one reply at a time from a buffered stream. It keeps no copy of a large reply: the
//! bytes of a bulk string go from the stream into the final buffer. The caps are the ones of 8f.7:
//!
//! - A line of `+`, `-` or `:` has 4,096 bytes at most.
//! - An array has 4 levels at most. The reader keeps its levels on a stack of its own, not on the call stack.
//! - A length or a count is a decimal integer with no sign other than `-1` and no zero before another digit.
//! - A byte of a type of RESP3 (`_ # , ( ! = % | ~ >`) is a fault.
//! - The reader reserves 1,024 items at most for an array, whatever its count says. It grows the array item
//!   by item.
//! - A reply has a byte cap, the replies of one pipeline have a cap for their sum, and a bulk string has a value
//!   cap. The reader counts each item at its bytes on the wire plus `REPLY_ITEM_BYTES` (48): a decoded item takes
//!   about this memory. It checks the length of a bulk string BEFORE it reads the bytes, and a fault leaves the
//!   rest of the reply unread: the caller closes the connection.
//! - The reader reserves the exact length of a bulk string one time, after the check of the caps. The bytes go
//!   from the stream into it with no other copy.
//! - An error reply keeps only its prefix (`^[A-Z][A-Z_]{0,31}$`). The reader drops the message at once.
//! - The reader gives the runtime a turn after each 4,096 items (8f.8).

use std::borrow::Cow;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use bytes::Bytes;
use hune_core::redis::limits::MAX_SLOWLOG_COUNT;
use hune_core::redis::limits::{
    MAX_FIELDS, MAX_PIPELINE, MAX_RESP_DEPTH, MAX_RESP_LINE_BYTES, MAX_RESP_RESERVE, REPLY_ITEM_BYTES,
};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};

use crate::redis::command::RedisCommand;
use crate::redis::iface::{RedisError, Reply, ReplyCaps};

/// The size of the read buffer of a connection.
const READ_BUF: usize = 16 * 1024;
/// The fewest bytes of one item on the wire: `+\r\n`.
const MIN_ITEM_WIRE_BYTES: usize = 3;
/// The count of items between two turns of the runtime (8f.8).
const YIELD_EVERY: u32 = 4_096;
/// The keywords of the arguments. They are not command names.
const KW_MATCH: &[u8] = b"MATCH";
const KW_COUNT: &[u8] = b"COUNT";
const KW_TYPE: &[u8] = b"TYPE";
const KW_REV: &[u8] = b"REV";
const KW_WITHSCORES: &[u8] = b"WITHSCORES";

fn encode_fault(detail: &'static str) -> RedisError {
    RedisError::decode(detail)
}

fn number(value: impl std::fmt::Display) -> Cow<'static, [u8]> {
    Cow::Owned(value.to_string().into_bytes())
}

/// The key of a command that reads the value of its key: GETRANGE, HMGET, HSCAN, SSCAN, LRANGE and ZRANGE.
fn value_key(command: &RedisCommand) -> Option<&hune_core::redis::Key> {
    match command {
        RedisCommand::GetRange { key, .. }
        | RedisCommand::HmGet { key, .. }
        | RedisCommand::HScan { key, .. }
        | RedisCommand::SScan { key, .. }
        | RedisCommand::LRange { key, .. }
        | RedisCommand::ZRange { key, .. } => Some(key),
        _ => None,
    }
}

/// Builds the arguments of a command: the words of its name, then its arguments.
fn arguments(command: &RedisCommand) -> Result<Vec<Cow<'_, [u8]>>, RedisError> {
    // A redacted key never gets a command that reads its value (7.83). The plan never makes one: this is a
    // second guard.
    if value_key(command).is_some_and(hune_core::redis::Key::is_redacted) {
        return Err(encode_fault("A command reads the value of a redacted key."));
    }
    let mut args: Vec<Cow<'_, [u8]>> = command.name().split(' ').map(|w| Cow::Borrowed(w.as_bytes())).collect();
    match command {
        RedisCommand::Auth { user, password } => {
            args.push(Cow::Borrowed(user.as_bytes()));
            args.push(Cow::Borrowed(password.expose()));
        }
        RedisCommand::Info { section } => args.push(Cow::Borrowed(section.as_str().as_bytes())),
        RedisCommand::DbSize => {}
        RedisCommand::SlowlogGet { count } => {
            if *count == 0 || *count > MAX_SLOWLOG_COUNT {
                return Err(encode_fault("The count of the slow log is outside 1 to 128."));
            }
            args.push(number(count));
        }
        RedisCommand::Scan { cursor, pattern, count, key_type } => {
            if *count == 0 {
                return Err(encode_fault("The COUNT of a walk is 0."));
            }
            args.push(number(cursor));
            args.push(Cow::Borrowed(KW_MATCH));
            args.push(Cow::Borrowed(pattern.as_str().as_bytes()));
            args.push(Cow::Borrowed(KW_COUNT));
            args.push(number(count));
            if let Some(t) = key_type {
                args.push(Cow::Borrowed(KW_TYPE));
                args.push(Cow::Borrowed(t.as_str().as_bytes()));
            }
        }
        RedisCommand::Type { key } | RedisCommand::Pttl { key } => args.push(Cow::Borrowed(key.as_bytes())),
        RedisCommand::GetRange { key, end } => {
            args.push(Cow::Borrowed(key.as_bytes()));
            args.push(number(0));
            args.push(number(end));
        }
        RedisCommand::HmGet { key, fields } => {
            if fields.is_empty() || fields.len() > MAX_FIELDS {
                return Err(encode_fault("The count of fields of a hash read is outside 1 to 64."));
            }
            args.push(Cow::Borrowed(key.as_bytes()));
            args.extend(fields.iter().map(|f| Cow::Borrowed(f.as_ref())));
        }
        RedisCommand::HScan { key, cursor, count } | RedisCommand::SScan { key, cursor, count } => {
            if *count == 0 {
                return Err(encode_fault("The COUNT of a walk is 0."));
            }
            args.push(Cow::Borrowed(key.as_bytes()));
            args.push(number(cursor));
            args.push(Cow::Borrowed(KW_COUNT));
            args.push(number(count));
        }
        RedisCommand::LRange { key, start, stop } => {
            args.push(Cow::Borrowed(key.as_bytes()));
            args.push(number(start));
            args.push(number(stop));
        }
        RedisCommand::ZRange { key, stop, rev } => {
            args.push(Cow::Borrowed(key.as_bytes()));
            args.push(number(0));
            args.push(number(stop));
            if *rev {
                args.push(Cow::Borrowed(KW_REV));
            }
            args.push(Cow::Borrowed(KW_WITHSCORES));
        }
        RedisCommand::AclGetUser { user } => args.push(Cow::Borrowed(user.as_bytes())),
    }
    Ok(args)
}

/// Writes one command: `*<n>\r\n` and then each argument as `$<len>\r\n<bytes>\r\n`.
///
/// # Errors
///
/// A `Decode` error when an argument breaks the closed form of the command, for example `HMGET` with no field.
pub fn encode_command(command: &RedisCommand, out: &mut Vec<u8>) -> Result<(), RedisError> {
    let args = arguments(command)?;
    out.extend_from_slice(format!("*{}\r\n", args.len()).as_bytes());
    for arg in &args {
        out.extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    Ok(())
}

/// Writes a pipeline of 1 to `MAX_PIPELINE` commands as one block of bytes.
///
/// # Errors
///
/// A `Decode` error for 0 commands, for more than `MAX_PIPELINE`, or for a command that [`encode_command`]
/// refuses.
pub fn encode_pipeline(commands: &[RedisCommand]) -> Result<Vec<u8>, RedisError> {
    if commands.is_empty() || commands.len() > MAX_PIPELINE {
        return Err(encode_fault("A pipeline has 0 commands or more than 64."));
    }
    let mut out = Vec::with_capacity(64 * commands.len());
    for c in commands {
        encode_command(c, &mut out)?;
    }
    Ok(out)
}

fn network(detail: &'static str) -> RedisError {
    RedisError::network(detail)
}

fn decode(detail: &'static str) -> RedisError {
    RedisError::decode(detail)
}

/// Reads a length or a count: `-1`, or a decimal integer with no sign and no zero before another digit.
fn parse_length(line: &[u8]) -> Result<i64, RedisError> {
    if line == b"-1" {
        return Ok(-1);
    }
    let digits_ok = !line.is_empty() && line.iter().all(u8::is_ascii_digit) && (line[0] != b'0' || line.len() == 1);
    // At most 18 digits fit in an i64 for sure. A longer text is above 10^18 and is a fault anyway.
    if !digits_ok || line.len() > 18 {
        return Err(decode("A length or a count of a reply is not valid."));
    }
    Ok(line.iter().fold(0i64, |acc, d| acc * 10 + i64::from(d - b'0')))
}

/// Reads the value of an integer reply: an optional `-`, and then a decimal number with no zero before another digit.
fn parse_integer(line: &[u8]) -> Result<i64, RedisError> {
    let (negative, digits) = match line.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, line),
    };
    let ok = !digits.is_empty() && digits.iter().all(u8::is_ascii_digit) && (digits[0] != b'0' || digits.len() == 1);
    if !ok || (negative && digits == b"0") || digits.len() > 19 {
        return Err(decode("An integer of a reply is not valid."));
    }
    let mut acc: i128 = 0;
    for d in digits {
        acc = acc * 10 + i128::from(d - b'0');
    }
    let value = if negative { -acc } else { acc };
    i64::try_from(value).map_err(|_| decode("An integer of a reply is not valid."))
}

/// The prefix of an error line: the text before the first space, when it matches `^[A-Z][A-Z_]{0,31}$`.
fn error_prefix(line: &[u8]) -> Option<String> {
    let end = line.iter().position(|b| *b == b' ').unwrap_or(line.len());
    let word = &line[..end];
    let valid = !word.is_empty()
        && word.len() <= 32
        && word[0].is_ascii_uppercase()
        && word.iter().all(|b| b.is_ascii_uppercase() || *b == b'_');
    valid.then(|| String::from_utf8_lossy(word).into_owned())
}

/// One level of an array that the reader fills.
struct Level {
    items: Vec<Reply>,
    remaining: usize,
}

/// The incremental reader of replies over a buffered stream. A connection owns one reader.
pub struct ReplyReader {
    buf: Vec<u8>,
    pos: usize,
    end: usize,
    /// The count of the reply: its bytes on the wire and `REPLY_ITEM_BYTES` for each item, for the cap of a reply.
    consumed: usize,
    /// The same count for each reply since [`ReplyReader::begin_run`], for the cap of a pipeline.
    run: usize,
    since_turn: u32,
    line: Vec<u8>,
}

impl Default for ReplyReader {
    fn default() -> Self {
        ReplyReader::new()
    }
}

impl ReplyReader {
    /// Makes a reader with an empty buffer.
    pub fn new() -> ReplyReader {
        ReplyReader { buf: vec![0; READ_BUF], pos: 0, end: 0, consumed: 0, run: 0, since_turn: 0, line: Vec::new() }
    }

    /// Starts the count of a new pipeline: the replies that come next share the cap `run_bytes` of their caps.
    pub fn begin_run(&mut self) {
        self.run = 0;
    }

    /// The bytes that the reader holds and has not used. After the last reply of a pipeline it MUST be 0:
    /// else the server sent more than Hune asked for.
    pub fn buffered(&self) -> usize {
        self.end - self.pos
    }

    /// Adds `bytes` to the count of the reply and of the pipeline, and checks both caps.
    fn charge(&mut self, bytes: usize, caps: &ReplyCaps) -> Result<(), RedisError> {
        self.consumed = self.consumed.saturating_add(bytes);
        self.run = self.run.saturating_add(bytes);
        if self.consumed > caps.reply_bytes() || self.run > caps.run_bytes() {
            Err(caps.reply_overflow())
        } else {
            Ok(())
        }
    }

    /// The count that the caps still hold, for the reply and for the pipeline.
    fn room(&self, caps: &ReplyCaps) -> usize {
        caps.reply_bytes().saturating_sub(self.consumed).min(caps.run_bytes().saturating_sub(self.run))
    }

    /// Reads more bytes into the empty buffer. The end of the stream is a fault of the link.
    async fn fill<R: AsyncRead + Unpin>(&mut self, io: &mut R) -> Result<(), RedisError> {
        debug_assert_eq!(self.pos, self.end);
        self.pos = 0;
        self.end = 0;
        let n = io.read(&mut self.buf).await.map_err(|_| network("The connection to the Redis server failed."))?;
        if n == 0 {
            return Err(network("The Redis server closed the connection."));
        }
        self.end = n;
        Ok(())
    }

    async fn byte<R: AsyncRead + Unpin>(&mut self, io: &mut R) -> Result<u8, RedisError> {
        if self.pos == self.end {
            self.fill(io).await?;
        }
        let b = self.buf[self.pos];
        self.pos += 1;
        Ok(b)
    }

    /// Reads the rest of a line, up to the CR LF, into `self.line`. The line has 4,096 bytes at most.
    async fn read_line<R: AsyncRead + Unpin>(&mut self, io: &mut R) -> Result<(), RedisError> {
        self.line.clear();
        loop {
            if self.pos == self.end {
                self.fill(io).await?;
            }
            let chunk = &self.buf[self.pos..self.end];
            match chunk.iter().position(|b| *b == b'\r' || *b == b'\n') {
                Some(i) => {
                    if chunk[i] == b'\n' {
                        return Err(decode("A line of a reply has a bare LF."));
                    }
                    self.line.extend_from_slice(&chunk[..i]);
                    self.pos += i + 1;
                    if self.line.len() > MAX_RESP_LINE_BYTES {
                        return Err(decode("A line of a reply is longer than 4,096 bytes."));
                    }
                    if self.byte(io).await? != b'\n' {
                        return Err(decode("A line of a reply has a CR with no LF."));
                    }
                    return Ok(());
                }
                None => {
                    self.line.extend_from_slice(chunk);
                    self.pos = self.end;
                    if self.line.len() > MAX_RESP_LINE_BYTES {
                        return Err(decode("A line of a reply is longer than 4,096 bytes."));
                    }
                }
            }
        }
    }

    /// Reads the body of a bulk string of `len` bytes, and its CR LF. The caller checked `len` against the caps.
    ///
    /// The body has one allocation of `len` bytes. Each read of the stream writes into the part that is still
    /// empty, so a stream that gives one byte at a time costs one byte for each read.
    async fn read_body<R: AsyncRead + Unpin>(&mut self, io: &mut R, len: usize) -> Result<Bytes, RedisError> {
        let mut out = vec![0u8; len];
        let take = len.min(self.end - self.pos);
        out[..take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
        self.pos += take;
        let mut filled = take;
        while filled < len {
            let n =
                io.read(&mut out[filled..]).await.map_err(|_| network("The connection to the Redis server failed."))?;
            if n == 0 {
                return Err(network("The Redis server closed the connection."));
            }
            filled += n;
        }
        if self.byte(io).await? != b'\r' || self.byte(io).await? != b'\n' {
            return Err(decode("A bulk string does not end with CR LF."));
        }
        Ok(Bytes::from(out))
    }

    /// Counts one item and gives the runtime a turn after each 4,096 items (8f.8).
    async fn tick(&mut self) {
        self.since_turn += 1;
        if self.since_turn >= YIELD_EVERY {
            self.since_turn = 0;
            tokio::task::yield_now().await;
        }
    }

    /// Reads one reply. The reader counts the bytes of this reply from 0, against `caps`.
    ///
    /// # Errors
    ///
    /// `Network` when the stream ends or fails. `Decode` for a fault of the format or a cap of a control
    /// reply. `Limit` for a cap of a query reply. After an error the reader and the stream are not in step:
    /// the caller closes the connection.
    pub async fn read_reply<R: AsyncRead + Unpin>(
        &mut self,
        io: &mut R,
        caps: &ReplyCaps,
    ) -> Result<Reply, RedisError> {
        self.consumed = 0;
        let mut stack: Vec<Level> = Vec::new();
        loop {
            let kind = self.byte(io).await?;
            let value = match kind {
                b'+' => {
                    self.read_line(io).await?;
                    self.charge(self.line.len() + 3 + REPLY_ITEM_BYTES, caps)?;
                    Reply::Simple(Bytes::copy_from_slice(&self.line))
                }
                b'-' => {
                    self.read_line(io).await?;
                    self.charge(self.line.len() + 3 + REPLY_ITEM_BYTES, caps)?;
                    let prefix = error_prefix(&self.line);
                    // The message is not kept.
                    self.line.clear();
                    Reply::Error(prefix)
                }
                b':' => {
                    self.read_line(io).await?;
                    self.charge(self.line.len() + 3 + REPLY_ITEM_BYTES, caps)?;
                    Reply::Integer(parse_integer(&self.line)?)
                }
                b'$' => {
                    self.read_line(io).await?;
                    self.charge(self.line.len() + 3 + REPLY_ITEM_BYTES, caps)?;
                    let len = parse_length(&self.line)?;
                    if len < 0 {
                        Reply::Null
                    } else {
                        let len = usize::try_from(len).map_err(|_| decode("A length of a reply is not valid."))?;
                        // The length is checked before the bytes are read.
                        if len > caps.value_bytes() {
                            return Err(caps.value_overflow());
                        }
                        self.charge(len.saturating_add(2), caps)?;
                        Reply::Bulk(self.read_body(io, len).await?)
                    }
                }
                b'*' => {
                    self.read_line(io).await?;
                    self.charge(self.line.len() + 3 + REPLY_ITEM_BYTES, caps)?;
                    let count = parse_length(&self.line)?;
                    if count < 0 {
                        Reply::Null
                    } else {
                        if stack.len() >= MAX_RESP_DEPTH {
                            return Err(decode("An array of a reply has more than 4 levels."));
                        }
                        let count = usize::try_from(count).map_err(|_| decode("A count of a reply is not valid."))?;
                        // Each item counts 3 bytes on the wire and `REPLY_ITEM_BYTES` at least: a count that the
                        // caps cannot hold is refused here, before any item.
                        if count > self.room(caps) / (MIN_ITEM_WIRE_BYTES + REPLY_ITEM_BYTES) {
                            return Err(caps.reply_overflow());
                        }
                        if count == 0 {
                            Reply::Array(Vec::new())
                        } else {
                            stack.push(Level {
                                items: Vec::with_capacity(count.min(MAX_RESP_RESERVE)),
                                remaining: count,
                            });
                            continue;
                        }
                    }
                }
                b'_' | b'#' | b',' | b'(' | b'!' | b'=' | b'%' | b'|' | b'~' | b'>' => {
                    return Err(decode("The Redis server sent a type of RESP3."));
                }
                _ => return Err(decode("A reply starts with a byte that is not a type of RESP2.")),
            };
            self.tick().await;
            // Put the value in its array. A full array is a value for the level above.
            let mut value = value;
            loop {
                let Some(level) = stack.last_mut() else { return Ok(value) };
                level.items.push(value);
                level.remaining -= 1;
                if level.remaining > 0 {
                    break;
                }
                value = match stack.pop() {
                    Some(done) => Reply::Array(done.items),
                    None => return Err(decode("The reader lost a level of an array.")),
                };
            }
        }
    }
}

/// The result of [`decode_chunked`].
#[derive(Debug)]
pub struct DecodeRun {
    /// The replies that the reader gave, in order.
    pub replies: Vec<Reply>,
    /// The error that stopped the run, or `None` when the bytes ended at the end of a reply.
    pub error: Option<RedisError>,
    /// The bytes of the input that the reader had not used when the run stopped.
    pub unused: usize,
}

/// A stream that gives at most `chunk` bytes in each read.
struct Chunked<'a> {
    data: &'a [u8],
    chunk: usize,
}

impl AsyncRead for Chunked<'_> {
    fn poll_read(mut self: Pin<&mut Self>, _cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let n = self.data.len().min(self.chunk).min(buf.remaining());
        buf.put_slice(&self.data[..n]);
        self.data = &self.data[n..];
        Poll::Ready(Ok(()))
    }
}

/// Decodes the replies of an in-memory input, with reads of at most `chunk` bytes (at least 1). The function
/// is the base of the unit tests and of the fuzz target (16.16): it needs no runtime. It stops at the first
/// error, or at the end of a reply that ends the input. The input is the replies of one pipeline: their sum has
/// the cap `run_bytes`.
pub fn decode_chunked(data: &[u8], chunk: usize, caps: &ReplyCaps) -> DecodeRun {
    let mut stream = Chunked { data, chunk: chunk.max(1) };
    let mut reader = ReplyReader::new();
    reader.begin_run();
    let mut replies = Vec::new();
    let mut error = None;
    while !(stream.data.is_empty() && reader.buffered() == 0) {
        let mut future = Box::pin(reader.read_reply(&mut stream, caps));
        let mut cx = Context::from_waker(Waker::noop());
        // The stream is always ready: only the turn of the runtime returns `Pending`, and it wakes at once.
        let result = loop {
            if let Poll::Ready(r) = future.as_mut().poll(&mut cx) {
                break r;
            }
        };
        drop(future);
        match result {
            Ok(r) => replies.push(r),
            Err(e) => {
                error = Some(e);
                break;
            }
        }
    }
    let unused = stream.data.len() + reader.buffered();
    DecodeRun { replies, error, unused }
}

#[cfg(test)]
mod tests;

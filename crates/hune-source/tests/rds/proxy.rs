// SPDX-License-Identifier: MIT OR Apache-2.0
//! The proxy of 16.9r: a TCP relay between a client and a Redis, Valkey or KeyDB server, on 127.0.0.1.
//!
//! It passes the bytes as they come. Next to the relay, it decodes the RESP requests of the client and keeps the name
//! and the key of each command, and it decodes the replies of the server to keep the size of each reply and of its
//! largest bulk string. It can delay the replies, close the connections and refuse the new ones. The proxy has no TLS:
//! a test that uses it connects to the port of the server with no TLS.
//!
//! The proxy keeps no password: the arguments of AUTH after the user never enter its records.
//!
//! Tests are not product code: they can read the clock and use the network.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hune_core::redis::KeyPattern;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// One command that a client sent.
#[derive(Debug, Clone)]
pub struct Command {
    /// The connection of the client, from 0.
    pub conn: usize,
    /// The name in upper case, with the subcommand of `SLOWLOG` and `ACL`: for example `SLOWLOG GET`. A request that
    /// is not an array of bulk strings has the name `<not an array of bulk strings>`.
    pub name: String,
    /// The key of the command, or the pattern of SCAN. `None` for a command with no key.
    pub key: Option<Vec<u8>>,
    /// The arguments after the name. For AUTH, only the user: the password never enters a record.
    pub args: Vec<Vec<u8>>,
}

impl Command {
    /// The key as a text, with each byte outside printable ASCII as `?`.
    pub fn key_text(&self) -> String {
        self.key.as_deref().map(shown).unwrap_or_default()
    }
}

/// One reply that the server sent.
#[derive(Debug, Clone, Copy)]
pub struct ReplyInfo {
    pub conn: usize,
    /// The bytes of the reply on the wire.
    pub bytes: u64,
    /// The length of the largest bulk string of the reply, or 0.
    pub largest_bulk: u64,
}

/// One connection of a client.
#[derive(Debug, Clone)]
pub struct Conn {
    pub id: usize,
    pub opened: Instant,
    pub closed: Option<Instant>,
    /// The commands that the proxy passed and that have no full reply yet.
    pub in_flight: usize,
}

#[derive(Default)]
struct State {
    commands: Mutex<Vec<Command>>,
    replies: Mutex<Vec<ReplyInfo>>,
    conns: Mutex<Vec<Conn>>,
    /// The delay of each block of reply bytes, in milliseconds. 0: no delay.
    delay_ms: AtomicU64,
    /// The largest length of a bulk string that a reply announced, also in a reply that did not end.
    max_bulk: AtomicU64,
    refuse: AtomicBool,
    accepted: AtomicUsize,
}

/// A proxy to the port with no TLS of a server.
pub struct Proxy {
    pub addr: SocketAddr,
    state: Arc<State>,
    epoch: watch::Sender<u64>,
}

/// Shows bytes as printable ASCII: each other byte gives `?`.
pub fn shown(bytes: &[u8]) -> String {
    bytes.iter().map(|b| if (b' '..=b'~').contains(b) { char::from(*b) } else { '?' }).collect()
}

impl Proxy {
    /// Starts a proxy to `127.0.0.1:upstream_port`.
    pub async fn start(upstream_port: u16) -> Proxy {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let state = Arc::new(State::default());
        let (epoch, epoch_rx) = watch::channel(0_u64);
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else { return };
                if st.refuse.load(Ordering::Acquire) {
                    drop(client);
                    continue;
                }
                let id = st.accepted.fetch_add(1, Ordering::AcqRel);
                st.conns.lock().unwrap_or_else(PoisonError::into_inner).push(Conn {
                    id,
                    opened: Instant::now(),
                    closed: None,
                    in_flight: 0,
                });
                tokio::spawn(connection(client, id, upstream_port, Arc::clone(&st), epoch_rx.clone()));
            }
        });
        Proxy { addr, state, epoch }
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Delays each block of bytes of a reply by `delay`.
    pub fn delay_replies(&self, delay: Duration) {
        self.state.delay_ms.store(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX).max(1), Ordering::Release);
    }

    /// Ends the delay.
    pub fn no_delay(&self) {
        self.state.delay_ms.store(0, Ordering::Release);
    }

    /// Closes each open connection now.
    pub fn close_all(&self) {
        self.epoch.send_modify(|e| *e += 1);
    }

    /// Closes each new connection at once.
    pub fn refuse_new(&self, on: bool) {
        self.state.refuse.store(on, Ordering::Release);
    }

    pub fn commands(&self) -> Vec<Command> {
        self.state.commands.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn replies(&self) -> Vec<ReplyInfo> {
        self.state.replies.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Forgets the commands and the replies that the proxy saw.
    pub fn clear(&self) {
        self.state.commands.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.state.replies.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.state.max_bulk.store(0, Ordering::Release);
    }

    /// The number of commands with this name.
    pub fn count(&self, name: &str) -> usize {
        self.commands().iter().filter(|c| c.name == name).count()
    }

    /// The names of the commands, without duplicates, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.commands().into_iter().map(|c| c.name).collect();
        names.sort();
        names.dedup();
        names
    }

    /// The commands with this name and this key.
    pub fn with_key(&self, name: &str, key: &[u8]) -> usize {
        self.commands().iter().filter(|c| c.name == name && c.key.as_deref() == Some(key)).count()
    }

    /// The largest bulk string of the replies that the proxy saw since the last `clear`: the length that its header
    /// announced, also when the client closed the connection before its last byte.
    pub fn largest_bulk(&self) -> u64 {
        self.state.max_bulk.load(Ordering::Acquire)
    }

    pub fn conns(&self) -> Vec<Conn> {
        self.state.conns.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The connections that are open now.
    pub fn open(&self) -> Vec<Conn> {
        self.conns().into_iter().filter(|c| c.closed.is_none()).collect()
    }

    /// The ids of the open connections that have a command in flight.
    pub fn in_flight(&self) -> Vec<usize> {
        self.open().into_iter().filter(|c| c.in_flight > 0).map(|c| c.id).collect()
    }

    /// Waits until a command of this name is in flight on an open connection, for at most `within`.
    pub async fn wait_in_flight(&self, name: &str, within: Duration) -> bool {
        let start = Instant::now();
        loop {
            let busy = self.in_flight();
            if self.commands().iter().any(|c| c.name == name && busy.contains(&c.conn)) {
                return true;
            }
            if start.elapsed() > within {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until each connection of `ids` is closed. It gives the time that this took, or the ids that are still
    /// open after `within`.
    pub async fn wait_closed(&self, ids: &[usize], within: Duration) -> Result<Duration, Vec<usize>> {
        let start = Instant::now();
        loop {
            let open: Vec<usize> = self.open().into_iter().map(|c| c.id).filter(|i| ids.contains(i)).collect();
            if open.is_empty() {
                return Ok(start.elapsed());
            }
            if start.elapsed() > within {
                return Err(open);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Fails when a command is not a command of 8f.5 with the arguments of its row, or when a key of a command does
    /// not match a pattern of `keys`, or when the pattern of a SCAN is not an item of `keys` with a final `*`.
    pub fn assert_closed_list(&self, keys: &[KeyPattern]) {
        let names = hune_source::redis::COMMAND_NAMES;
        for c in self.commands() {
            assert!(names.contains(&c.name.as_str()), "the proxy saw the command {:?}", c.name);
            let arity = c.args.len();
            let ok = match c.name.as_str() {
                "AUTH" => arity == 1,
                "INFO" => arity == 1,
                "DBSIZE" => arity == 0,
                "SLOWLOG GET" | "ACL GETUSER" => arity == 2,
                "SCAN" => {
                    (arity == 5 || arity == 7)
                        && c.args[1] == b"MATCH"
                        && c.args[3] == b"COUNT"
                        && (arity == 5 || c.args[5] == b"TYPE")
                }
                "TYPE" | "PTTL" => arity == 1,
                "GETRANGE" => arity == 3 && c.args[1] == b"0",
                "HMGET" => arity >= 2,
                "HSCAN" | "SSCAN" => arity == 4 && c.args[2] == b"COUNT",
                "LRANGE" => arity == 3,
                "ZRANGE" => {
                    (arity == 4 && c.args[3] == b"WITHSCORES")
                        || (arity == 5 && c.args[3] == b"REV" && c.args[4] == b"WITHSCORES")
                }
                _ => false,
            };
            let args: Vec<String> = c.args.iter().map(|a| shown(a)).collect();
            assert!(ok, "the arguments of {} do not follow 8f.5: {args:?}", c.name);
            if let Some(key) = &c.key {
                if c.name == "SCAN" {
                    let text = String::from_utf8_lossy(key);
                    assert!(
                        keys.iter().any(|p| p.is_prefix() && p.as_str() == text),
                        "SCAN with the pattern {text}, which is not an item of keys"
                    );
                } else {
                    assert!(
                        keys.iter().any(|p| p.matches(key)),
                        "{} with the key {}, which matches no pattern of keys",
                        c.name,
                        c.key_text()
                    );
                }
            }
        }
    }
}

/// Finds the end of a line `\r\n` from `at`. Gives the index of `\r`.
fn line_end(buf: &[u8], at: usize) -> Option<usize> {
    buf.get(at..)?.windows(2).position(|w| w == b"\r\n").map(|p| at + p)
}

fn number(bytes: &[u8]) -> Option<i64> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

/// One request that the proxy read: its arguments, and the bytes that it takes.
type Request = (Vec<Vec<u8>>, usize);

/// Reads one request from the start of `buf`: an array of bulk strings. Gives the arguments and the bytes that the
/// request takes, `Ok(None)` when the request is not complete yet, or `Err` for a request of another form.
fn read_request(buf: &[u8]) -> Result<Option<Request>, ()> {
    if buf.is_empty() {
        return Ok(None);
    }
    if buf[0] != b'*' {
        return Err(());
    }
    let Some(end) = line_end(buf, 1) else { return Ok(None) };
    let n = number(&buf[1..end]).ok_or(())?;
    if !(1..=1_000_000).contains(&n) {
        return Err(());
    }
    let mut at = end + 2;
    let mut args = Vec::new();
    for _ in 0..n {
        if at >= buf.len() {
            return Ok(None);
        }
        if buf[at] != b'$' {
            return Err(());
        }
        let Some(end) = line_end(buf, at + 1) else { return Ok(None) };
        let len = usize::try_from(number(&buf[at + 1..end]).ok_or(())?).map_err(|_| ())?;
        let start = end + 2;
        if buf.len() < start + len + 2 {
            return Ok(None);
        }
        args.push(buf[start..start + len].to_vec());
        at = start + len + 2;
    }
    Ok(Some((args, at)))
}

/// Makes the record of one request.
fn record(conn: usize, mut args: Vec<Vec<u8>>) -> Command {
    let first = String::from_utf8_lossy(&args.remove(0)).to_ascii_uppercase();
    let with_sub = matches!(first.as_str(), "SLOWLOG" | "ACL" | "CONFIG" | "CLIENT" | "OBJECT" | "MEMORY");
    let name = match (with_sub, args.first()) {
        (true, Some(sub)) => format!("{first} {}", String::from_utf8_lossy(sub).to_ascii_uppercase()),
        _ => first,
    };
    if name == "AUTH" {
        // The user only: the password never enters a record.
        args.truncate(1);
    }
    let key = match name.as_str() {
        "SCAN" => args.iter().position(|a| a.eq_ignore_ascii_case(b"MATCH")).and_then(|i| args.get(i + 1)).cloned(),
        "TYPE" | "PTTL" | "GETRANGE" | "HMGET" | "HSCAN" | "LRANGE" | "SSCAN" | "ZRANGE" | "GET" | "SET" | "DEL"
        | "HGETALL" => args.first().cloned(),
        _ => None,
    };
    Command { conn, name, key, args }
}

/// A scanner of the replies of the server. It reads the bytes as they come, with no copy of a bulk string, and keeps
/// the size of each reply and of its largest bulk string.
#[derive(Default)]
struct ReplyScanner {
    /// The bytes of a line that is not complete yet.
    line: Vec<u8>,
    /// The bytes of a bulk string (and its line end) that are still to come.
    skip: u64,
    /// The items that each open array still waits for.
    stack: Vec<i64>,
    /// The bytes of the reply so far.
    bytes: u64,
    largest: u64,
}

impl ReplyScanner {
    /// Reads `data` and gives the replies that ended in it: `(bytes, largest bulk)`.
    fn feed(&mut self, mut data: &[u8]) -> Vec<(u64, u64)> {
        let mut done = Vec::new();
        while !data.is_empty() {
            if self.skip > 0 {
                let n = usize::try_from(self.skip).unwrap_or(usize::MAX).min(data.len());
                self.skip -= n as u64;
                self.bytes += n as u64;
                data = &data[n..];
                if self.skip == 0 {
                    self.item_done(&mut done);
                }
                continue;
            }
            // A line: up to `\n`.
            match data.iter().position(|b| *b == b'\n') {
                None => {
                    self.line.extend_from_slice(data);
                    self.bytes += data.len() as u64;
                    data = &[];
                }
                Some(p) => {
                    self.line.extend_from_slice(&data[..=p]);
                    self.bytes += (p + 1) as u64;
                    data = &data[p + 1..];
                    let line = std::mem::take(&mut self.line);
                    let body = line.strip_suffix(b"\r\n").unwrap_or(&line);
                    let (kind, rest) = body.split_first().unwrap_or((&b'?', &[]));
                    let n = number(rest).unwrap_or(-1);
                    match kind {
                        b'$' if n >= 0 => {
                            self.largest = self.largest.max(n as u64);
                            self.skip = n as u64 + 2;
                        }
                        b'*' if n > 0 => self.stack.push(n),
                        _ => self.item_done(&mut done),
                    }
                }
            }
        }
        done
    }

    fn item_done(&mut self, done: &mut Vec<(u64, u64)>) {
        loop {
            match self.stack.last_mut() {
                None => {
                    done.push((self.bytes, self.largest));
                    self.bytes = 0;
                    self.largest = 0;
                    return;
                }
                Some(n) => {
                    *n -= 1;
                    if *n > 0 {
                        return;
                    }
                    self.stack.pop();
                }
            }
        }
    }
}

async fn connection(
    client: TcpStream,
    id: usize,
    upstream_port: u16,
    state: Arc<State>,
    mut epoch: watch::Receiver<u64>,
) {
    let _ = client.set_nodelay(true);
    let Ok(server) = TcpStream::connect(("127.0.0.1", upstream_port)).await else {
        mark_closed(&state, id);
        return;
    };
    let _ = server.set_nodelay(true);
    let (mut client_read, mut client_write) = client.into_split();
    let (mut server_read, mut server_write) = server.into_split();
    let up_state = Arc::clone(&state);
    let up = async move {
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = vec![0_u8; 64 * 1024];
        loop {
            let n = match client_read.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            pending.extend_from_slice(&buf[..n]);
            loop {
                match read_request(&pending) {
                    Ok(Some((args, used))) => {
                        pending.drain(..used);
                        let c = record(id, args);
                        up_state.commands.lock().unwrap_or_else(PoisonError::into_inner).push(c);
                        bump(&up_state, id, 1);
                    }
                    Ok(None) => break,
                    Err(()) => {
                        pending.clear();
                        up_state.commands.lock().unwrap_or_else(PoisonError::into_inner).push(Command {
                            conn: id,
                            name: "<not an array of bulk strings>".to_owned(),
                            key: None,
                            args: Vec::new(),
                        });
                        break;
                    }
                }
            }
            if server_write.write_all(&buf[..n]).await.is_err() {
                return;
            }
        }
    };
    let down_state = Arc::clone(&state);
    let down = async move {
        let mut scanner = ReplyScanner::default();
        let mut buf = vec![0_u8; 64 * 1024];
        loop {
            let n = match server_read.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
            let delay = down_state.delay_ms.load(Ordering::Acquire);
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            if client_write.write_all(&buf[..n]).await.is_err() {
                return;
            }
            let ended = scanner.feed(&buf[..n]);
            down_state.max_bulk.fetch_max(scanner.largest, Ordering::AcqRel);
            for (bytes, largest) in ended {
                down_state.max_bulk.fetch_max(largest, Ordering::AcqRel);
                down_state.replies.lock().unwrap_or_else(PoisonError::into_inner).push(ReplyInfo {
                    conn: id,
                    bytes,
                    largest_bulk: largest,
                });
                bump(&down_state, id, -1);
            }
        }
    };
    tokio::select! {
        () = up => {}
        () = down => {}
        _ = epoch.changed() => {}
    }
    mark_closed(&state, id);
}

fn bump(state: &State, id: usize, by: i64) {
    let mut conns = state.conns.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(c) = conns.iter_mut().find(|c| c.id == id) {
        c.in_flight = usize::try_from(i64::try_from(c.in_flight).unwrap_or(0) + by).unwrap_or(0);
    }
}

fn mark_closed(state: &State, id: usize) {
    let mut conns = state.conns.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(c) = conns.iter_mut().find(|c| c.id == id) {
        c.closed.get_or_insert_with(Instant::now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scanner_counts_each_reply_and_its_largest_bulk_string_across_blocks() {
        let mut s = ReplyScanner::default();
        let data = b"+OK\r\n$5\r\nhello\r\n*2\r\n$1\r\n0\r\n*2\r\n$3\r\nabc\r\n$-1\r\n:7\r\n*0\r\n";
        let mut got = Vec::new();
        for chunk in data.chunks(3) {
            got.extend(s.feed(chunk));
        }
        assert_eq!(got, [(5, 0), (11, 5), (29, 3), (4, 0), (4, 0)]);
    }

    #[test]
    fn a_request_is_read_when_it_is_complete() {
        let req = b"*3\r\n$4\r\nAUTH\r\n$2\r\nro\r\n$2\r\npw\r\n";
        assert_eq!(read_request(&req[..10]), Ok(None));
        let (args, used) = read_request(req).unwrap().unwrap();
        assert_eq!(used, req.len());
        let c = record(0, args);
        assert_eq!((c.name.as_str(), c.args.len()), ("AUTH", 1));
        assert!(read_request(b"PING\r\n").is_err());
    }
}

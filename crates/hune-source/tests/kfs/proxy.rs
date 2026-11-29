// SPDX-License-Identifier: MIT OR Apache-2.0
//! The proxy of 16.9c: a TCP relay between a client and a Kafka broker, on 127.0.0.1.
//!
//! It passes the bytes. It reads each request (the size prefix, the API key, the version, the correlation id
//! and the client id), keeps the request, and tells which connections have a request in flight. It can delay
//! the answers of one API key, close the connections, and refuse the new ones.
//!
//! A Kafka client connects to the address that a Metadata or a FindCoordinator answer names. The proxy
//! therefore rewrites the broker address of these two answers: the client then connects to the proxy again.
//! The address that the proxy writes is `localhost:<its port>`, or a trap address that a test sets. The proxy
//! has no TLS: a test that uses it logs in with SCRAM on the listener with no TLS of the broker.
//!
//! Tests are not product code: they can read the clock and use the network.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// The nine API keys of 8c.5.
pub const CLOSED_LIST: [i16; 9] = [18, 17, 36, 3, 2, 1, 10, 9, 15];

/// One request that a client sent.
#[derive(Debug, Clone)]
pub struct Request {
    /// The connection of the client, from 0.
    pub conn: usize,
    pub api_key: i16,
    pub version: i16,
    pub correlation: i32,
    pub client_id: Option<String>,
    /// The body after the header. Empty for the login requests (they hold the secrets).
    pub body: Vec<u8>,
}

/// One connection of a client.
#[derive(Debug, Clone)]
pub struct Conn {
    pub id: usize,
    pub opened: Instant,
    pub closed: Option<Instant>,
    /// The requests that the proxy sent and that have no answer yet.
    pub in_flight: usize,
}

#[derive(Default)]
struct State {
    requests: Mutex<Vec<Request>>,
    conns: Mutex<Vec<Conn>>,
    /// The API key and the size of each answer that the broker sent.
    answers: Mutex<Vec<(i16, usize)>>,
    /// The API key whose answers the proxy delays, or -1 for none.
    delay_key: AtomicI32,
    delay_ms: AtomicU64,
    /// The host and the port that Metadata and FindCoordinator answers get.
    announce: Mutex<Option<(String, u16)>>,
    stopped: AtomicBool,
    accepted: AtomicUsize,
}

/// A proxy to the listener with no TLS of a broker.
pub struct Proxy {
    pub addr: SocketAddr,
    state: Arc<State>,
    epoch: watch::Sender<u64>,
}

impl Proxy {
    /// Starts a proxy to `127.0.0.1:upstream_port`.
    pub async fn start(upstream_port: u16) -> Proxy {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let state = Arc::new(State { delay_key: AtomicI32::new(-1), ..State::default() });
        let (epoch, epoch_rx) = watch::channel(0_u64);
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else { return };
                if st.stopped.load(Ordering::Acquire) {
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
                tokio::spawn(connection(client, id, upstream_port, addr.port(), Arc::clone(&st), epoch_rx.clone()));
            }
        });
        Proxy { addr, state, epoch }
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The address for the key `brokers`.
    pub fn broker(&self) -> hune_source::KafkaBroker {
        hune_source::KafkaBroker { host: "localhost".to_owned(), port: self.port() }
    }

    /// Makes the answers of Metadata and FindCoordinator name this address.
    pub fn announce(&self, host: &str, port: u16) {
        *self.state.announce.lock().unwrap_or_else(PoisonError::into_inner) = Some((host.to_owned(), port));
    }

    /// Delays each answer of the API key by `delay`.
    pub fn delay_answers(&self, api_key: i16, delay: Duration) {
        self.state.delay_key.store(i32::from(api_key), Ordering::Release);
        self.state.delay_ms.store(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX), Ordering::Release);
    }

    /// Ends the delay.
    pub fn no_delay(&self) {
        self.state.delay_key.store(-1, Ordering::Release);
    }

    /// Closes each open connection now.
    pub fn close_all(&self) {
        self.epoch.send_modify(|e| *e += 1);
    }

    /// Closes each new connection at once.
    pub fn refuse_new(&self, on: bool) {
        self.state.stopped.store(on, Ordering::Release);
    }

    pub fn requests(&self) -> Vec<Request> {
        self.state.requests.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The API key and the size of each answer of the broker, in the order of the arrival.
    pub fn answers(&self) -> Vec<(i16, usize)> {
        self.state.answers.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn clear(&self) {
        self.state.requests.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// The number of requests with this API key.
    pub fn count(&self, api_key: i16) -> usize {
        self.requests().iter().filter(|r| r.api_key == api_key).count()
    }

    /// The API keys that the clients sent, without duplicates, sorted.
    pub fn keys(&self) -> Vec<i16> {
        let mut keys: Vec<i16> = self.requests().iter().map(|r| r.api_key).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    pub fn conns(&self) -> Vec<Conn> {
        self.state.conns.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The connections that are open now.
    pub fn open(&self) -> Vec<Conn> {
        self.conns().into_iter().filter(|c| c.closed.is_none()).collect()
    }

    /// The ids of the open connections that have a request in flight.
    pub fn in_flight(&self) -> Vec<usize> {
        self.open().into_iter().filter(|c| c.in_flight > 0).map(|c| c.id).collect()
    }

    /// Waits until a request of the API key is in flight, for at most `within`.
    pub async fn wait_in_flight(&self, api_key: i16, within: Duration) -> bool {
        let start = Instant::now();
        loop {
            let busy = self.in_flight();
            let seen = self.requests().iter().any(|r| r.api_key == api_key && busy.contains(&r.conn));
            if seen {
                return true;
            }
            if start.elapsed() > within {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until each connection of `ids` is closed. It gives the time that this took, or the ids that are
    /// still open after `within`.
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
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Fails when a request has a key outside the closed list of 8c.5, a version other than the table gives,
    /// or no client id of the given text; when a Fetch is not the fetch of a consumer with no group and no
    /// session; or when a Metadata request allows the creation of a topic.
    pub fn assert_closed_list(&self, client_id: &str) {
        for r in self.requests() {
            assert!(CLOSED_LIST.contains(&r.api_key), "the proxy saw the API key {}", r.api_key);
            let version = match r.api_key {
                18 => 2,
                17 | 36 => 1,
                3 => 8,
                2 => 5,
                1 => 11,
                10 => 2,
                9 => 5,
                15 => 4,
                _ => unreachable!(),
            };
            assert_eq!(r.version, version, "the version of the API key {}", r.api_key);
            assert_eq!(r.client_id.as_deref(), Some(client_id), "the client id of the API key {}", r.api_key);
            match r.api_key {
                3 => {
                    let (allow, _, _) = r.metadata_flags().expect("a Metadata request has its flags");
                    assert!(!allow, "a Metadata request allows the creation of a topic");
                }
                1 => {
                    let f = r.fetch_header().expect("a Fetch request has its header");
                    assert_eq!(f.replica_id, -1, "the replica id of a Fetch");
                    assert_eq!(f.max_wait_ms, 0, "max_wait_ms of a Fetch");
                    assert_eq!(f.session_id, 0, "the session id of a Fetch");
                    assert_eq!(f.session_epoch, -1, "the session epoch of a Fetch");
                    assert_eq!(f.forgotten, 0, "the forgotten topics of a Fetch");
                    assert!(f.rack.is_empty(), "the rack id of a Fetch");
                }
                _ => {}
            }
        }
    }
}

/// The fixed head of a Fetch v11 request.
pub struct FetchHeader {
    pub replica_id: i32,
    pub max_wait_ms: i32,
    pub min_bytes: i32,
    pub max_bytes: i32,
    pub isolation: i8,
    pub session_id: i32,
    pub session_epoch: i32,
    pub forgotten: i32,
    pub rack: String,
}

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at + n)?;
        self.at += n;
        Some(s)
    }
    fn i8(&mut self) -> Option<i8> {
        Some(self.take(1)?[0] as i8)
    }
    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn string(&mut self) -> Option<String> {
        let n = usize::try_from(self.i16()?).ok()?;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

impl Request {
    /// The flags of a Metadata v8 request: the creation of a topic, the cluster operations, the topic operations.
    pub fn metadata_flags(&self) -> Option<(bool, bool, bool)> {
        let mut c = Cursor { b: &self.body, at: 0 };
        let n = c.i32()?;
        for _ in 0..n.max(0) {
            c.string()?;
        }
        Some((c.i8()? != 0, c.i8()? != 0, c.i8()? != 0))
    }

    /// The names of the topics of a Metadata v8 request.
    pub fn metadata_topics(&self) -> Option<Vec<String>> {
        let mut c = Cursor { b: &self.body, at: 0 };
        let n = c.i32()?;
        (0..n.max(0)).map(|_| c.string()).collect()
    }

    /// The head of a Fetch v11 request.
    pub fn fetch_header(&self) -> Option<FetchHeader> {
        let mut c = Cursor { b: &self.body, at: 0 };
        let replica_id = c.i32()?;
        let max_wait_ms = c.i32()?;
        let min_bytes = c.i32()?;
        let max_bytes = c.i32()?;
        let isolation = c.i8()?;
        let session_id = c.i32()?;
        let session_epoch = c.i32()?;
        let topics = c.i32()?;
        for _ in 0..topics.max(0) {
            c.string()?;
            let partitions = c.i32()?;
            // partition i32, leader epoch i32, fetch offset i64, log start offset i64, max bytes i32.
            c.take(usize::try_from(partitions.max(0)).ok()? * 28)?;
        }
        let forgotten = c.i32()?;
        let rack = c.string()?;
        Some(FetchHeader {
            replica_id,
            max_wait_ms,
            min_bytes,
            max_bytes,
            isolation,
            session_id,
            session_epoch,
            forgotten,
            rack,
        })
    }

    /// True when the body holds the bytes of `needle`.
    pub fn holds(&self, needle: &str) -> bool {
        self.body.windows(needle.len()).any(|w| w == needle.as_bytes())
    }
}

async fn read_frame(r: &mut (impl AsyncReadExt + Unpin)) -> Option<Vec<u8>> {
    let mut size = [0_u8; 4];
    r.read_exact(&mut size).await.ok()?;
    let n = usize::try_from(i32::from_be_bytes(size)).ok()?;
    if n > 80 << 20 {
        return None;
    }
    let mut body = vec![0_u8; n];
    r.read_exact(&mut body).await.ok()?;
    Some(body)
}

async fn write_frame(w: &mut (impl AsyncWriteExt + Unpin), body: &[u8]) -> bool {
    let size = i32::try_from(body.len()).unwrap_or(i32::MAX).to_be_bytes();
    w.write_all(&size).await.is_ok() && w.write_all(body).await.is_ok() && w.flush().await.is_ok()
}

fn put_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&i16::try_from(s.len()).unwrap_or(0).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

/// Rewrites the brokers of a Metadata v8 answer. `body` starts after the correlation id.
fn rewrite_metadata(body: &[u8], host: &str, port: u16) -> Option<Vec<u8>> {
    let mut c = Cursor { b: body, at: 0 };
    let throttle = c.take(4)?;
    let n = c.i32()?;
    let mut out = Vec::new();
    out.extend_from_slice(throttle);
    out.extend_from_slice(&n.to_be_bytes());
    for _ in 0..n.max(0) {
        let node = c.i32()?;
        let _old_host = c.string()?;
        let _old_port = c.i32()?;
        // The rack: a nullable string.
        let rack_len = c.i16()?;
        out.extend_from_slice(&node.to_be_bytes());
        put_string(&mut out, host);
        out.extend_from_slice(&i32::from(port).to_be_bytes());
        out.extend_from_slice(&rack_len.to_be_bytes());
        if rack_len > 0 {
            out.extend_from_slice(c.take(usize::try_from(rack_len).ok()?)?);
        }
    }
    out.extend_from_slice(&body[c.at..]);
    Some(out)
}

/// Rewrites the coordinator address of a FindCoordinator v2 answer.
fn rewrite_coordinator(body: &[u8], host: &str, port: u16) -> Option<Vec<u8>> {
    let mut c = Cursor { b: body, at: 0 };
    c.take(4)?; // throttle
    c.take(2)?; // error code
    let msg_len = c.i16()?;
    if msg_len > 0 {
        c.take(usize::try_from(msg_len).ok()?)?;
    }
    let head_len = c.at;
    let node = c.i32()?;
    let _ = c.string()?;
    let _ = c.i32()?;
    let mut out = body[..head_len].to_vec();
    out.extend_from_slice(&node.to_be_bytes());
    put_string(&mut out, host);
    out.extend_from_slice(&i32::from(port).to_be_bytes());
    Some(out)
}

async fn connection(
    client: TcpStream,
    id: usize,
    upstream_port: u16,
    own_port: u16,
    state: Arc<State>,
    mut epoch: watch::Receiver<u64>,
) {
    let _ = client.set_nodelay(true);
    let Ok(server) = TcpStream::connect(("127.0.0.1", upstream_port)).await else {
        mark_closed(&state, id);
        return;
    };
    let _ = server.set_nodelay(true);
    let (mut client_read, mut client_write) = tokio::io::split(client);
    let (mut server_read, mut server_write) = tokio::io::split(server);
    let pending: Arc<Mutex<VecDeque<i16>>> = Arc::default();
    let up_state = Arc::clone(&state);
    let up_pending = Arc::clone(&pending);
    let up = async move {
        while let Some(frame) = read_frame(&mut client_read).await {
            if frame.len() >= 10 {
                let api_key = i16::from_be_bytes([frame[0], frame[1]]);
                let version = i16::from_be_bytes([frame[2], frame[3]]);
                let correlation = i32::from_be_bytes([frame[4], frame[5], frame[6], frame[7]]);
                let id_len = i16::from_be_bytes([frame[8], frame[9]]);
                let (client_id, at) = if id_len >= 0 {
                    let end = 10 + usize::try_from(id_len).unwrap_or(0);
                    (Some(String::from_utf8_lossy(frame.get(10..end).unwrap_or(&[])).into_owned()), end)
                } else {
                    (None, 10)
                };
                let body =
                    if matches!(api_key, 17 | 36) { Vec::new() } else { frame.get(at..).unwrap_or(&[]).to_vec() };
                up_state.requests.lock().unwrap_or_else(PoisonError::into_inner).push(Request {
                    conn: id,
                    api_key,
                    version,
                    correlation,
                    client_id,
                    body,
                });
                up_pending.lock().unwrap_or_else(PoisonError::into_inner).push_back(api_key);
                bump(&up_state, id, 1);
            }
            if !write_frame(&mut server_write, &frame).await {
                return;
            }
        }
    };
    let down_state = Arc::clone(&state);
    let down = async move {
        while let Some(frame) = read_frame(&mut server_read).await {
            let key = down_pending_pop(&pending);
            if let Some(k) = key {
                down_state.answers.lock().unwrap_or_else(PoisonError::into_inner).push((k, frame.len()));
            }
            let delay_key = down_state.delay_key.load(Ordering::Acquire);
            if delay_key >= 0 && Some(delay_key) == key.map(i32::from) {
                tokio::time::sleep(Duration::from_millis(down_state.delay_ms.load(Ordering::Acquire))).await;
            }
            let mut frame = frame;
            if frame.len() >= 4 {
                let announce = down_state
                    .announce
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                    .unwrap_or_else(|| ("localhost".to_owned(), own_port));
                let head = frame[..4].to_vec();
                let rewritten = match key {
                    Some(3) => rewrite_metadata(&frame[4..], &announce.0, announce.1),
                    Some(10) => rewrite_coordinator(&frame[4..], &announce.0, announce.1),
                    _ => None,
                };
                if let Some(body) = rewritten {
                    frame = [head, body].concat();
                }
            }
            if !write_frame(&mut client_write, &frame).await {
                return;
            }
            bump(&down_state, id, -1);
        }
    };
    tokio::select! {
        () = up => {}
        () = down => {}
        _ = epoch.changed() => {}
    }
    mark_closed(&state, id);
}

fn down_pending_pop(pending: &Arc<Mutex<VecDeque<i16>>>) -> Option<i16> {
    pending.lock().unwrap_or_else(PoisonError::into_inner).pop_front()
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

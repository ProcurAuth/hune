// SPDX-License-Identifier: MIT OR Apache-2.0
//! A fake broker for the tests: a tokio TCP server on the loopback address that reads Kafka request
//! frames and answers with the bytes that a handler gives. It records each request.
//!
//! The handler sees the header and the body of a request and chooses an [`Action`]. The action is an
//! answer body, an answer with another correlation id, raw bytes, a close of the connection, or no
//! answer at all. For an answer body, the broker adds the size and the correlation id.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::config::KafkaBroker;
use crate::kafka::wire::Reader;

/// One request that the broker received.
#[derive(Debug, Clone)]
pub struct Request {
    /// The API key of the header.
    pub api_key: i16,
    /// The version of the header.
    pub version: i16,
    /// The correlation id of the header.
    pub correlation_id: i32,
    /// The client id of the header.
    pub client_id: Option<String>,
    /// The body.
    pub body: Vec<u8>,
    /// The index of the connection, from 0.
    pub connection: usize,
}

/// What the broker does with a request.
#[derive(Debug, Clone)]
pub enum Action {
    /// Answers with this body and the correlation id of the request.
    Answer(Vec<u8>),
    /// Answers with this body and another correlation id.
    AnswerWithId(i32, Vec<u8>),
    /// Writes these bytes as they are: the size prefix and all.
    Raw(Vec<u8>),
    /// Closes the connection with no answer.
    Close,
    /// Reads the request and never answers.
    Hang,
    /// Answers after a delay.
    Delayed(Duration, Vec<u8>),
}

/// The function that chooses the action.
pub type Handler = Arc<dyn Fn(&Request) -> Action + Send + Sync>;

/// Makes a handler from a closure.
pub fn handler(f: impl Fn(&Request) -> Action + Send + Sync + 'static) -> Handler {
    Arc::new(f)
}

trait Stream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Stream for T {}

/// The fake broker.
pub struct FakeBroker {
    /// The address that the broker listens on.
    pub addr: SocketAddr,
    requests: Arc<Mutex<Vec<Request>>>,
    connections: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
    kill: Arc<Notify>,
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Drop for FakeBroker {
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
    loop {
        let mut size = [0u8; 4];
        let read = tokio::select! {
            r = stream.read_exact(&mut size) => r.is_ok(),
            () = kill.notified() => false,
        };
        if !read {
            break;
        }
        let n = i32::from_be_bytes(size) as usize;
        let mut frame = vec![0u8; n];
        if stream.read_exact(&mut frame).await.is_err() {
            break;
        }
        let mut r = Reader::new(&frame);
        let (Ok(api_key), Ok(version), Ok(correlation_id), Ok(client_id)) =
            (r.i16(), r.i16(), r.i32(), r.nullable_string())
        else {
            break;
        };
        let body = frame[frame.len() - r.remaining()..].to_vec();
        let req = Request { api_key, version, correlation_id, client_id, body, connection: index };
        requests.lock().unwrap_or_else(PoisonError::into_inner).push(req.clone());
        let action = handler(&req);
        let write = |id: i32, body: &[u8]| {
            let mut out = Vec::with_capacity(8 + body.len());
            out.extend(((body.len() + 4) as i32).to_be_bytes());
            out.extend(id.to_be_bytes());
            out.extend(body);
            out
        };
        let bytes = match action {
            Action::Answer(b) => write(correlation_id, &b),
            Action::AnswerWithId(id, b) => write(id, &b),
            Action::Raw(b) => b,
            Action::Close => break,
            Action::Hang => {
                // Read until the client closes the link, so that the broker sees the close.
                let mut byte = [0u8; 1];
                tokio::select! {
                    () = kill.notified() => {}
                    _ = stream.read(&mut byte) => {}
                }
                break;
            }
            Action::Delayed(d, b) => {
                tokio::time::sleep(d).await;
                write(correlation_id, &b)
            }
        };
        if stream.write_all(&bytes).await.is_err() {
            break;
        }
    }
    closed.fetch_add(1, Ordering::SeqCst);
}

impl FakeBroker {
    /// Starts a broker with no TLS.
    pub async fn start(handler: Handler) -> FakeBroker {
        FakeBroker::start_with(handler, None).await
    }

    /// Starts a broker that speaks TLS with the acceptor.
    pub async fn start_tls(handler: Handler, acceptor: TlsAcceptor) -> FakeBroker {
        FakeBroker::start_with(handler, Some(acceptor)).await
    }

    async fn start_with(handler: Handler, acceptor: Option<TlsAcceptor>) -> FakeBroker {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicUsize::new(0));
        let kill = Arc::new(Notify::new());
        let tasks: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        let accept = {
            let (requests, connections, closed, kill, tasks) =
                (requests.clone(), connections.clone(), closed.clone(), kill.clone(), tasks.clone());
            tokio::spawn(async move {
                loop {
                    let Ok((tcp, _)) = listener.accept().await else { break };
                    let index = connections.fetch_add(1, Ordering::SeqCst);
                    let (handler, requests, closed, kill) =
                        (handler.clone(), requests.clone(), closed.clone(), kill.clone());
                    let acceptor = acceptor.clone();
                    let task = tokio::spawn(async move {
                        let stream: Box<dyn Stream> = match acceptor {
                            None => Box::new(tcp) as Box<dyn Stream>,
                            Some(a) => match a.accept(tcp).await {
                                Ok(s) => Box::new(s),
                                Err(_) => {
                                    closed.fetch_add(1, Ordering::SeqCst);
                                    return;
                                }
                            },
                        };
                        serve(stream, index, handler, requests, closed, kill).await;
                    });
                    tasks.lock().unwrap_or_else(PoisonError::into_inner).push(task);
                }
            })
        };
        tasks.lock().unwrap_or_else(PoisonError::into_inner).push(accept);
        FakeBroker { addr, requests, connections, closed, kill, tasks }
    }

    /// Gives the broker as an item of the key `brokers`, with the host `127.0.0.1`.
    pub fn broker(&self) -> KafkaBroker {
        KafkaBroker { host: "127.0.0.1".to_owned(), port: self.addr.port() }
    }

    /// Gives the requests that the broker received, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Gives the requests of one API key.
    pub fn requests_of(&self, api_key: i16) -> Vec<Request> {
        self.requests().into_iter().filter(|r| r.api_key == api_key).collect()
    }

    /// Gives the number of connections that the broker accepted.
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    /// Gives the number of connections that are closed now.
    pub fn closed(&self) -> usize {
        self.closed.load(Ordering::SeqCst)
    }

    /// Closes each connection that waits for a request.
    pub fn close_connections(&self) {
        self.kill.notify_waiters();
    }

    /// Waits until the broker has seen `n` closed connections, or 3 s.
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

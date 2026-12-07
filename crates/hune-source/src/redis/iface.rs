// SPDX-License-Identifier: MIT OR Apache-2.0
//! The narrow client interface of a Redis source (8f.17).
//!
//! The trait [`RedisClient`] is the only way from the logic of the source to a server. It has no method that
//! writes data and no method that takes a command of a caller: a pipeline is a slice of the closed enum
//! [`RedisCommand`]. The real client (module `client`) implements it with the connections of 8f.4 and the pool
//! of 8f.10. The unit tests implement it with the fake client of the module `fake`.
//!
//! # Use of a connection
//!
//! A query takes one connection with [`RedisClient::acquire`] and sends each pipeline of its plan on it with
//! [`RedisClient::run`]. At the end of a good query, it gives the connection back with
//! [`RedisClient::release`]. A connection that is dropped goes to no pool: a cancelled, dropped or failed
//! request never leaves a connection in the pool (8f.8). The real client also refuses to pool a connection
//! that has a request in flight, a fault, or an error reply.

use std::fmt;
use std::future::Future;
use std::time::Duration;

use bytes::Bytes;
use hune_core::redis::limits::{MAX_CONTROL_REPLY_BYTES, MAX_SMALL_REPLY_BYTES, REPLY_MARGIN_BYTES};

use crate::config::{RedisSourceConfig, RedisTlsMode};
use crate::redis::command::{RedisCommand, Secret};

/// One reply of RESP2 (8f.17). An error reply keeps only its prefix.
///
/// The `Debug` text shows the type and the length, never the bytes: a value of the server never goes to a log.
#[derive(Clone, PartialEq, Eq)]
pub enum Reply {
    /// A simple string (`+`).
    Simple(Bytes),
    /// An error (`-`): the prefix, or `None` when the text before the first space is not a prefix of 8f.9.
    Error(Option<String>),
    /// An integer (`:`).
    Integer(i64),
    /// A bulk string (`$`).
    Bulk(Bytes),
    /// A null: `$-1` or `*-1`.
    Null,
    /// An array (`*`).
    Array(Vec<Reply>),
}

impl Reply {
    /// Makes a simple string.
    pub fn simple(text: &str) -> Reply {
        Reply::Simple(Bytes::copy_from_slice(text.as_bytes()))
    }

    /// Makes a bulk string.
    pub fn bulk(bytes: &[u8]) -> Reply {
        Reply::Bulk(Bytes::copy_from_slice(bytes))
    }

    /// Makes an error reply with a prefix.
    pub fn error(prefix: &str) -> Reply {
        Reply::Error(Some(prefix.to_owned()))
    }

    /// True for an error reply.
    pub fn is_error(&self) -> bool {
        matches!(self, Reply::Error(_))
    }

    /// The bytes of a bulk string or of a simple string.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Reply::Bulk(b) | Reply::Simple(b) => Some(b),
            _ => None,
        }
    }

    /// The items of an array.
    pub fn as_array(&self) -> Option<&[Reply]> {
        match self {
            Reply::Array(a) => Some(a),
            _ => None,
        }
    }

    /// The value of an integer.
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Reply::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// Gives the reply, or the error of an error reply (see [`RedisError::from_reply_prefix`]).
    pub fn into_result(self) -> Result<Reply, RedisError> {
        match self {
            Reply::Error(prefix) => Err(RedisError::from_reply_prefix(prefix)),
            other => Ok(other),
        }
    }
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reply::Simple(b) => write!(f, "Simple(len {})", b.len()),
            Reply::Error(p) => write!(f, "Error({p:?})"),
            Reply::Integer(i) => write!(f, "Integer({i})"),
            Reply::Bulk(b) => write!(f, "Bulk(len {})", b.len()),
            Reply::Null => f.write_str("Null"),
            Reply::Array(a) => f.debug_list().entries(a).finish(),
        }
    }
}

/// The class of a [`RedisError`] (8f.17). The error map of 8f.9 reads it with the prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedisErrorClass {
    /// The server answered with an error reply. The prefix names it.
    Server,
    /// The link failed: DNS, connect, read or write.
    Network,
    /// The TLS handshake failed, and the cause is not the check of the certificate.
    Tls,
    /// The check of the certificate or of the host name failed (8f.4). This class adds to the list of 8f.17,
    /// because 8f.9 gives it another outcome than the other TLS faults.
    Certificate,
    /// The login failed: the reply to AUTH is not `+OK`.
    Auth,
    /// The time `connect_timeout` passed.
    Timeout,
    /// A reply breaks the format or the caps of 8f.7, or it has a type of RESP3.
    Decode,
    /// A cap of 8f.7 stopped the reply. [`RedisError::limit`] names it.
    Limit,
    /// The server names another host: `MOVED` or `ASK`.
    Redirect,
    /// No new connection within the wait of the client: the source opens at most `max_concurrent` new
    /// connections in one second (8f.10). This class adds to the list of 8f.17: it gives `503 source_busy`.
    Busy,
}

/// The cap of 8f.7 that stopped a reply in the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedisLimit {
    /// `max_result_bytes`: the replies of one pipeline of a query are above `max_result_bytes` plus 65,536 bytes.
    MaxResultBytes,
    /// `max_value_bytes`: a bulk string is longer than `max_value_bytes`.
    MaxValueBytes,
}

impl RedisLimit {
    /// The name of the key of the configuration.
    pub fn as_str(self) -> &'static str {
        match self {
            RedisLimit::MaxResultBytes => "max_result_bytes",
            RedisLimit::MaxValueBytes => "max_value_bytes",
        }
    }
}

/// The error of the client interface (8f.17). The text `detail` is fixed: it never holds a message of the
/// server, a key or a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisError {
    /// The class.
    pub class: RedisErrorClass,
    /// The error prefix of the server, when there is one (8f.9).
    pub prefix: Option<String>,
    /// The cap that stopped the reply, for the class `Limit`.
    pub limit: Option<RedisLimit>,
    /// A fixed English text.
    pub detail: &'static str,
}

impl RedisError {
    /// Makes an error of a class, with no prefix and no limit.
    pub fn new(class: RedisErrorClass, detail: &'static str) -> RedisError {
        RedisError { class, prefix: None, limit: None, detail }
    }

    /// A fault of the format.
    pub fn decode(detail: &'static str) -> RedisError {
        RedisError::new(RedisErrorClass::Decode, detail)
    }

    /// A fault of the link.
    pub fn network(detail: &'static str) -> RedisError {
        RedisError::new(RedisErrorClass::Network, detail)
    }

    /// A cap that stopped a reply.
    pub fn limit(limit: RedisLimit) -> RedisError {
        RedisError {
            class: RedisErrorClass::Limit,
            prefix: None,
            limit: Some(limit),
            detail: "A reply of the Redis server is above a limit of the source.",
        }
    }

    /// The error of an error reply with this prefix: `MOVED` and `ASK` give the class `Redirect`, each other
    /// prefix gives the class `Server`.
    pub fn from_reply_prefix(prefix: Option<String>) -> RedisError {
        let class = match prefix.as_deref() {
            Some("MOVED" | "ASK") => RedisErrorClass::Redirect,
            _ => RedisErrorClass::Server,
        };
        let detail = match class {
            RedisErrorClass::Redirect => "The Redis server names another host.",
            _ => "The Redis server answered with an error.",
        };
        RedisError { class, prefix, limit: None, detail }
    }
}

impl fmt::Display for RedisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.prefix {
            Some(p) => write!(f, "{} (prefix {p})", self.detail),
            None => f.write_str(self.detail),
        }
    }
}

impl std::error::Error for RedisError {}

/// The caps of one call of [`RedisClient::run`] (8f.7): a cap for each reply, a cap for the sum of the replies
/// of the pipeline, and a cap for each bulk string. The decoder counts each item of a reply at its bytes on the
/// wire plus `REPLY_ITEM_BYTES`.
///
/// A reply with the caps of a query ([`ReplyCaps::data`]) that is above a cap gives the class `Limit`. A reply
/// with the caps of a control command ([`ReplyCaps::control`], [`ReplyCaps::small`]) that is above a cap gives
/// the class `Decode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplyCaps {
    reply_bytes: usize,
    run_bytes: usize,
    value_bytes: usize,
    data: bool,
    max_result_bytes: u64,
    max_value_bytes: u64,
}

impl ReplyCaps {
    /// The caps of AUTH, INFO, DBSIZE, SLOWLOG GET and ACL GETUSER: 4 MiB for a reply, for the sum of the
    /// replies of a pipeline, and for each bulk string.
    pub fn control() -> ReplyCaps {
        ReplyCaps {
            reply_bytes: MAX_CONTROL_REPLY_BYTES,
            run_bytes: MAX_CONTROL_REPLY_BYTES,
            value_bytes: MAX_CONTROL_REPLY_BYTES,
            data: false,
            max_result_bytes: 0,
            max_value_bytes: 0,
        }
    }

    /// The caps of TYPE and PTTL: 128 bytes for a reply and for a bulk string (`MAX_SMALL_REPLY_BYTES`), and
    /// 4 MiB for the sum of the replies of a pipeline.
    pub fn small() -> ReplyCaps {
        ReplyCaps { reply_bytes: MAX_SMALL_REPLY_BYTES, value_bytes: MAX_SMALL_REPLY_BYTES, ..ReplyCaps::control() }
    }

    /// The caps of the replies of a query: `max_result_bytes` plus 65,536 bytes for the sum of the replies of a
    /// pipeline (and thus for each reply), and `max_value_bytes` for each bulk string. A value above
    /// `usize::MAX` on a small platform counts as `usize::MAX`.
    pub fn data(max_result_bytes: u64, max_value_bytes: u64) -> ReplyCaps {
        let to_usize = |v: u64| usize::try_from(v).unwrap_or(usize::MAX);
        let run = to_usize(max_result_bytes).saturating_add(REPLY_MARGIN_BYTES);
        ReplyCaps {
            reply_bytes: run,
            run_bytes: run,
            value_bytes: to_usize(max_value_bytes),
            data: true,
            max_result_bytes,
            max_value_bytes,
        }
    }

    /// The most bytes of one reply: its bytes on the wire plus `REPLY_ITEM_BYTES` for each item.
    pub fn reply_bytes(&self) -> usize {
        self.reply_bytes
    }

    /// The most bytes of the sum of the replies of one pipeline, counted as for [`ReplyCaps::reply_bytes`].
    pub fn run_bytes(&self) -> usize {
        self.run_bytes
    }

    /// The most bytes of one bulk string.
    pub fn value_bytes(&self) -> usize {
        self.value_bytes
    }

    /// True for the caps of a query.
    pub fn is_data(&self) -> bool {
        self.data
    }

    /// The value of the key of the configuration that a [`RedisLimit`] names. It is 0 for control caps.
    pub fn limit_value(&self, limit: RedisLimit) -> u64 {
        match limit {
            RedisLimit::MaxResultBytes => self.max_result_bytes,
            RedisLimit::MaxValueBytes => self.max_value_bytes,
        }
    }

    /// The error of a reply that is above the cap of the reply.
    pub(crate) fn reply_overflow(&self) -> RedisError {
        if self.data {
            RedisError::limit(RedisLimit::MaxResultBytes)
        } else if self.reply_bytes == MAX_SMALL_REPLY_BYTES {
            RedisError::decode("A reply of TYPE or PTTL is larger than 128 bytes.")
        } else {
            RedisError::decode("A reply of the Redis server is larger than 4 MiB.")
        }
    }

    /// The error of a bulk string that is above the cap of a value.
    pub(crate) fn value_overflow(&self) -> RedisError {
        if self.data {
            RedisError::limit(RedisLimit::MaxValueBytes)
        } else if self.value_bytes == MAX_SMALL_REPLY_BYTES {
            RedisError::decode("A value of TYPE is larger than 128 bytes.")
        } else {
            RedisError::decode("A value of the Redis server is larger than 4 MiB.")
        }
    }
}

/// The options of the real client. It builds its connections from them and sets nothing that 8f.4 does not
/// name.
#[derive(Clone)]
pub struct ConnectOptions {
    /// The one host that the client connects to.
    pub host: String,
    /// The port of the host.
    pub port: u16,
    /// The mode of TLS.
    pub tls_mode: RedisTlsMode,
    /// The PEM bytes of the CA certificates: the only trust roots.
    pub tls_ca_pem: Option<Vec<u8>>,
    /// The ACL user of the login.
    pub user: String,
    /// The password of the login.
    pub password: Secret,
    /// The most idle connections of the pool: `max_concurrent` (8f.10).
    pub max_idle: usize,
    /// The time for the connection, TLS and the login (8f.4).
    pub connect_timeout: Duration,
}

impl ConnectOptions {
    /// Takes the options from the settings of a block.
    pub fn from_config(config: &RedisSourceConfig) -> ConnectOptions {
        ConnectOptions {
            host: config.host.clone(),
            port: config.port,
            tls_mode: config.tls_mode,
            tls_ca_pem: config.tls_ca_pem.clone(),
            user: config.user.clone(),
            password: Secret::new(config.password.clone()),
            max_idle: usize::try_from(config.limits.max_concurrent).unwrap_or(usize::MAX),
            connect_timeout: config.limits.connect_timeout,
        }
    }
}

impl fmt::Debug for ConnectOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectOptions")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls_mode", &self.tls_mode)
            .field("tls_ca_pem_bytes", &self.tls_ca_pem.as_ref().map(Vec::len))
            .field("user", &self.user)
            .field("password", &self.password)
            .field("max_idle", &self.max_idle)
            .field("connect_timeout", &self.connect_timeout)
            .finish()
    }
}

/// The narrow client of a Redis source (8f.5, 8f.17). No method writes data.
pub trait RedisClient: Send + Sync {
    /// One connection that is open and logged in. A drop closes it.
    type Conn: Send;

    /// Takes a connection: an idle one of the pool, or a new one that does the TCP connect, TLS and the login
    /// within `connect_timeout` (8f.4, 8f.10).
    fn acquire(&self) -> impl Future<Output = Result<Self::Conn, RedisError>> + Send;

    /// Takes a connection for the probe. The probe waits for a new connection with no bound of its own: the
    /// deadline of the probe bounds it (8f.13). The default is [`RedisClient::acquire`].
    fn acquire_probe(&self) -> impl Future<Output = Result<Self::Conn, RedisError>> + Send {
        self.acquire()
    }

    /// Sends one pipeline of 1 to `MAX_PIPELINE` commands on the connection, and reads one reply for each, in
    /// order, with the caps of 8f.7. An error reply is a value of the result: the other replies still come.
    /// The call has no deadline of its own: the caller bounds it, and a drop of the future closes the
    /// connection for good.
    fn run<'a>(
        &'a self,
        conn: &'a mut Self::Conn,
        commands: &'a [RedisCommand],
        caps: ReplyCaps,
    ) -> impl Future<Output = Result<Vec<Reply>, RedisError>> + Send;

    /// Gives a connection back to the pool after a request. The client keeps it only when it is still clean, and
    /// when no call of [`RedisClient::close_idle`] came after the query took it.
    fn release(&self, conn: Self::Conn);

    /// Closes each idle connection of the pool, and refuses at its release each connection that a query holds
    /// now: the source calls it when its state becomes `misconfigured` (8f.10).
    fn close_idle(&self);
}

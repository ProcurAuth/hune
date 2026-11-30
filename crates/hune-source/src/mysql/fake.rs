// SPDX-License-Identifier: MIT OR Apache-2.0
//! A fake MySQL server for the tests: a tokio TCP server on the loopback address that speaks the part of the
//! client protocol that Hune uses (8e.4 to 8e.13). It records each command.
//!
//! The fake has no TLS. Its login is `mysql_native_password`, and it checks the scramble of the password. It
//! answers the constant statements of `fixed::Fixed` from its [`Script`], and each `COM_STMT_PREPARE` with
//! the first [`Rule`] whose text the SQL holds. Each value goes in the binary form of its column type.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::mysql::auth::scramble_native;
use crate::mysql::fixed::{ISOLATION, SQL_MODE, SQL_SELECT_LIMIT};
use crate::mysql::wire::{self, cap, com, ty};

/// The fixed nonce of the fake: 20 bytes with no NUL.
const NONCE: [u8; 20] = *b"abcdefghijklmnopqrst";

/// One column of an answer of the fake.
#[derive(Debug, Clone)]
pub struct FakeColumn {
    /// The name.
    pub name: String,
    /// The type code (`wire::ty`).
    pub type_code: u8,
    /// The flags (`wire::colflag`).
    pub flags: u16,
    /// The character set id: 45 for text, 63 for binary.
    pub charset: u16,
    /// The length. For `BIT` it is the number of bits.
    pub length: u32,
}

impl FakeColumn {
    fn of(name: &str, type_code: u8, charset: u16) -> FakeColumn {
        FakeColumn { name: name.to_owned(), type_code, flags: 0, charset, length: 20 }
    }

    /// A `BIGINT` column.
    pub fn bigint(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::LONGLONG, wire::CHARSET_BINARY)
    }

    /// An `INT` column.
    pub fn int(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::LONG, wire::CHARSET_BINARY)
    }

    /// A `DOUBLE` column.
    pub fn double(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::DOUBLE, wire::CHARSET_BINARY)
    }

    /// A `DECIMAL` column.
    pub fn decimal(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::NEWDECIMAL, wire::CHARSET_BINARY)
    }

    /// A `VARCHAR` column in `utf8mb4`.
    pub fn text(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::VAR_STRING, u16::from(wire::COLLATION_UTF8MB4_GENERAL_CI))
    }

    /// A `DATETIME` column.
    pub fn datetime(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::DATETIME, wire::CHARSET_BINARY)
    }

    /// A `BLOB` column: the source refuses it (7.67).
    pub fn blob(name: &str) -> FakeColumn {
        FakeColumn::of(name, ty::BLOB, wire::CHARSET_BINARY)
    }
}

/// One value of a row of the fake. The type of its column decides the bytes.
#[derive(Debug, Clone, PartialEq)]
pub enum FakeValue {
    /// NULL.
    Null,
    /// An integer for a column of an integer type.
    Int(i64),
    /// A number for a `DOUBLE` column.
    Double(f64),
    /// The text of a string or `DECIMAL` column.
    Text(String),
    /// A `DATETIME` value: year, month, day, hour, minute, second, microsecond.
    DateTime(u16, u8, u8, u8, u8, u8, u32),
}

/// The answer of the fake to a prepared statement.
#[derive(Debug, Clone)]
pub enum FakeAnswer {
    /// A result set.
    Rows {
        /// The columns.
        columns: Vec<FakeColumn>,
        /// The rows.
        rows: Vec<Vec<FakeValue>>,
    },
    /// An ERR packet to `COM_STMT_PREPARE`.
    PrepareError(u16, String),
    /// An ERR packet to `COM_STMT_EXECUTE`.
    ExecuteError(u16, String),
    /// A prepare OK with this number of parameters, and one column.
    Params(u16),
    /// The columns, then no row and no end: the statement runs until a `KILL QUERY` of its connection, which
    /// gives the error 1317.
    Hang(Vec<FakeColumn>),
    /// An answer 0xFB to `COM_STMT_EXECUTE`: a request for a local file.
    LocalInfile,
    /// The connection closes at `COM_STMT_EXECUTE`.
    CloseAtExecute,
}

/// A rule: the answer for each prepared SQL that holds `contains`.
#[derive(Debug, Clone)]
pub struct Rule {
    /// The part of the SQL text.
    pub contains: String,
    /// The answer.
    pub answer: FakeAnswer,
}

/// What the fake answers.
#[derive(Debug, Clone)]
pub struct Script {
    /// The version text of the handshake.
    pub version: String,
    /// The password that the scramble MUST hold.
    pub password: String,
    /// The eight values of M0. The default is the pins of 8e.5 after the version.
    pub m0: Vec<Option<String>>,
    /// The lines of `SHOW GRANTS`.
    pub grants: Vec<String>,
    /// The lines of `SHOW GRANTS FOR PUBLIC` (MariaDB).
    pub public_grants: Vec<String>,
    /// The databases of `information_schema.SCHEMATA`.
    pub schemata: Vec<String>,
    /// True: the reads of `mysql.user` and of the statements of other sessions pass (a deviant account).
    pub reads_users: bool,
    /// The count of M2.
    pub role_count: String,
    /// The current role of M2.
    pub current_role: Option<String>,
    /// The value of A1.
    pub a1: String,
    /// The value of A2.
    pub a2: String,
    /// The rules of the prepared statements, in order.
    pub rules: Vec<Rule>,
    /// An ERR packet for the `SET SESSION` of the time limit (the code), or `None`.
    pub time_limit_error: Option<u16>,
    /// An ERR packet for each `KILL QUERY` (the code), or `None`. With a code, the fake records no kill.
    pub kill_error: Option<u16>,
    /// True: the fake never answers `COM_RESET_CONNECTION`.
    pub hang_reset: bool,
    /// The identity of the server (`@@server_uuid`, or `@@hostname`). Empty: a text made from the port of the fake.
    pub identity: String,
}

impl Script {
    /// A script for a MySQL 8.4 server with a correct account.
    pub fn mysql(password: &str) -> Script {
        Script::with_version("8.4.3", password)
    }

    /// A script for a MariaDB 11.4 server with a correct account.
    pub fn mariadb(password: &str) -> Script {
        let mut s = Script::with_version("11.4.4-MariaDB-ubu2404", password);
        s.current_role = None;
        s
    }

    fn with_version(version: &str, password: &str) -> Script {
        Script {
            version: version.to_owned(),
            password: password.to_owned(),
            m0: [version, SQL_MODE, "utf8mb4", "utf8mb4", "utf8mb4", "+00:00", "1", SQL_SELECT_LIMIT, ISOLATION]
                .iter()
                .map(|v| Some((*v).to_owned()))
                .collect(),
            grants: vec![
                "GRANT USAGE ON *.* TO `hune`@`%`".to_owned(),
                "GRANT SELECT ON `shop`.* TO `hune`@`%`".to_owned(),
            ],
            public_grants: Vec::new(),
            schemata: vec!["information_schema".to_owned(), "shop".to_owned()],
            reads_users: false,
            role_count: "0".to_owned(),
            current_role: Some("NONE".to_owned()),
            a1: "60000".to_owned(),
            a2: "0".to_owned(),
            rules: Vec::new(),
            time_limit_error: None,
            kill_error: None,
            hang_reset: false,
            identity: String::new(),
        }
    }

    /// Adds a rule.
    pub fn rule(mut self, contains: &str, answer: FakeAnswer) -> Script {
        self.rules.push(Rule { contains: contains.to_owned(), answer });
        self
    }
}

/// One command that the fake received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// A login: the connection id, the user and the database.
    Login(u32, String, String),
    /// A `COM_QUERY` text on a connection.
    Query(u32, String),
    /// A `COM_STMT_PREPARE` text on a connection.
    Prepare(u32, String),
    /// A `COM_STMT_EXECUTE` on a connection.
    Execute(u32),
    /// A `COM_STMT_CLOSE` on a connection.
    Close(u32),
    /// A `COM_RESET_CONNECTION` on a connection.
    Reset(u32),
    /// A `COM_QUIT` on a connection.
    Quit(u32),
}

struct Shared {
    port: u16,
    script: Mutex<Script>,
    seen: Mutex<Vec<Seen>>,
    next_id: AtomicU32,
    /// The connection ids that a `KILL QUERY` named.
    killed: Mutex<Vec<u32>>,
}

/// The fake server. It stops when the value drops.
pub struct FakeMySql {
    addr: SocketAddr,
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

impl Drop for FakeMySql {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeMySql {
    /// Starts the fake on a free port of 127.0.0.1.
    ///
    /// # Panics
    ///
    /// The bind fails.
    pub async fn start(script: Script) -> FakeMySql {
        FakeMySql::start_at(script, "127.0.0.1:0").await
    }

    /// Starts the fake on an address, for example `[::1]:<port>`.
    ///
    /// # Panics
    ///
    /// The bind fails.
    pub async fn start_at(script: Script, addr: &str) -> FakeMySql {
        let listener = TcpListener::bind(addr).await.expect("bind the fake MySQL server");
        let addr = listener.local_addr().expect("the address of the fake");
        let shared = Arc::new(Shared {
            port: addr.port(),
            script: Mutex::new(script),
            seen: Mutex::new(Vec::new()),
            next_id: AtomicU32::new(100),
            killed: Mutex::new(Vec::new()),
        });
        let s = Arc::clone(&shared);
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let s = Arc::clone(&s);
                tokio::spawn(async move {
                    let _ = serve(stream, s).await;
                });
            }
        });
        FakeMySql { addr, shared, task }
    }

    /// Gives the port.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Gives the commands that the fake received, in order.
    pub fn seen(&self) -> Vec<Seen> {
        self.shared.seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Gives the connection ids that a `KILL QUERY` named.
    pub fn killed(&self) -> Vec<u32> {
        self.shared.killed.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Changes the script for the next commands.
    pub fn set_script(&self, script: Script) {
        *self.shared.script.lock().unwrap_or_else(PoisonError::into_inner) = script;
    }

    /// Gives a copy of the script.
    pub fn script(&self) -> Script {
        self.shared.script.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

struct Link {
    stream: TcpStream,
    seq: u8,
}

impl Link {
    async fn read(&mut self) -> std::io::Result<Vec<u8>> {
        let mut h = [0u8; 4];
        self.stream.read_exact(&mut h).await?;
        let len = u32::from_le_bytes([h[0], h[1], h[2], 0]) as usize;
        self.seq = h[3].wrapping_add(1);
        let mut body = vec![0u8; len];
        self.stream.read_exact(&mut body).await?;
        Ok(body)
    }

    async fn write(&mut self, payload: &[u8]) -> std::io::Result<()> {
        let mut out = Vec::with_capacity(payload.len() + 4);
        wire::put_packets(&mut out, &mut self.seq, payload);
        self.stream.write_all(&out).await
    }
}

fn ok_packet(header: u8) -> Vec<u8> {
    vec![header, 0, 0, 2, 0, 0, 0]
}

fn err_packet(code: u16, message: &str) -> Vec<u8> {
    let mut p = vec![0xFF];
    p.extend_from_slice(&code.to_le_bytes());
    p.extend_from_slice(b"#HY000");
    p.extend_from_slice(message.as_bytes());
    p
}

fn lenenc_str(out: &mut Vec<u8>, b: &[u8]) {
    wire::put_lenenc(out, b.len() as u64);
    out.extend_from_slice(b);
}

fn column_packet(c: &FakeColumn) -> Vec<u8> {
    let mut p = Vec::new();
    for part in [&b"def"[..], b"shop", b"t", b"t"] {
        lenenc_str(&mut p, part);
    }
    lenenc_str(&mut p, c.name.as_bytes());
    lenenc_str(&mut p, c.name.as_bytes());
    p.push(0x0c);
    p.extend_from_slice(&c.charset.to_le_bytes());
    p.extend_from_slice(&c.length.to_le_bytes());
    p.push(c.type_code);
    p.extend_from_slice(&c.flags.to_le_bytes());
    p.push(0);
    p.extend_from_slice(&[0, 0]);
    p
}

fn binary_row(columns: &[FakeColumn], row: &[FakeValue]) -> Vec<u8> {
    let mut p = vec![0u8];
    let mut bitmap = vec![0u8; (columns.len() + 9) / 8];
    let mut values = Vec::new();
    for (i, (c, v)) in columns.iter().zip(row).enumerate() {
        match v {
            FakeValue::Null => bitmap[(i + 2) / 8] |= 1 << ((i + 2) % 8),
            FakeValue::Int(n) => match c.type_code {
                ty::TINY => values.push(*n as u8),
                ty::SHORT | ty::YEAR => values.extend_from_slice(&(*n as u16).to_le_bytes()),
                ty::LONG | ty::INT24 => values.extend_from_slice(&(*n as u32).to_le_bytes()),
                _ => values.extend_from_slice(&n.to_le_bytes()),
            },
            FakeValue::Double(x) => values.extend_from_slice(&x.to_le_bytes()),
            FakeValue::Text(t) => lenenc_str(&mut values, t.as_bytes()),
            FakeValue::DateTime(y, mo, d, h, mi, s, us) => {
                values.push(11);
                values.extend_from_slice(&y.to_le_bytes());
                values.extend_from_slice(&[*mo, *d, *h, *mi, *s]);
                values.extend_from_slice(&us.to_le_bytes());
            }
        }
    }
    p.extend_from_slice(&bitmap);
    p.extend_from_slice(&values);
    p
}

fn text_result(name: &str, values: &[Option<String>]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut head = Vec::new();
    wire::put_lenenc(&mut head, values.len() as u64);
    out.push(head);
    for i in 0..values.len() {
        out.push(column_packet(&FakeColumn::text(&format!("{name}{i}"))));
    }
    let mut row = Vec::new();
    for v in values {
        match v {
            None => row.push(0xFB),
            Some(t) => lenenc_str(&mut row, t.as_bytes()),
        }
    }
    out.push(row);
    out.push(ok_packet(0xFE));
    out
}

fn text_lines(lines: &[String]) -> Vec<Vec<u8>> {
    let mut out = vec![vec![1u8], column_packet(&FakeColumn::text("Grants"))];
    for l in lines {
        let mut row = Vec::new();
        lenenc_str(&mut row, l.as_bytes());
        out.push(row);
    }
    out.push(ok_packet(0xFE));
    out
}

fn handshake(version: &str, id: u32) -> Vec<u8> {
    let caps = cap::REQUIRED | cap::CONNECT_WITH_DB | cap::MULTI_RESULTS;
    let mut p = vec![10];
    p.extend_from_slice(version.as_bytes());
    p.push(0);
    p.extend_from_slice(&id.to_le_bytes());
    p.extend_from_slice(&NONCE[..8]);
    p.push(0);
    p.extend_from_slice(&(caps as u16).to_le_bytes());
    p.push(45);
    p.extend_from_slice(&2u16.to_le_bytes());
    p.extend_from_slice(&((caps >> 16) as u16).to_le_bytes());
    p.push(21);
    p.extend_from_slice(&[0; 10]);
    p.extend_from_slice(&NONCE[8..]);
    p.push(0);
    p.extend_from_slice(b"mysql_native_password\0");
    p
}

/// Reads the user, the auth data and the database of a `HandshakeResponse41`.
fn parse_login(p: &[u8]) -> Option<(String, Vec<u8>, String)> {
    let rest = p.get(32..)?;
    let nul = rest.iter().position(|b| *b == 0)?;
    let user = String::from_utf8_lossy(&rest[..nul]).into_owned();
    let rest = &rest[nul + 1..];
    let len = usize::from(*rest.first()?);
    let auth = rest.get(1..1 + len)?.to_vec();
    let rest = &rest[1 + len..];
    let nul = rest.iter().position(|b| *b == 0)?;
    let db = String::from_utf8_lossy(&rest[..nul]).into_owned();
    Some((user, auth, db))
}

async fn serve(stream: TcpStream, shared: Arc<Shared>) -> std::io::Result<()> {
    let id = shared.next_id.fetch_add(1, Ordering::AcqRel);
    let mut link = Link { stream, seq: 0 };
    let script = || shared.script.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let note = |s: Seen| shared.seen.lock().unwrap_or_else(PoisonError::into_inner).push(s);
    link.write(&handshake(&script().version, id)).await?;
    let login = link.read().await?;
    let Some((user, auth, db)) = parse_login(&login) else {
        return link.write(&err_packet(1043, "Bad handshake")).await;
    };
    if auth != scramble_native(script().password.as_bytes(), &NONCE) {
        return link.write(&err_packet(1045, "Access denied for user")).await;
    }
    note(Seen::Login(id, user, db));
    link.write(&ok_packet(0)).await?;
    let mut statements: Vec<(u32, FakeAnswer)> = Vec::new();
    let mut next_stmt = 1u32;
    loop {
        let p = link.read().await?;
        let Some((&command, body)) = p.split_first() else { return Ok(()) };
        let s = script();
        match command {
            com::QUIT => {
                note(Seen::Quit(id));
                return Ok(());
            }
            com::RESET_CONNECTION => {
                note(Seen::Reset(id));
                if s.hang_reset {
                    std::future::pending::<()>().await;
                }
                link.write(&ok_packet(0)).await?;
            }
            com::QUERY => {
                let text = String::from_utf8_lossy(body).into_owned();
                note(Seen::Query(id, text.clone()));
                let packets = query_answer(&shared, &s, &text);
                for packet in packets {
                    link.write(&packet).await?;
                }
            }
            com::STMT_PREPARE => {
                let text = String::from_utf8_lossy(body).into_owned();
                note(Seen::Prepare(id, text.clone()));
                let answer = s.rules.iter().find(|r| text.contains(&r.contains)).map(|r| r.answer.clone());
                let Some(answer) = answer else {
                    link.write(&err_packet(1064, "You have an error in your SQL syntax")).await?;
                    continue;
                };
                let (columns, params) = match &answer {
                    FakeAnswer::PrepareError(code, m) => {
                        link.write(&err_packet(*code, m)).await?;
                        continue;
                    }
                    FakeAnswer::Rows { columns, .. } | FakeAnswer::Hang(columns) => (columns.clone(), 0u16),
                    FakeAnswer::Params(n) => (vec![FakeColumn::int("x")], *n),
                    _ => (vec![FakeColumn::int("x")], 0u16),
                };
                let stmt = next_stmt;
                next_stmt += 1;
                let mut head = vec![0u8];
                head.extend_from_slice(&stmt.to_le_bytes());
                head.extend_from_slice(&(columns.len() as u16).to_le_bytes());
                head.extend_from_slice(&params.to_le_bytes());
                head.push(0);
                head.extend_from_slice(&0u16.to_le_bytes());
                link.write(&head).await?;
                for _ in 0..params {
                    link.write(&column_packet(&FakeColumn::text("?"))).await?;
                }
                for c in &columns {
                    link.write(&column_packet(c)).await?;
                }
                statements.push((stmt, answer));
            }
            com::STMT_EXECUTE => {
                note(Seen::Execute(id));
                let stmt = u32::from_le_bytes(body.get(..4).and_then(|b| b.try_into().ok()).unwrap_or([0; 4]));
                let Some((_, answer)) = statements.iter().find(|(n, _)| *n == stmt).cloned() else {
                    link.write(&err_packet(1243, "Unknown prepared statement handler")).await?;
                    continue;
                };
                match answer {
                    FakeAnswer::Rows { columns, rows } => {
                        let mut head = Vec::new();
                        wire::put_lenenc(&mut head, columns.len() as u64);
                        link.write(&head).await?;
                        for c in &columns {
                            link.write(&column_packet(c)).await?;
                        }
                        for r in &rows {
                            link.write(&binary_row(&columns, r)).await?;
                        }
                        link.write(&ok_packet(0xFE)).await?;
                    }
                    FakeAnswer::ExecuteError(code, m) => link.write(&err_packet(code, &m)).await?,
                    FakeAnswer::Hang(columns) => {
                        let mut head = Vec::new();
                        wire::put_lenenc(&mut head, columns.len() as u64);
                        link.write(&head).await?;
                        for c in &columns {
                            link.write(&column_packet(c)).await?;
                        }
                        loop {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                            if shared.killed.lock().unwrap_or_else(PoisonError::into_inner).contains(&id) {
                                break;
                            }
                        }
                        link.write(&err_packet(1317, "Query execution was interrupted")).await?;
                    }
                    FakeAnswer::LocalInfile => link.write(b"\xFBdata.csv").await?,
                    FakeAnswer::CloseAtExecute => return Ok(()),
                    FakeAnswer::Params(_) | FakeAnswer::PrepareError(..) => {
                        link.write(&err_packet(1210, "Incorrect arguments to EXECUTE")).await?;
                    }
                }
            }
            com::STMT_CLOSE => {
                note(Seen::Close(id));
            }
            _ => link.write(&err_packet(1047, "Unknown command")).await?,
        }
    }
}

fn query_answer(shared: &Shared, s: &Script, text: &str) -> Vec<Vec<u8>> {
    if let Some(n) = text.strip_prefix("KILL QUERY ") {
        if let Some(code) = s.kill_error {
            return vec![err_packet(code, "You are not owner of thread")];
        }
        if let Ok(target) = n.trim().parse::<u32>() {
            shared.killed.lock().unwrap_or_else(PoisonError::into_inner).push(target);
        }
        return vec![ok_packet(0)];
    }
    if text.starts_with("SET SESSION max_execution_time") || text.starts_with("SET SESSION max_statement_time") {
        return vec![match s.time_limit_error {
            Some(code) => err_packet(code, "The time limit failed"),
            None => ok_packet(0),
        }];
    }
    if text.starts_with("SET SESSION ") || text == "START TRANSACTION READ ONLY" || text == "ROLLBACK" {
        return vec![ok_packet(0)];
    }
    if text == "SELECT @@server_uuid" || text == "SELECT @@hostname, @@server_id" {
        let id = if s.identity.is_empty() { format!("fake-{}", shared.port) } else { s.identity.clone() };
        return if text.contains("server_id") {
            text_result("id_", &[Some(id), Some("1".to_owned())])
        } else {
            text_result("id_", &[Some(id)])
        };
    }
    if text.starts_with("SELECT @@version,") {
        return text_result("m0_", &s.m0);
    }
    match text {
        "SHOW GRANTS FOR CURRENT_USER()" => text_lines(&s.grants),
        "SHOW GRANTS FOR PUBLIC" => text_lines(&s.public_grants),
        "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA" => {
            let mut out = vec![vec![1u8], column_packet(&FakeColumn::text("SCHEMA_NAME"))];
            for name in &s.schemata {
                let mut row = Vec::new();
                lenenc_str(&mut row, name.as_bytes());
                out.push(row);
            }
            out.push(ok_packet(0xFE));
            out
        }
        "SELECT 1 FROM mysql.user LIMIT 0" | "SELECT 1 FROM performance_schema.events_statements_history LIMIT 0" => {
            if s.reads_users {
                vec![vec![1u8], column_packet(&FakeColumn::bigint("1")), ok_packet(0xFE)]
            } else {
                vec![err_packet(1142, "SELECT command denied")]
            }
        }
        "SELECT COUNT(*) FROM information_schema.APPLICABLE_ROLES" => text_result("c", &[Some(s.role_count.clone())]),
        "SELECT CURRENT_ROLE()" => text_result("r", std::slice::from_ref(&s.current_role)),
        "SELECT @@global.max_execution_time" | "SELECT @@global.max_statement_time" => {
            text_result("a1_", &[Some(s.a1.clone())])
        }
        "SELECT @@global.local_infile" => text_result("a2_", &[Some(s.a2.clone())]),
        _ => vec![err_packet(1064, "You have an error in your SQL syntax")],
    }
}

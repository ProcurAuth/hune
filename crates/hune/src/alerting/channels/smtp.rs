// SPDX-License-Identifier: MIT OR Apache-2.0
//! The SMTP client of the type `email` (28.8, 33.2): code of Hune with no SMTP crate, and TLS from `rustls`.
//!
//! The client sends these commands only, in this order (28.8 rule 3):
//!
//! 1. `EHLO <domain of from>`;
//! 2. with `tls = "starttls"`: `STARTTLS`, the handshake, then `EHLO <domain of from>` again;
//! 3. `AUTH PLAIN <base64 of NUL user NUL password>`;
//! 4. `MAIL FROM:<from>`, then one `RCPT TO:<address>` for each address of `to`;
//! 5. `DATA`, the message with the dot rule of RFC 5321 section 4.5.2, and the end of the data `.`;
//! 6. `QUIT`.
//!
//! The line rules:
//!
//! - Each command line ends with CRLF and holds no other CR, no LF and no NUL. A command line has at most 512 bytes
//!   with its CRLF, and the line of `AUTH PLAIN` at most 12,288 (RFC 5321 section 4.5.3.1.4, RFC 4954 section 4).
//!   Another line never goes out: the attempt fails with `protocol` before the connection.
//! - Each reply line ends with CRLF and starts with a code of three digits, the first from 2 to 5. A `-` after the code
//!   continues the reply, and a space or the end of the line ends it. Each line of one reply has the same code. A
//!   reply has at most `CHANNEL_RESPONSE_MAX` bytes (28.8 rule 3). Another reply is the class `protocol`.
//! - After the reply `220` to `STARTTLS`, the server sends nothing more before the handshake. Bytes that came after
//!   that reply are the class `protocol`, and Hune sends nothing more: no command crosses the start of TLS.
//! - A server that does not offer `STARTTLS` in its reply to `EHLO` gives the class `tls`, and Hune sends nothing
//!   more (28.8 rule 1).
//!
//! The deadline covers the whole dialogue. After the reply `250` to the end of the data, the result is fixed: `QUIT`
//! and its reply can only use the time that is left, and they never change the result.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use hune_core::kafka::frame::base64_encode;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_rustls::TlsConnector;

use super::{CHANNEL_RESPONSE_MAX, Class};
use crate::config::SmtpTls;

/// The most bytes of a command line with its CRLF (RFC 5321 section 4.5.3.1.4).
const COMMAND_MAX: usize = 512;
/// The most bytes of the line of `AUTH PLAIN` with its CRLF (RFC 4954 section 4).
const AUTH_MAX: usize = 12_288;

/// What one send needs. The message has CRLF line ends (28.8 rules 5 to 7).
pub(crate) struct Job<'a> {
    /// `smtp_host`: the host of the connection and the name of the certificate.
    pub host: &'a str,
    /// `smtp_port`.
    pub port: u16,
    /// `tls`.
    pub tls: SmtpTls,
    /// `user`.
    pub user: &'a str,
    /// `password`.
    pub password: &'a str,
    /// `from`.
    pub from: &'a str,
    /// `to`.
    pub to: &'a [String],
    /// The message of 28.8.
    pub message: &'a str,
}

/// The result of one send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// `Ok` for the reply `250` after the end of the data, else the class of the failure.
    pub result: Result<(), Class>,
    /// The code of the last reply that Hune read: `250` on success, or the reply that ended the attempt.
    pub reply: Option<u16>,
    /// The enhanced status code of RFC 3463 of the reply that ended the attempt (28.9 rule 7), when it has the form
    /// `^[245]\.[0-9]{1,3}\.[0-9]{1,3}$`.
    pub enhanced: Option<String>,
}

/// A plain or a TLS stream.
enum Stream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// One reply: its code and the text of each line after the code and its separator.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    /// The enhanced status code at the start of the text of the first line (RFC 2034), of the closed form of 28.9
    /// rule 7.
    fn enhanced(&self) -> Option<String> {
        let first = self.lines.first()?.split(' ').next()?;
        let mut parts = first.split('.');
        let class = parts.next()?;
        let subject = parts.next()?;
        let detail = parts.next()?;
        let digits = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit());
        (parts.next().is_none()
            && matches!(class, "2" | "4" | "5")
            && digits(subject, 3)
            && digits(detail, 3))
        .then(|| first.to_owned())
    }
}

/// Why the dialogue stopped before its end.
enum Stop {
    /// A failure of a class, with no reply to keep.
    Class(Class),
    /// A reply with a code that the step does not expect.
    Reply(Reply),
    /// The reply to `EHLO` offers no `STARTTLS` (28.8 rule 1): send nothing more.
    NoStarttls,
}

/// The connection and the bytes that it read and did not use yet.
struct Conn {
    stream: Stream,
    buf: Vec<u8>,
}

impl Conn {
    /// Reads one line with its CRLF, and gives it with no CRLF. `used` counts the bytes of the reply, against
    /// `CHANNEL_RESPONSE_MAX`.
    async fn line(&mut self, used: &mut usize) -> Result<Vec<u8>, Stop> {
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                *used += line.len();
                if *used > CHANNEL_RESPONSE_MAX || line.len() < 2 || line[line.len() - 2] != b'\r' {
                    return Err(Stop::Class(Class::Protocol));
                }
                return Ok(line[..line.len() - 2].to_vec());
            }
            if *used + self.buf.len() > CHANNEL_RESPONSE_MAX {
                return Err(Stop::Class(Class::Protocol));
            }
            let mut chunk = [0u8; 4096];
            let n = self.stream.read(&mut chunk).await.map_err(|_| Stop::Class(Class::Protocol))?;
            if n == 0 {
                return Err(Stop::Class(Class::Protocol));
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// Reads one reply (RFC 5321 section 4.2).
    async fn reply(&mut self) -> Result<Reply, Stop> {
        let mut used = 0usize;
        let mut code: Option<u16> = None;
        let mut lines = Vec::new();
        loop {
            let line = self.line(&mut used).await?;
            let head = line.get(..3).ok_or(Stop::Class(Class::Protocol))?;
            if !(b'2'..=b'5').contains(&head[0]) || !head[1..].iter().all(u8::is_ascii_digit) {
                return Err(Stop::Class(Class::Protocol));
            }
            let this = u16::from(head[0] - b'0') * 100 + u16::from(head[1] - b'0') * 10 + u16::from(head[2] - b'0');
            if code.is_some_and(|c| c != this) {
                return Err(Stop::Class(Class::Protocol));
            }
            code = Some(this);
            let (more, text) = match line.get(3) {
                None => (false, &line[3..]),
                Some(b' ') => (false, &line[4..]),
                Some(b'-') => (true, &line[4..]),
                Some(_) => return Err(Stop::Class(Class::Protocol)),
            };
            lines.push(String::from_utf8_lossy(text).into_owned());
            if !more {
                return Ok(Reply { code: this, lines });
            }
        }
    }

    /// Writes bytes and flushes them.
    async fn write(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        self.stream.write_all(bytes).await.map_err(|_| Stop::Class(Class::Protocol))?;
        self.stream.flush().await.map_err(|_| Stop::Class(Class::Protocol))
    }

    /// Sends one command line, checked by the line rules, and reads its reply. The reply must have the code `want`,
    /// or one of the codes of `also`.
    async fn command(&mut self, line: &str, want: u16, also: &[u16]) -> Result<Reply, Stop> {
        let wire = command_line(line)?;
        self.write(wire.as_bytes()).await?;
        let reply = self.reply().await?;
        if reply.code == want || also.contains(&reply.code) { Ok(reply) } else { Err(Stop::Reply(reply)) }
    }
}

/// A command line with its CRLF, after the line rules: no CR, LF or NUL, and the bound of its length.
fn command_line(line: &str) -> Result<String, Stop> {
    let max = if line.starts_with("AUTH ") { AUTH_MAX } else { COMMAND_MAX };
    if line.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) || line.len() + 2 > max {
        return Err(Stop::Class(Class::Protocol));
    }
    Ok(format!("{line}\r\n"))
}

/// The data of the message with the dot rule (RFC 5321 section 4.5.2), the CRLF at its end, and the end of the data.
fn data_block(message: &str) -> String {
    let mut out = String::with_capacity(message.len() + 8);
    for line in message.split_inclusive("\r\n") {
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line);
    }
    if !out.ends_with("\r\n") {
        out.push_str("\r\n");
    }
    out.push_str(".\r\n");
    out
}

/// Tells if the reply to `EHLO` offers `STARTTLS`: a line after the first one whose keyword is `STARTTLS`.
fn offers_starttls(ehlo: &Reply) -> bool {
    ehlo.lines.iter().skip(1).any(|l| l.split(' ').next().is_some_and(|k| k.eq_ignore_ascii_case("STARTTLS")))
}

/// The dialogue up to the reply to the end of the data. The connection goes into `slot` as soon as it exists, so the
/// caller can send `QUIT` after the result.
async fn dialogue(job: &Job<'_>, connector: &TlsConnector, slot: &mut Option<Conn>) -> Result<(), Stop> {
    let domain = hune_core::alert::message::domain_of(job.from);
    // The lines go through the line rules before the connection: a bad line never sends a first byte.
    let auth = format!("AUTH PLAIN {}", base64_encode(format!("\0{}\0{}", job.user, job.password).as_bytes()));
    command_line(&auth)?;
    command_line(&format!("EHLO {domain}"))?;
    command_line(&format!("MAIL FROM:<{}>", job.from))?;
    for to in job.to {
        command_line(&format!("RCPT TO:<{to}>"))?;
    }
    let tcp = super::http::tcp(job.host, job.port).await.map_err(Stop::Class)?;
    let stream = match job.tls {
        SmtpTls::Implicit => {
            Stream::Tls(Box::new(super::http::tls(connector, job.host, tcp).await.map_err(Stop::Class)?))
        }
        SmtpTls::Starttls => Stream::Plain(tcp),
    };
    let conn = slot.insert(Conn { stream, buf: Vec::new() });
    let greeting = conn.reply().await?;
    if greeting.code != 220 {
        return Err(Stop::Reply(greeting));
    }
    let ehlo = conn.command(&format!("EHLO {domain}"), 250, &[]).await?;
    if job.tls == SmtpTls::Starttls {
        if !offers_starttls(&ehlo) {
            return Err(Stop::NoStarttls);
        }
        conn.command("STARTTLS", 220, &[]).await?;
        if !conn.buf.is_empty() {
            return Err(Stop::Class(Class::Protocol));
        }
        let Some(Conn { stream: Stream::Plain(tcp), .. }) = slot.take() else {
            return Err(Stop::Class(Class::Protocol));
        };
        let tls = super::http::tls(connector, job.host, tcp).await.map_err(Stop::Class)?;
        let conn = slot.insert(Conn { stream: Stream::Tls(Box::new(tls)), buf: Vec::new() });
        conn.command(&format!("EHLO {domain}"), 250, &[]).await?;
    }
    let conn = slot.as_mut().ok_or(Stop::Class(Class::Protocol))?;
    conn.command(&auth, 235, &[]).await?;
    conn.command(&format!("MAIL FROM:<{}>", job.from), 250, &[]).await?;
    for to in job.to {
        // A refusal of one address stops the attempt before `DATA` (28.8 rule 4).
        conn.command(&format!("RCPT TO:<{to}>"), 250, &[251]).await?;
    }
    conn.command("DATA", 354, &[]).await?;
    conn.write(data_block(job.message).as_bytes()).await?;
    let end = conn.reply().await?;
    if end.code == 250 { Ok(()) } else { Err(Stop::Reply(end)) }
}

/// Sends one message, with the deadline `deadline` for the whole dialogue (28.2 rule 5). The connector holds the roots
/// of `alerting.ca_file`.
pub(crate) async fn send(job: &Job<'_>, connector: &TlsConnector, deadline: Instant) -> Outcome {
    let mut slot: Option<Conn> = None;
    let result = tokio::time::timeout_at(deadline, dialogue(job, connector, &mut slot)).await;
    let (outcome, quit) = match result {
        Err(_) => (Outcome { result: Err(Class::Timeout), reply: None, enhanced: None }, false),
        Ok(Ok(())) => (Outcome { result: Ok(()), reply: Some(250), enhanced: None }, true),
        Ok(Err(Stop::Class(class))) => (Outcome { result: Err(class), reply: None, enhanced: None }, false),
        Ok(Err(Stop::NoStarttls)) => (Outcome { result: Err(Class::Tls), reply: None, enhanced: None }, false),
        Ok(Err(Stop::Reply(r))) => {
            let class = if r.code >= 400 { Class::Smtp } else { Class::Protocol };
            (Outcome { result: Err(class), reply: Some(r.code), enhanced: r.enhanced() }, true)
        }
    };
    if quit && let Some(mut conn) = slot {
        let _ = tokio::time::timeout_at(deadline, async {
            conn.write(b"QUIT\r\n").await?;
            conn.reply().await?;
            let _ = conn.stream.shutdown().await;
            Ok::<(), Stop>(())
        })
        .await;
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_follows_the_line_rules() {
        assert_eq!(command_line("EHLO example.org").ok(), Some("EHLO example.org\r\n".to_owned()));
        assert!(command_line("RCPT TO:<a@b>\r\nDATA").is_err());
        assert!(command_line("MAIL FROM:<a\0@b>").is_err());
        // 5 + 506 + 2 = 513 bytes with the CRLF: one byte above the bound.
        assert!(command_line(&format!("EHLO {}", "a".repeat(506))).is_err());
        assert!(command_line(&format!("EHLO {}", "a".repeat(505))).is_ok());
        assert!(command_line(&format!("AUTH PLAIN {}", "A".repeat(12_000))).is_ok());
        assert!(command_line(&format!("AUTH PLAIN {}", "A".repeat(12_277))).is_err());
    }

    #[test]
    fn the_data_block_has_the_dot_rule_and_the_end_of_the_data() {
        assert_eq!(data_block("a\r\n.b\r\n"), "a\r\n..b\r\n.\r\n");
        assert_eq!(data_block(".\r\n"), "..\r\n.\r\n");
        assert_eq!(data_block("a"), "a\r\n.\r\n");
    }

    #[test]
    fn the_enhanced_code_has_the_closed_form() {
        let r = |t: &str| Reply { code: 550, lines: vec![t.to_owned()] };
        assert_eq!(r("5.1.1 No such user").enhanced().as_deref(), Some("5.1.1"));
        assert_eq!(r("4.7.0").enhanced().as_deref(), Some("4.7.0"));
        assert_eq!(r("3.1.1 x").enhanced(), None);
        assert_eq!(r("5.1234.1 x").enhanced(), None);
        assert_eq!(r("5.1.1.1 x").enhanced(), None);
        assert_eq!(r("No such user").enhanced(), None);
        assert_eq!(Reply { code: 550, lines: Vec::new() }.enhanced(), None);
    }

    #[test]
    fn starttls_is_a_keyword_after_the_first_line() {
        let r = |lines: &[&str]| Reply { code: 250, lines: lines.iter().map(|s| (*s).to_owned()).collect() };
        assert!(offers_starttls(&r(&["smtp.example.org", "PIPELINING", "starttls"])));
        assert!(!offers_starttls(&r(&["STARTTLS"])));
        assert!(!offers_starttls(&r(&["smtp.example.org", "X-STARTTLS"])));
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! The probe of a MySQL source (8e.13): the checks M0 to M2 and the advice A1 and A2.
//!
//! The probe opens its own session with the rules of 8e.4 and 8e.5, so the setup runs M0. It then runs the
//! constant statements of M1, M2, A1 and A2. The first failure gives the state and the reason, and the later
//! checks do not run. The reason names the check and, for M1, the number of the line: never the text of a
//! grant, which can hold the hash of a password.

use std::time::Duration;

use crate::mysql::conn::{Conn, ConnError, Reply};
use crate::mysql::fixed::Fixed;
use crate::mysql::grants;
use crate::mysql::session::{OpenError, open_error};
use crate::mysql::version::Product;
use crate::types::SourceState;

/// The time of a whole probe above `connect_timeout` (8e.13).
pub(crate) const PROBE_EXTRA: Duration = Duration::from_secs(10);

/// The result of the checks that ran on an open session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Each mandatory check passed. The list holds the advice checks that failed: `A1`, `A2`.
    Up(Vec<&'static str>),
    /// A mandatory check failed, or a statement of the probe failed with an error that is not of the class 503.
    Misconfigured(String),
    /// The link failed, or the server is busy or going down.
    Down(String),
}

/// The error numbers of the class 503 in a statement of the probe (8e.9).
const UNAVAILABLE: [u16; 6] = [1040, 1203, 1226, 1053, 1927, 1290];

fn statement_fault(check: &str, e: &ConnError) -> Verdict {
    match e {
        ConnError::Lost(_) => Verdict::Down(format!("{check}: the connection failed during the probe.")),
        ConnError::Server(s) if UNAVAILABLE.contains(&s.code) => {
            Verdict::Down(format!("{check}: the server gave the error {} to the probe.", s.code))
        }
        ConnError::Server(s) => Verdict::Misconfigured(format!("{check}: the server gave the error {}.", s.code)),
        _ => match open_error(e) {
            OpenError::Unavailable(m) => Verdict::Down(format!("{check}: {m}")),
            OpenError::Misconfigured(m) => Verdict::Misconfigured(format!("{check}: {m}")),
        },
    }
}

async fn rows(conn: &mut Conn, f: Fixed, check: &'static str) -> Result<Vec<Vec<Option<Vec<u8>>>>, Verdict> {
    match conn.run_fixed(f).await {
        Ok(Reply::Rows(t)) => Ok(t.rows),
        Ok(Reply::Ok) => Err(Verdict::Misconfigured(format!("{check}: the statement gave no result set."))),
        Err(e) => Err(statement_fault(check, &e)),
    }
}

/// The text of the first value of the only row, or `None` for NULL.
fn single(rows: &[Vec<Option<Vec<u8>>>]) -> Result<Option<String>, ()> {
    match rows {
        [row] if row.len() == 1 => Ok(row[0].as_ref().map(|b| String::from_utf8_lossy(b).into_owned())),
        _ => Err(()),
    }
}

/// Checks M2 from the count of the applicable roles and the current role (8e.13).
pub(crate) fn check_m2(product: Product, count: Option<&str>, role: Option<&str>) -> Result<(), &'static str> {
    if count != Some("0") {
        return Err("M2: the account has a role");
    }
    let no_role = match product {
        Product::MySql => role == Some("NONE"),
        Product::MariaDb => role.is_none(),
    };
    if no_role { Ok(()) } else { Err("M2: the account has an active role") }
}

/// Tells if the advice A1 fails: the global time limit of the server is 0.
pub(crate) fn a1_fails(value: Option<&str>) -> bool {
    value.and_then(|v| v.trim().parse::<f64>().ok()).is_some_and(|x| x == 0.0)
}

/// Tells if the advice A2 fails: `local_infile` is on.
pub(crate) fn a2_fails(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "ON" | "on"))
}

/// Runs M1, M2, A1 and A2 on the open session of the probe.
pub(crate) async fn run_checks(conn: &mut Conn, product: Product) -> Verdict {
    match checks(conn, product).await {
        Ok(advice) => Verdict::Up(advice),
        Err(v) => v,
    }
}

async fn checks(conn: &mut Conn, product: Product) -> Result<Vec<&'static str>, Verdict> {
    let lines = rows(conn, Fixed::M1, "M1").await?;
    let mut texts = Vec::with_capacity(lines.len());
    for row in &lines {
        match row.as_slice() {
            [Some(b)] => texts.push(b.as_slice()),
            _ => return Err(Verdict::Misconfigured("M1: a line of SHOW GRANTS has another shape.".to_owned())),
        }
    }
    if texts.is_empty() {
        return Err(Verdict::Misconfigured("M1: SHOW GRANTS gave no line.".to_owned()));
    }
    if let Err((line, reason)) = grants::check_lines(texts) {
        return Err(Verdict::Misconfigured(format!("M1: line {line}: {reason}.")));
    }
    // MariaDB: the grants of `PUBLIC` apply to each account, and `SHOW GRANTS FOR CURRENT_USER()` does not list them.
    if product == Product::MariaDb && !rows(conn, Fixed::M1Public, "M1").await?.is_empty() {
        return Err(Verdict::Misconfigured(
            "M1: the pseudo-role PUBLIC has a grant, which applies to each account.".to_owned(),
        ));
    }
    let bad_shape = |c: &str| Verdict::Misconfigured(format!("{c}: the statement gave another shape."));
    let count = single(&rows(conn, Fixed::M2Count, "M2").await?).map_err(|()| bad_shape("M2"))?;
    let role = single(&rows(conn, Fixed::M2Role, "M2").await?).map_err(|()| bad_shape("M2"))?;
    check_m2(product, count.as_deref(), role.as_deref()).map_err(|m| Verdict::Misconfigured(format!("{m}.")))?;
    let mut advice = Vec::new();
    let a1 = single(&rows(conn, Fixed::A1(product), "A1").await?).map_err(|()| bad_shape("A1"))?;
    if a1_fails(a1.as_deref()) {
        advice.push("A1");
    }
    let a2 = single(&rows(conn, Fixed::A2, "A2").await?).map_err(|()| bad_shape("A2"))?;
    if a2_fails(a2.as_deref()) {
        advice.push("A2");
    }
    Ok(advice)
}

/// The state of a verdict, with the rule that a fault never leaves `misconfigured` (8e.13).
pub(crate) fn state_of(previous: SourceState, v: &Verdict) -> SourceState {
    match v {
        Verdict::Up(_) => SourceState::Up,
        Verdict::Misconfigured(_) => SourceState::Misconfigured,
        Verdict::Down(_) if previous == SourceState::Misconfigured => SourceState::Misconfigured,
        Verdict::Down(_) => SourceState::Down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mysql::wire::ServerError;

    #[test]
    fn m2_reads_the_two_products() {
        assert_eq!(check_m2(Product::MySql, Some("0"), Some("NONE")), Ok(()));
        assert_eq!(check_m2(Product::MariaDb, Some("0"), None), Ok(()));
        assert!(check_m2(Product::MySql, Some("1"), Some("NONE")).is_err());
        assert!(check_m2(Product::MySql, Some("0"), Some("`r`@`%`")).is_err());
        assert!(check_m2(Product::MariaDb, Some("0"), Some("r")).is_err());
        assert!(check_m2(Product::MySql, None, Some("NONE")).is_err());
    }

    #[test]
    fn the_advice_reads_the_measured_values() {
        assert!(a1_fails(Some("0")));
        assert!(a1_fails(Some("0.000000")));
        assert!(!a1_fails(Some("60000")));
        assert!(!a1_fails(Some("60.000000")));
        assert!(a2_fails(Some("1")) && a2_fails(Some("ON")));
        assert!(!a2_fails(Some("0")) && !a2_fails(Some("OFF")));
    }

    #[test]
    fn a_fault_never_leaves_misconfigured() {
        let down = Verdict::Down("x".to_owned());
        assert_eq!(state_of(SourceState::Misconfigured, &down), SourceState::Misconfigured);
        assert_eq!(state_of(SourceState::Up, &down), SourceState::Down);
        assert_eq!(state_of(SourceState::Misconfigured, &Verdict::Up(vec![])), SourceState::Up);
    }

    #[test]
    fn a_statement_error_maps_to_its_state() {
        let s = |code| ConnError::Server(ServerError { code, state: "HY000".to_owned(), message: "secret".to_owned() });
        assert!(matches!(statement_fault("M1", &s(1040)), Verdict::Down(_)));
        let Verdict::Misconfigured(m) = statement_fault("M1", &s(1142)) else { panic!("misconfigured") };
        assert!(m.starts_with("M1") && !m.contains("secret"));
        assert!(matches!(statement_fault("M1", &ConnError::Lost("x".to_owned())), Verdict::Down(_)));
    }
}

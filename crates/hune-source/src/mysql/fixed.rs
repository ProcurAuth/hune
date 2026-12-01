// SPDX-License-Identifier: MIT OR Apache-2.0
//! The constant texts of `COM_QUERY` (8e.6, 8e.13).
//!
//! This file is the only way to `COM_QUERY`. No function of the client sends a text of a caller by
//! `COM_QUERY`. Each text is one value of the closed enum [`Fixed`]. The integers that a text holds
//! (the time limit and the connection id to kill) are numbers that Hune writes. The SQL of a query goes by
//! `COM_STMT_PREPARE` only.
//!
//! A policy check reads this file and the list of the command bytes (8e.17, 16.18).

use crate::mysql::version::Product;
use crate::mysql::wire::{self, com};

/// The value of `sql_mode` of a session (8e.5): the default of MySQL 8.4.
pub(crate) const SQL_MODE: &str = "ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION";

/// The value of `sql_select_limit` of a session: the largest value (8e.5).
pub(crate) const SQL_SELECT_LIMIT: &str = "18446744073709551615";

/// The isolation of a session (8e.5). With `SERIALIZABLE`, InnoDB reads each row of a transaction with a lock, so the
/// session never takes the global value.
pub(crate) const ISOLATION: &str = "REPEATABLE-READ";

/// One text that Hune sends by `COM_QUERY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fixed {
    /// The `SET SESSION` statement of the pins (8e.5).
    SessionPins,
    /// The time limit of one query, in whole seconds (8e.6).
    TimeLimit {
        /// The product decides the variable and the unit.
        product: Product,
        /// The effective `max_execution_time` in whole seconds.
        seconds: u64,
    },
    /// The start of each query.
    StartReadOnly,
    /// The end of each query.
    Rollback,
    /// The cancel of the statement of another connection (8e.8).
    KillQuery {
        /// The connection id of the handshake.
        id: u32,
    },
    /// The check M0 and the read back of the pins (8e.13).
    M0,
    /// The check M1: the grants of the account.
    M1,
    /// The check M1 on MariaDB, second statement: the grants of the pseudo-role `PUBLIC`, which apply to each account.
    M1Public,
    /// The check M1: the databases where the account has a right, whatever grant gives it.
    M1Schemata,
    /// The check M1: a read of `mysql.user`, which MUST fail.
    M1ReadUsers,
    /// The check M1: a read of the statements of other sessions, which MUST fail.
    M1ReadStatements,
    /// The identity of the server, read on each connection: a kill goes only to the server of its query (8e.8).
    Identity(Product),
    /// The check M2, first statement: the number of applicable roles.
    M2Count,
    /// The check M2, second statement: the current role.
    M2Role,
    /// The advice A1: the global time limit.
    A1(Product),
    /// The advice A2: `local_infile`.
    A2,
}

impl Fixed {
    /// Gives the text. It holds no data of a caller.
    pub(crate) fn text(&self) -> String {
        match self {
            Fixed::SessionPins => format!(
                "SET SESSION sql_mode = '{SQL_MODE}', character_set_client = utf8mb4, \
                 character_set_connection = utf8mb4, character_set_results = utf8mb4, time_zone = '+00:00', \
                 transaction_read_only = ON, sql_select_limit = {SQL_SELECT_LIMIT}, \
                 transaction_isolation = '{ISOLATION}'"
            ),
            Fixed::TimeLimit { product: Product::MySql, seconds } => {
                format!("SET SESSION max_execution_time = {}", seconds.saturating_mul(1000))
            }
            Fixed::TimeLimit { product: Product::MariaDb, seconds } => {
                format!("SET SESSION max_statement_time = {seconds}")
            }
            Fixed::StartReadOnly => "START TRANSACTION READ ONLY".to_owned(),
            Fixed::Rollback => "ROLLBACK".to_owned(),
            Fixed::KillQuery { id } => format!("KILL QUERY {id}"),
            Fixed::M0 => "SELECT @@version, @@sql_mode, @@character_set_client, @@character_set_connection, \
                          @@character_set_results, @@time_zone, @@transaction_read_only, @@sql_select_limit, \
                          @@transaction_isolation"
                .to_owned(),
            Fixed::M1 => "SHOW GRANTS FOR CURRENT_USER()".to_owned(),
            Fixed::M1Public => "SHOW GRANTS FOR PUBLIC".to_owned(),
            Fixed::M1Schemata => "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA".to_owned(),
            Fixed::M1ReadUsers => "SELECT 1 FROM mysql.user LIMIT 0".to_owned(),
            Fixed::M1ReadStatements => "SELECT 1 FROM performance_schema.events_statements_history LIMIT 0".to_owned(),
            Fixed::Identity(Product::MySql) => "SELECT @@server_uuid".to_owned(),
            Fixed::Identity(Product::MariaDb) => "SELECT @@hostname, @@server_id".to_owned(),
            Fixed::M2Count => "SELECT COUNT(*) FROM information_schema.APPLICABLE_ROLES".to_owned(),
            Fixed::M2Role => "SELECT CURRENT_ROLE()".to_owned(),
            Fixed::A1(Product::MySql) => "SELECT @@global.max_execution_time".to_owned(),
            Fixed::A1(Product::MariaDb) => "SELECT @@global.max_statement_time".to_owned(),
            Fixed::A2 => "SELECT @@global.local_infile".to_owned(),
        }
    }

    /// Gives the payload of the `COM_QUERY` packet. This is the only call of `com_text` with `com::QUERY`.
    pub(crate) fn payload(&self) -> Vec<u8> {
        wire::com_text(com::QUERY, &self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_are_the_texts_of_the_specification() {
        assert_eq!(Fixed::StartReadOnly.text(), "START TRANSACTION READ ONLY");
        assert_eq!(Fixed::Rollback.text(), "ROLLBACK");
        assert_eq!(Fixed::KillQuery { id: 42 }.text(), "KILL QUERY 42");
        assert_eq!(
            Fixed::TimeLimit { product: Product::MySql, seconds: 60 }.text(),
            "SET SESSION max_execution_time = 60000"
        );
        assert_eq!(
            Fixed::TimeLimit { product: Product::MariaDb, seconds: 60 }.text(),
            "SET SESSION max_statement_time = 60"
        );
        assert_eq!(Fixed::M1.text(), "SHOW GRANTS FOR CURRENT_USER()");
        assert_eq!(Fixed::M2Count.text(), "SELECT COUNT(*) FROM information_schema.APPLICABLE_ROLES");
        assert_eq!(Fixed::M2Role.text(), "SELECT CURRENT_ROLE()");
        assert_eq!(Fixed::A1(Product::MySql).text(), "SELECT @@global.max_execution_time");
        assert_eq!(Fixed::A1(Product::MariaDb).text(), "SELECT @@global.max_statement_time");
        assert_eq!(Fixed::A2.text(), "SELECT @@global.local_infile");
        let pins = Fixed::SessionPins.text();
        for part in [
            "sql_mode = 'ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION'",
            "character_set_client = utf8mb4",
            "character_set_connection = utf8mb4",
            "character_set_results = utf8mb4",
            "time_zone = '+00:00'",
            "transaction_read_only = ON",
            "sql_select_limit = 18446744073709551615",
            "transaction_isolation = 'REPEATABLE-READ'",
        ] {
            assert!(pins.contains(part), "{part}");
        }
        assert!(pins.starts_with("SET SESSION "));
        let m0 = Fixed::M0.text();
        for part in [
            "@@version",
            "@@sql_mode",
            "@@character_set_client",
            "@@time_zone",
            "@@transaction_read_only",
            "@@sql_select_limit",
            "@@transaction_isolation",
        ] {
            assert!(m0.contains(part), "{part}");
        }
    }

    #[test]
    fn the_payload_starts_with_the_command_byte_and_a_text_has_no_semicolon() {
        let all = [
            Fixed::SessionPins,
            Fixed::TimeLimit { product: Product::MySql, seconds: 1 },
            Fixed::TimeLimit { product: Product::MariaDb, seconds: u64::MAX },
            Fixed::StartReadOnly,
            Fixed::Rollback,
            Fixed::KillQuery { id: u32::MAX },
            Fixed::M0,
            Fixed::M1,
            Fixed::M2Count,
            Fixed::M2Role,
            Fixed::A1(Product::MySql),
            Fixed::A1(Product::MariaDb),
            Fixed::A2,
        ];
        for f in all {
            let p = f.payload();
            assert_eq!(p[0], com::QUERY);
            assert_eq!(&p[1..], f.text().as_bytes());
            assert!(!f.text().contains(';'), "{f:?}");
            assert!(f.text().is_ascii());
        }
        // An overflow of the unit saturates: the text stays a number.
        assert_eq!(
            Fixed::TimeLimit { product: Product::MySql, seconds: u64::MAX }.text(),
            format!("SET SESSION max_execution_time = {}", u64::MAX)
        );
    }
}

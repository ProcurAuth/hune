// SPDX-License-Identifier: MIT OR Apache-2.0
//! The product and the version of a server (8e.4, 8e.15).
//!
//! The handshake gives a version text. A text that holds `-MariaDB` is MariaDB, and the text can start with
//! the prefix `5.5.5-` (a compatibility mark of the protocol). Else the server is MySQL. The check M0 reads
//! `@@version` and applies the same rules.
//!
//! The form of the text is closed. MySQL: three numbers, then nothing or a hyphen and a suffix of the
//! characters `0-9`, `A-Z`, `a-z`, `.`, `_`, `+`, `~` and `-`. A suffix with `TiDB` in it is not MySQL.
//! MariaDB: the same, and the suffix starts with `-MariaDB`. Another form never passes, so a product of the
//! same protocol with other rules cannot pass (8e.15).
//!
//! Supported: MySQL 8.4 and later, MariaDB 11.4 and later. MySQL uses calendar versions from 26.7, so the
//! major number is any number from 8 up.

use std::fmt;

/// The product of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Product {
    /// MySQL, with the Innovation and LTS releases.
    MySql,
    /// MariaDB.
    MariaDb,
}

impl Product {
    /// Gives the name for a log detail and a test.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Product::MySql => "mysql",
            Product::MariaDb => "mariadb",
        }
    }
}

/// A version that the client accepts as a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    /// The product.
    pub product: Product,
    /// The major number.
    pub major: u32,
    /// The minor number.
    pub minor: u32,
    /// The patch number.
    pub patch: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Why a version text does not pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VersionError {
    /// The text has not the form of MySQL or of MariaDB.
    Form,
    /// The version is below the oldest supported release.
    TooOld(Version),
}

/// The oldest supported MySQL release (8e.15).
const OLDEST_MYSQL: (u32, u32) = (8, 4);
/// The oldest supported MariaDB release (8e.15).
const OLDEST_MARIADB: (u32, u32) = (11, 4);

/// Cleans a version text of the server for a log detail: safe characters only, 64 bytes at most.
pub(crate) fn clean_text(text: &str) -> String {
    text.chars()
        .take(64)
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '~' | '-') { c } else { '?' })
        .collect()
}

fn number(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Splits `a.b.c` and the suffix that follows the third number.
fn split(text: &str) -> Option<((u32, u32, u32), &str)> {
    let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len());
    let (nums, suffix) = text.split_at(end);
    let mut it = nums.split('.');
    let (a, b, c) = (number(it.next()?)?, number(it.next()?)?, number(it.next()?)?);
    if it.next().is_some() {
        return None;
    }
    Some(((a, b, c), suffix))
}

fn suffix_chars_ok(suffix: &str) -> bool {
    suffix.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'~' | b'-'))
}

/// Reads the version text of a server.
///
/// # Errors
///
/// [`VersionError::Form`] for a text of another form, [`VersionError::TooOld`] for a version below the
/// oldest supported release.
pub(crate) fn parse(text: &str) -> Result<Version, VersionError> {
    // A text that names MariaDB anywhere MUST have the form of MariaDB: this closes a name such as `-NotMariaDB`.
    let version = if text.to_ascii_lowercase().contains("mariadb") {
        let body = text.strip_prefix("5.5.5-").unwrap_or(text);
        let ((major, minor, patch), suffix) = split(body).ok_or(VersionError::Form)?;
        if !suffix.starts_with("-MariaDB") || !suffix_chars_ok(suffix) {
            return Err(VersionError::Form);
        }
        Version { product: Product::MariaDb, major, minor, patch }
    } else {
        let ((major, minor, patch), suffix) = split(text).ok_or(VersionError::Form)?;
        let ok = suffix.is_empty()
            || (suffix.starts_with('-')
                && suffix.len() > 1
                && suffix_chars_ok(suffix)
                && !suffix.to_ascii_lowercase().contains("tidb"));
        if !ok {
            return Err(VersionError::Form);
        }
        // MySQL has the sequential versions up to 9 and the calendar versions from 26 (8e.15): no other major exists.
        if (10..26).contains(&major) {
            return Err(VersionError::Form);
        }
        Version { product: Product::MySql, major, minor, patch }
    };
    let oldest = match version.product {
        Product::MySql => OLDEST_MYSQL,
        Product::MariaDb => OLDEST_MARIADB,
    };
    if (version.major, version.minor) < oldest {
        return Err(VersionError::TooOld(version));
    }
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Version {
        parse(text).unwrap_or_else(|e| panic!("{text}: {e:?}"))
    }

    #[test]
    fn the_texts_of_my16_that_pass() {
        assert_eq!(ok("8.4.13"), Version { product: Product::MySql, major: 8, minor: 4, patch: 13 });
        assert_eq!(ok("9.7.4").product, Product::MySql);
        assert_eq!(ok("26.10.0"), Version { product: Product::MySql, major: 26, minor: 10, patch: 0 });
        let m = ok("11.4.14-MariaDB-ubu2404");
        assert_eq!((m.product, m.major, m.minor, m.patch), (Product::MariaDb, 11, 4, 14));
        assert_eq!(ok("11.8.10-MariaDB-ubu2404").minor, 8);
        assert_eq!(ok("12.3.5-MariaDB").major, 12);
        assert_eq!(ok("13.1.0-MariaDB-log").product, Product::MariaDb);
        // The prefix of the compatibility mark with a version that is new enough.
        assert_eq!(ok("5.5.5-11.4.14-MariaDB").major, 11);
        assert_eq!(ok("8.4.13-0ubuntu0.24.04.1").product, Product::MySql);
        assert_eq!(ok("8.4.13-log").patch, 13);
    }

    #[test]
    fn the_texts_of_my16_that_do_not_pass() {
        for old in ["5.7.44", "8.0.40", "8.3.0"] {
            assert!(matches!(parse(old), Err(VersionError::TooOld(v)) if v.product == Product::MySql), "{old}");
        }
        for old in ["10.11.9-MariaDB", "5.5.5-10.6.20-MariaDB", "11.3.2-MariaDB"] {
            assert!(matches!(parse(old), Err(VersionError::TooOld(v)) if v.product == Product::MariaDb), "{old}");
        }
        // TiDB has the form of MySQL 8.0.11 and a suffix of its own.
        assert!(parse("8.0.11-TiDB-v7.5.0").is_err());
        assert_eq!(parse("9.0.0-TiDB-v8.5.0"), Err(VersionError::Form));
    }

    #[test]
    fn a_text_of_another_form_never_passes() {
        for bad in [
            "",
            "8",
            "8.4",
            "8.4.",
            "8.4.13.1",
            "x.4.13",
            "8.4.13 ",
            " 8.4.13",
            "8.4.13-",
            "8.4.13_x",
            "8.4.13/x",
            "8.4.13-a b",
            "8.4.13\n",
            "-MariaDB",
            "11.4.14-MariaDB x",
            "11.4.14-NotMariaDB",
            "99999.4.13",
            "8.4.13-\u{e9}",
            "11.4.14-MariaDB\n",
            "5.5.5-5.5.5-MariaDB",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        // A MariaDB text must start with the version, then `-MariaDB`.
        assert_eq!(parse("11.4.14-x-MariaDB"), Err(VersionError::Form));
    }

    #[test]
    fn a_text_for_a_log_is_clean_and_short() {
        assert_eq!(clean_text("8.4.13-log"), "8.4.13-log");
        assert_eq!(clean_text("a b\"c\n"), "a?b?c?");
        assert_eq!(clean_text(&"x".repeat(200)).len(), 64);
        assert_eq!(Product::MariaDb.as_str(), "mariadb");
        assert_eq!(ok("8.4.13").to_string(), "8.4.13");
    }
}

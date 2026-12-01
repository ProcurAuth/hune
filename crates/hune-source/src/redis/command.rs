// SPDX-License-Identifier: MIT OR Apache-2.0
//! The closed list of commands that Hune sends to a Redis, KeyDB or Valkey server (8f.5, 8f.17).
//!
//! The enum [`RedisCommand`] has one variant for each row of the table of 8f.5. No other command exists in
//! the code. A key is a `Key` of `hune_core::redis`: only the check of 7.83 makes one, so a command can name
//! no key outside the list `keys`. The text of an author is never a command name.
//!
//! [`COMMAND_NAMES`] holds the 14 command names, in the order of the table of 8f.5. A name with a
//! subcommand has one text with a space, for example `SLOWLOG GET`. The encoder writes the two words as two
//! bulk strings. The policy check of 16.18 reads this constant. No other string of this module is a
//! command name, except in the unit tests.

use std::fmt;

/// The type of the fields of `HMGET`. The re-export lets a caller that has no `bytes` crate build the command.
pub use bytes::Bytes;
use hune_core::redis::{InfoSection, Key, KeyPattern, KeyType};

/// The command names of 8f.5, in the order of the table. This is the only place of the module that holds a
/// command name. A name of two words is one text with one space.
pub const COMMAND_NAMES: &[&str] = &[
    "AUTH",
    "INFO",
    "DBSIZE",
    "SLOWLOG GET",
    "SCAN",
    "TYPE",
    "PTTL",
    "GETRANGE",
    "HMGET",
    "HSCAN",
    "LRANGE",
    "SSCAN",
    "ZRANGE",
    "ACL GETUSER",
];

/// A secret text, for the password of the login. The `Debug` text hides it. The type has no `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps a secret text.
    pub fn new(text: impl Into<String>) -> Secret {
        Secret(text.into())
    }

    /// The bytes of the secret: the encoder is the only reader.
    pub(crate) fn expose(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

/// One command that Hune can send. The enum is closed (8f.5).
#[derive(Clone, PartialEq, Eq)]
pub enum RedisCommand {
    /// `AUTH <user> <password>`: the login (8f.4). Only the connection code sends it.
    Auth { user: String, password: Secret },
    /// `INFO <section>`.
    Info { section: InfoSection },
    /// `DBSIZE`.
    DbSize,
    /// `SLOWLOG GET <count>`, with a count of 1 to 128.
    SlowlogGet { count: u8 },
    /// `SCAN <cursor> MATCH <pattern> COUNT <count> [TYPE <type>]`.
    Scan { cursor: u64, pattern: KeyPattern, count: u32, key_type: Option<KeyType> },
    /// `TYPE <key>`.
    Type { key: Key },
    /// `PTTL <key>`.
    Pttl { key: Key },
    /// `GETRANGE <key> 0 <end>`: `end` is the last byte, so the reply has `end + 1` bytes at most.
    GetRange { key: Key, end: u64 },
    /// `HMGET <key> <field>...`, with 1 to 64 fields.
    HmGet { key: Key, fields: Vec<Bytes> },
    /// `HSCAN <key> <cursor> COUNT <count>`.
    HScan { key: Key, cursor: u64, count: u32 },
    /// `LRANGE <key> <start> <stop>`.
    LRange { key: Key, start: i64, stop: i64 },
    /// `SSCAN <key> <cursor> COUNT <count>`.
    SScan { key: Key, cursor: u64, count: u32 },
    /// `ZRANGE <key> 0 <stop> [REV] WITHSCORES`.
    ZRange { key: Key, stop: i64, rev: bool },
    /// `ACL GETUSER <user>`: the probe (8f.13).
    AclGetUser { user: String },
}

impl RedisCommand {
    /// The index of the command name in [`COMMAND_NAMES`].
    fn name_index(&self) -> usize {
        match self {
            RedisCommand::Auth { .. } => 0,
            RedisCommand::Info { .. } => 1,
            RedisCommand::DbSize => 2,
            RedisCommand::SlowlogGet { .. } => 3,
            RedisCommand::Scan { .. } => 4,
            RedisCommand::Type { .. } => 5,
            RedisCommand::Pttl { .. } => 6,
            RedisCommand::GetRange { .. } => 7,
            RedisCommand::HmGet { .. } => 8,
            RedisCommand::HScan { .. } => 9,
            RedisCommand::LRange { .. } => 10,
            RedisCommand::SScan { .. } => 11,
            RedisCommand::ZRange { .. } => 12,
            RedisCommand::AclGetUser { .. } => 13,
        }
    }

    /// The name of the command, as the encoder writes it: an item of [`COMMAND_NAMES`].
    pub fn name(&self) -> &'static str {
        COMMAND_NAMES[self.name_index()]
    }
}

/// The `Debug` text shows the command name and the closed arguments. It shows no key byte, no field byte and
/// no password.
impl fmt::Debug for RedisCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct(self.name());
        match self {
            RedisCommand::Auth { user, password } => s.field("user", user).field("password", password),
            RedisCommand::Info { section } => s.field("section", section),
            RedisCommand::DbSize => &mut s,
            RedisCommand::SlowlogGet { count } => s.field("count", count),
            RedisCommand::Scan { cursor, pattern, count, key_type } => s
                .field("cursor", cursor)
                .field("pattern", &pattern.as_str())
                .field("count", count)
                .field("type", key_type),
            RedisCommand::Type { key } | RedisCommand::Pttl { key } => s.field("key", key),
            RedisCommand::GetRange { key, end } => s.field("key", key).field("end", end),
            RedisCommand::HmGet { key, fields } => s.field("key", key).field("fields", &fields.len()),
            RedisCommand::HScan { key, cursor, count } | RedisCommand::SScan { key, cursor, count } => {
                s.field("key", key).field("cursor", cursor).field("count", count)
            }
            RedisCommand::LRange { key, start, stop } => s.field("key", key).field("start", start).field("stop", stop),
            RedisCommand::ZRange { key, stop, rev } => s.field("key", key).field("stop", stop).field("rev", rev),
            RedisCommand::AclGetUser { user } => s.field("user", user),
        };
        s.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hune_core::redis::{KeyLists, KeyPattern, PatternUse};

    fn key(text: &str) -> Key {
        let p = KeyPattern::parse("k:*", PatternUse::Keys).unwrap();
        KeyLists::new(vec![p], vec![]).check(text.as_bytes(), false).unwrap()
    }

    /// The table of 8f.5: the names are part of the specification.
    #[test]
    fn the_names_are_the_table_of_8f5() {
        let want = [
            "AUTH",
            "INFO",
            "DBSIZE",
            "SLOWLOG GET",
            "SCAN",
            "TYPE",
            "PTTL",
            "GETRANGE",
            "HMGET",
            "HSCAN",
            "LRANGE",
            "SSCAN",
            "ZRANGE",
            "ACL GETUSER",
        ];
        assert_eq!(COMMAND_NAMES, want);
        let p = KeyPattern::parse("k:*", PatternUse::Keys).unwrap();
        let commands = [
            RedisCommand::Auth { user: "u".into(), password: Secret::new("p") },
            RedisCommand::Info { section: InfoSection::Server },
            RedisCommand::DbSize,
            RedisCommand::SlowlogGet { count: 1 },
            RedisCommand::Scan { cursor: 0, pattern: p, count: 10, key_type: None },
            RedisCommand::Type { key: key("k:a") },
            RedisCommand::Pttl { key: key("k:a") },
            RedisCommand::GetRange { key: key("k:a"), end: 1 },
            RedisCommand::HmGet { key: key("k:a"), fields: vec![Bytes::from_static(b"f")] },
            RedisCommand::HScan { key: key("k:a"), cursor: 0, count: 1 },
            RedisCommand::LRange { key: key("k:a"), start: 0, stop: 1 },
            RedisCommand::SScan { key: key("k:a"), cursor: 0, count: 1 },
            RedisCommand::ZRange { key: key("k:a"), stop: 1, rev: false },
            RedisCommand::AclGetUser { user: "u".into() },
        ];
        for (c, name) in commands.iter().zip(want) {
            assert_eq!(c.name(), name);
        }
    }

    #[test]
    fn debug_hides_the_password_and_the_bytes() {
        let a = RedisCommand::Auth { user: "hune_ro".into(), password: Secret::new("hunter2-secret") };
        let text = format!("{a:?}");
        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("hune_ro"));
        let h = RedisCommand::HmGet { key: key("k:secret-key"), fields: vec![Bytes::from_static(b"secret-field")] };
        let text = format!("{h:?}");
        assert!(!text.contains("secret"), "{text}");
    }
}

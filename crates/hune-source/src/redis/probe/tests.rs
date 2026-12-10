// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the checks R0, R1 and A1 on the real replies of Redis 8.12.0, Valkey 9.2.1 and KeyDB 6.3.4, on
//! synthetic replies, and of the probe runner on the fake client (RD01, part with no server).

use super::fixtures::*;
use super::*;
use crate::redis::errors::{Outcome, map_error};
use crate::redis::fake::{FakeRedis, Step};
use crate::redis::iface::RedisErrorClass;
use crate::redis::resp::decode_chunked;
use hune_core::redis::PatternUse;

fn reply(bytes: &[u8]) -> Reply {
    let run = decode_chunked(bytes, usize::MAX, &ReplyCaps::control());
    assert!(run.error.is_none(), "{:?}", run.error);
    assert_eq!(run.replies.len(), 1);
    run.replies.into_iter().next().unwrap()
}

fn patterns(list: &[&str]) -> Vec<KeyPattern> {
    list.iter().map(|p| KeyPattern::parse(p, PatternUse::Keys).unwrap()).collect()
}

/// The key `keys` of the block of the tests: the patterns of the fixtures and of the synthetic replies.
const BLOCK_KEYS: [&str; 5] = ["a:*", "b:*", "app:*", "cache:*", "hb:a"];

fn block() -> Vec<KeyPattern> {
    patterns(&BLOCK_KEYS)
}

/// The reason of a failed check, or `None` when it passes.
fn r1_reason(r: &Reply) -> Option<String> {
    r1_reason_with(r, &block())
}

fn r1_reason_with(r: &Reply, keys: &[KeyPattern]) -> Option<String> {
    match check_r1(r, keys) {
        Ok(_) => None,
        Err(ProbeError::Failed(f)) => {
            assert_eq!(f.check, "R1");
            Some(f.reason)
        }
        Err(ProbeError::BadReply(e)) => panic!("bad reply: {e}"),
    }
}

fn r0_reason(r: &Reply) -> Option<String> {
    match check_r0(r) {
        Ok(()) => None,
        Err(ProbeError::Failed(f)) => {
            assert_eq!(f.check, "R0");
            Some(f.reason)
        }
        Err(ProbeError::BadReply(e)) => panic!("bad reply: {e}"),
    }
}

const SERVERS: [&str; 3] = ["redis", "valkey", "keydb"];

fn user_fixture(server: &str, user: &str) -> &'static [u8] {
    match (server, user) {
        ("redis", "hune_ro") => REDIS_HUNE_RO,
        ("redis", "hune_read") => REDIS_HUNE_READ,
        ("redis", "bad_all") => REDIS_BAD_ALL,
        ("redis", "bad_nopass") => REDIS_BAD_NOPASS,
        ("redis", "bad_write") => REDIS_BAD_WRITE,
        ("redis", "bad_wkeys") => REDIS_BAD_WKEYS,
        ("redis", "bad_sel") => REDIS_BAD_SEL,
        ("valkey", "hune_ro") => VALKEY_HUNE_RO,
        ("valkey", "hune_read") => VALKEY_HUNE_READ,
        ("valkey", "bad_all") => VALKEY_BAD_ALL,
        ("valkey", "bad_nopass") => VALKEY_BAD_NOPASS,
        ("valkey", "bad_write") => VALKEY_BAD_WRITE,
        ("valkey", "bad_wkeys") => VALKEY_BAD_WKEYS,
        ("valkey", "bad_sel") => VALKEY_BAD_SEL,
        ("keydb", "hune_ro") => KEYDB_HUNE_RO,
        ("keydb", "hune_read") => KEYDB_HUNE_READ,
        ("keydb", "bad_all") => KEYDB_BAD_ALL,
        ("keydb", "bad_nopass") => KEYDB_BAD_NOPASS,
        ("keydb", "bad_write") => KEYDB_BAD_WRITE,
        other => panic!("no fixture for {other:?}"),
    }
}

fn info_fixture(server: &str) -> &'static [u8] {
    match server {
        "redis" => REDIS_INFO_SERVER,
        "valkey" => VALKEY_INFO_SERVER,
        _ => KEYDB_INFO_SERVER,
    }
}

#[test]
fn r0_passes_on_the_info_of_the_three_servers() {
    for s in SERVERS {
        assert_eq!(r0_reason(&reply(info_fixture(s))), None, "{s}");
    }
    // The reality of the fixtures: Valkey has no redis_mode and a fixed redis_version.
    let valkey = String::from_utf8_lossy(VALKEY_INFO_SERVER);
    assert!(!valkey.contains("redis_mode"));
    assert!(valkey.contains("server_mode:standalone") && valkey.contains("redis_version:7.2.4"));
}

fn info(lines: &[&str]) -> Reply {
    let body = format!("# Server\r\n{}\r\n", lines.join("\r\n"));
    Reply::bulk(body.as_bytes())
}

#[test]
fn r0_checks_the_mode_and_the_version() {
    let ok = |l: &[&str]| assert_eq!(r0_reason(&info(l)), None, "{l:?}");
    let no = |l: &[&str], want: &str| assert_eq!(r0_reason(&info(l)).as_deref(), Some(want), "{l:?}");
    ok(&["redis_version:6.2.0", "redis_mode:standalone"]);
    ok(&["redis_version:255.255.255", "redis_mode:standalone"]);
    ok(&["redis_version:7.2.4", "server_mode:standalone"]);
    no(&["redis_version:6.1.9", "redis_mode:standalone"], "R0: redis_version 6.1.9 is below 6.2.0");
    no(&["redis_version:5.0.14", "redis_mode:standalone"], "R0: redis_version 5.0.14 is below 6.2.0");
    no(&["redis_version:6.2.0", "redis_mode:cluster"], "R0: the mode of the server is cluster");
    no(&["redis_version:6.2.0", "redis_mode:sentinel"], "R0: the mode of the server is sentinel");
    // `redis_mode` wins over `server_mode`.
    no(
        &["redis_version:7.2.4", "redis_mode:cluster", "server_mode:standalone"],
        "R0: the mode of the server is cluster",
    );
    no(&["redis_version:7.2.4"], "R0: the mode of the server is missing");
    no(&["redis_mode:standalone"], "R0: redis_version is missing");
    no(&["redis_mode:standalone", "redis_version:7.0"], "R0: redis_version 7.0 is not major.minor.patch");
    no(&["redis_mode:standalone", "redis_version:7.0.0.1"], "R0: redis_version 7.0.0.1 is not major.minor.patch");
    no(&["redis_mode:standalone", "redis_version:v7.0.0"], "R0: redis_version v7.0.0 is not major.minor.patch");
    no(&["redis_mode:standalone", "redis_version:7.0.0-rc1"], "R0: redis_version 7.0.0-rc1 is not major.minor.patch");
    no(
        &["redis_mode:standalone", "redis_version:99999999999.0.0"],
        "R0: redis_version 99999999999.0.0 is not major.minor.patch",
    );
    no(&["redis_mode:standalone", "redis_version:+7.0.0"], "R0: redis_version +7.0.0 is not major.minor.patch");
    // Text of the server in a reason holds printable ASCII only, with a length limit.
    let r = r0_reason(&info(&["redis_version:7.2.4", "redis_mode:a\u{1}b"])).unwrap();
    assert!(r.contains("a?b"), "{r}");
    let long = format!("redis_mode:{}", "x".repeat(500));
    let r = r0_reason(&info(&["redis_version:7.2.4", long.as_str()])).unwrap();
    assert!(r.len() < 120 && r.ends_with("..."), "{r}");
    // A reply that is not a bulk string is a bad reply.
    assert!(matches!(check_r0(&Reply::Integer(1)), Err(ProbeError::BadReply(_))));
    assert!(matches!(check_r0(&Reply::Null), Err(ProbeError::BadReply(_))));
}

#[test]
fn r1_passes_for_hune_ro_on_the_three_servers() {
    for s in SERVERS {
        let r = reply(user_fixture(s, "hune_ro"));
        let account = check_r1(&r, &block()).unwrap_or_else(|e| panic!("{s}: {e:?}"));
        assert_eq!(account.key_patterns, vec!["app:*".to_owned(), "cache:*".to_owned()], "{s}");
    }
}

#[test]
fn r1_fails_for_the_deviant_users_of_the_three_servers() {
    // A category fails, `+@read` too.
    for s in SERVERS {
        assert_eq!(r1_reason(&reply(user_fixture(s, "hune_read"))).as_deref(), Some("R1: +@read"), "{s}");
    }
    // `bad_all`: the flags of KeyDB come first; Redis and Valkey fail at `+@all`.
    assert_eq!(r1_reason(&reply(REDIS_BAD_ALL)).as_deref(), Some("R1: +@all"));
    assert_eq!(r1_reason(&reply(VALKEY_BAD_ALL)).as_deref(), Some("R1: +@all"));
    assert_eq!(r1_reason(&reply(KEYDB_BAD_ALL)).as_deref(), Some("R1: allkeys"));
    for s in SERVERS {
        assert_eq!(r1_reason(&reply(user_fixture(s, "bad_nopass"))).as_deref(), Some("R1: nopass"), "{s}");
        assert_eq!(r1_reason(&reply(user_fixture(s, "bad_write"))).as_deref(), Some("R1: +@read"), "{s}");
    }
    // `bad_sel` and `bad_wkeys` hold `+@read` too: they fail on Redis and Valkey.
    for s in ["redis", "valkey"] {
        assert!(r1_reason(&reply(user_fixture(s, "bad_sel"))).is_some(), "{s}");
        assert!(r1_reason(&reply(user_fixture(s, "bad_wkeys"))).is_some(), "{s}");
    }
    // KeyDB refused the users with a selector and with `%RW~`: the reply of ACL GETUSER is a null.
    assert_eq!(r1_reason(&reply(KEYDB_NULL_USER)).as_deref(), Some("R1: the user does not exist"));
}

/// Builds a reply of ACL GETUSER from the four values, with a hash of a password and the other names that the
/// servers add.
fn user(flags: &[&str], commands: &str, keys: Reply, selectors: Option<Reply>) -> Reply {
    let strings = |l: &[&str]| Reply::Array(l.iter().map(|f| Reply::bulk(f.as_bytes())).collect());
    let mut items = vec![
        Reply::bulk(b"flags"),
        strings(flags),
        Reply::bulk(b"passwords"),
        strings(&["0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"]),
        Reply::bulk(b"commands"),
        Reply::bulk(commands.as_bytes()),
        Reply::bulk(b"keys"),
        keys,
        Reply::bulk(b"channels"),
        Reply::bulk(b""),
        Reply::bulk(b"databases"),
        Reply::bulk(b"alldbs"),
        Reply::bulk(b"roles"),
        Reply::Array(vec![]),
    ];
    if let Some(s) = selectors {
        items.push(Reply::bulk(b"selectors"));
        items.push(s);
    }
    Reply::Array(items)
}

fn text(t: &str) -> Reply {
    Reply::bulk(t.as_bytes())
}

const GOOD_COMMANDS: &str =
    "-@all +info +dbsize +scan +type +pttl +getrange +hscan +hmget +lrange +sscan +zrange +slowlog|get +acl|getuser";

#[test]
fn r1_rule_2_flags() {
    let ok = |flags: &[&str]| user(flags, "-@all", text("~a:*"), None);
    assert_eq!(r1_reason(&ok(&["on", "sanitize-payload"])), None);
    assert_eq!(r1_reason(&ok(&["on", "allchannels"])), None, "allchannels is not a rule of R1");
    assert_eq!(r1_reason(&ok(&["off"])).as_deref(), Some("R1: the user is off"));
    assert_eq!(r1_reason(&ok(&[])).as_deref(), Some("R1: the user is off"));
    assert_eq!(r1_reason(&ok(&["on", "nopass"])).as_deref(), Some("R1: nopass"));
    assert_eq!(r1_reason(&ok(&["on", "allkeys"])).as_deref(), Some("R1: allkeys"));
    assert_eq!(r1_reason(&ok(&["on", "allcommands"])).as_deref(), Some("R1: allcommands"));
    // The first flag that fails is the reason.
    assert_eq!(r1_reason(&ok(&["on", "allcommands", "nopass"])).as_deref(), Some("R1: allcommands"));
    // The rules of the flags come before the rules of the commands.
    let both = user(&["on", "nopass"], "+@all", text("~*"), None);
    assert_eq!(r1_reason(&both).as_deref(), Some("R1: nopass"));
}

#[test]
fn r1_rule_3_commands() {
    let with = |c: &str| user(&["on"], c, text("~a:*"), None);
    assert_eq!(r1_reason(&with(GOOD_COMMANDS)), None);
    assert_eq!(r1_reason(&with("")), None, "no rule gives no right");
    assert_eq!(r1_reason(&with("-@all")), None);
    assert_eq!(r1_reason(&with("-@all +auth +INFO")), None, "the name of a command has no case");
    // A rule that starts with `-` always passes, with any text.
    assert_eq!(r1_reason(&with("-@all -set -config|get")), None);
    for (rules, first) in [
        ("+@all", "+@all"),
        ("-@all +@read", "+@read"),
        ("-@all +@write", "+@write"),
        ("-@all +set", "+set"),
        ("-@all +info +set +scan", "+set"),
        ("-@all +config|get", "+config|get"),
        ("-@all +acl", "+acl"),
        ("-@all +acl|setuser", "+acl|setuser"),
        ("-@all +slowlog", "+slowlog"),
        ("-@all +slowlog|reset", "+slowlog|reset"),
        ("-@all +get", "+get"),
        ("-@all allcommands", "allcommands"),
        ("nocommands", "nocommands"),
        ("-@all +hgetall", "+hgetall"),
        ("-@all +keys", "+keys"),
        ("+info|extra", "+info|extra"),
        ("-@all +", "+"),
        ("+@all -@write", "+@all"),
    ] {
        assert_eq!(r1_reason(&with(rules)).as_deref(), Some(format!("R1: {first}").as_str()), "{rules}");
    }
    // KeyDB lists the rules in the order of a hash table: the order does not matter.
    assert_eq!(r1_reason(&with("-@all +sscan +dbsize +getrange +acl|getuser +slowlog|get +hscan +info")), None);
    // A long rule is cut in the reason.
    let long = format!("-@all +{}", "x".repeat(300));
    let r = r1_reason(&with(&long)).unwrap();
    assert!(r.len() < 100 && r.ends_with("..."), "{r}");
}

#[test]
fn r1_rule_4_keys() {
    let with = |k: Reply| user(&["on"], GOOD_COMMANDS, k, None);
    assert_eq!(r1_reason(&with(text("~a:* ~b:*"))), None);
    assert_eq!(r1_reason(&with(text("%R~a:* ~b:*"))), None);
    assert_eq!(r1_reason(&with(text(""))), None, "no key pattern gives no right");
    assert_eq!(r1_reason(&with(text("~*"))).as_deref(), Some("R1: ~*"));
    assert_eq!(r1_reason(&with(text("~a:* ~*"))).as_deref(), Some("R1: ~*"));
    assert_eq!(r1_reason(&with(text("%R~*"))).as_deref(), Some("R1: %R~*"));
    assert_eq!(r1_reason(&with(text("allkeys"))).as_deref(), Some("R1: allkeys"));
    assert_eq!(r1_reason(&with(text("%W~a:*"))).as_deref(), Some("R1: %W~a:*"));
    assert_eq!(r1_reason(&with(text("%RW~a:*"))).as_deref(), Some("R1: %RW~a:*"));
    assert_eq!(r1_reason(&with(text("~a:* %RW~b:*"))).as_deref(), Some("R1: %RW~b:*"));
    assert_eq!(r1_reason(&with(text("a:*"))).as_deref(), Some("R1: a:*"));
    // KeyDB: an array of patterns.
    let arr = |l: &[&str]| Reply::Array(l.iter().map(|p| text(p)).collect());
    assert_eq!(r1_reason(&with(arr(&["a:*", "b:*"]))), None);
    assert_eq!(r1_reason(&with(arr(&[]))), None);
    assert_eq!(r1_reason(&with(arr(&["a:*", "*"]))).as_deref(), Some("R1: *"));
    // The key rules come after the rules of the commands.
    let both = user(&["on"], "+@all", text("~*"), None);
    assert_eq!(r1_reason(&both).as_deref(), Some("R1: +@all"));
}

/// Rule 4 is closed: each key pattern of the account MUST be an item of `keys`, with the same text. A glob that
/// matches each key in another form, and a pattern of another application, fail (L1-02, L1-03).
#[test]
fn r1_rule_4_accepts_only_a_pattern_of_the_key_keys() {
    let with = |k: Reply| user(&["on"], GOOD_COMMANDS, k, None);
    let arr = |l: &[&str]| Reply::Array(l.iter().map(|p| text(p)).collect());
    for rules in ["~**", "%R~**", "~*?*", "~?*", "~a:* ~**", "~[a]*", "~a:", "~A:*", "~a:*x"] {
        let first = rules.split(' ').find(|r| !matches!(*r, "~a:*")).unwrap();
        assert_eq!(r1_reason(&with(text(rules))).as_deref(), Some(format!("R1: {first}").as_str()), "{rules}");
    }
    for items in [&["**"][..], &["*?*"], &["a:*", "?*"], &["a:*", "outside:*"]] {
        assert!(r1_reason(&with(arr(items))).is_some(), "{items:?}");
    }
    assert_eq!(r1_reason(&with(arr(&["a:*", "**"]))).as_deref(), Some("R1: **"));
    // A pattern of another application, with the block keys [app:*].
    let app = patterns(&["app:*"]);
    let r = with(text("~app:* ~session:*"));
    assert_eq!(r1_reason_with(&r, &app).as_deref(), Some("R1: ~session:*"));
    assert_eq!(r1_reason_with(&with(text("~app:* %R~app:*")), &app), None);
    assert_eq!(r1_reason_with(&with(arr(&["app:*", "session:*"])), &app).as_deref(), Some("R1: session:*"));
    // The fixtures of hune_ro list app:* and cache:*: a block with app:* only fails on the three servers.
    for s in SERVERS {
        let reason = r1_reason_with(&reply(user_fixture(s, "hune_ro")), &app).unwrap_or_else(|| panic!("{s}"));
        assert!(reason.ends_with("cache:*"), "{s}: {reason}");
    }
}

/// A long rule of keys costs its length: a set of the texts of `keys`, no text for each rule, and a stop at the
/// first rule that fails (L2-06).
#[test]
fn r1_timing_rule_4_reads_a_reply_of_4_mib_in_one_pass() {
    let keys = patterns(&["a"]);
    let many = "~a ".repeat((4 << 20) / 3);
    let started = std::time::Instant::now();
    let account = check_r1(&user(&["on"], GOOD_COMMANDS, text(&many), None), &keys).unwrap();
    // Each pattern comes one time, whatever the count of its rules.
    assert_eq!(account.key_patterns, vec!["a".to_owned()]);
    let failing = format!("{many}~b {many}");
    assert_eq!(r1_reason_with(&user(&["on"], GOOD_COMMANDS, text(&failing), None), &keys).as_deref(), Some("R1: ~b"));
    let items: Vec<Reply> = (0..200_000).map(|_| text("a")).collect();
    let account = check_r1(&user(&["on"], GOOD_COMMANDS, Reply::Array(items), None), &keys).unwrap();
    assert_eq!(account.key_patterns.len(), 1);
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
}

#[test]
fn r1_rule_5_selectors() {
    let with = |s: Option<Reply>| user(&["on"], GOOD_COMMANDS, text("~a:*"), s);
    assert_eq!(r1_reason(&with(None)), None, "KeyDB has no selectors");
    assert_eq!(r1_reason(&with(Some(Reply::Array(vec![])))), None);
    // The selector of the real `bad_sel` reply on Redis and on Valkey, on a user that passes the other rules.
    for s in ["redis", "valkey"] {
        let bad = reply(user_fixture(s, "bad_sel"));
        let Reply::Array(items) = &bad else { panic!() };
        let selectors = items.iter().position(|i| i.as_bytes() == Some(b"selectors".as_slice())).unwrap();
        let selector = items[selectors + 1].clone();
        assert!(matches!(&selector, Reply::Array(a) if a.len() == 1));
        assert_eq!(r1_reason(&with(Some(selector))).as_deref(), Some("R1: a selector of the user"), "{s}");
    }
    assert!(matches!(check_r1(&with(Some(text("x"))), &block()), Err(ProbeError::BadReply(_))));
}

#[test]
fn r1_reads_each_value_that_it_needs_and_drops_the_others() {
    // The reason never holds the hash of the password, whatever rule fails.
    for s in SERVERS {
        for u in ["hune_read", "bad_nopass", "bad_write"] {
            let reason = r1_reason(&reply(user_fixture(s, u))).unwrap();
            assert!(!reason.contains("0123456789abcdef"), "{reason}");
        }
    }
    // The account keeps only the key patterns.
    let account = check_r1(&reply(VALKEY_HUNE_RO), &block()).unwrap();
    assert!(!format!("{account:?}").contains("0123456789abcdef"));
    // A name that is not read can have any value, with any form, and a second `roles` is no fault.
    let mut r = user(&["on"], GOOD_COMMANDS, text("~a:*"), None);
    if let Reply::Array(items) = &mut r {
        items.push(Reply::bulk(b"roles"));
        items.push(Reply::Integer(5));
    }
    assert_eq!(r1_reason(&r), None);
}

#[test]
fn r1_refuses_a_reply_that_no_server_gives() {
    let bad = |r: Reply| assert!(matches!(check_r1(&r, &block()), Err(ProbeError::BadReply(_))), "{r:?}");
    bad(Reply::Integer(1));
    bad(Reply::bulk(b"x"));
    bad(Reply::Array(vec![Reply::bulk(b"flags")]));
    // A field twice.
    let mut dup = user(&["on"], GOOD_COMMANDS, text("~a:*"), None);
    if let Reply::Array(items) = &mut dup {
        items.push(Reply::bulk(b"keys"));
        items.push(text("~b:*"));
    }
    bad(dup);
    // A field of the wrong form.
    bad(user(&["on"], GOOD_COMMANDS, Reply::Integer(3), None));
    bad(Reply::Array(vec![
        Reply::bulk(b"flags"),
        text("on"),
        Reply::bulk(b"commands"),
        text("-@all"),
        Reply::bulk(b"keys"),
        text(""),
    ]));
    bad(Reply::Array(vec![
        Reply::bulk(b"flags"),
        Reply::Array(vec![text("on")]),
        Reply::bulk(b"keys"),
        text(""),
        Reply::bulk(b"commands"),
        Reply::Integer(1),
    ]));
    // A reply with no `flags`, `commands` or `keys`.
    bad(Reply::Array(vec![Reply::bulk(b"channels"), text("")]));
    // A name that is not a string.
    bad(Reply::Array(vec![Reply::Integer(1), text("x")]));
}

#[test]
fn a1_compares_the_text_of_each_pattern_with_the_account() {
    for s in SERVERS {
        let account = check_r1(&reply(user_fixture(s, "hune_ro")), &block()).unwrap();
        assert_eq!(advice_a1(&patterns(&["app:*", "cache:*"]), &account), None, "{s}");
        assert_eq!(advice_a1(&patterns(&["cache:*"]), &account), None, "{s}");
        let a = advice_a1(&patterns(&["app:*", "other:*", "x"]), &account).unwrap();
        assert_eq!(a.check, "A1");
        assert_eq!(a.names, vec!["other:*".to_owned(), "x".to_owned()], "{s}");
        // Texts, not sets of keys: `app:1*` is inside `app:*` and still gets the advice.
        let a = advice_a1(&patterns(&["app:1*"]), &account).unwrap();
        assert_eq!(a.names, vec!["app:1*".to_owned()]);
    }
    // The rule `%R~` counts as the same pattern.
    let r = user(&["on"], GOOD_COMMANDS, text("%R~app:* ~hb:a"), None);
    let account = check_r1(&r, &block()).unwrap();
    assert_eq!(account.key_patterns, vec!["app:*".to_owned(), "hb:a".to_owned()]);
    assert_eq!(advice_a1(&patterns(&["app:*", "hb:a"]), &account), None);
    assert!(advice_a1(&patterns(&["app:"]), &account).is_some());
}

fn script(server: &'static str, user_name: &'static str) -> FakeRedis {
    let fake = FakeRedis::new();
    fake.set_handler(move |commands| {
        Ok(commands
            .iter()
            .map(|c| match c {
                RedisCommand::Info { .. } => reply(info_fixture(server)),
                RedisCommand::AclGetUser { .. } => reply(user_fixture(server, user_name)),
                other => panic!("the probe sent {other:?}"),
            })
            .collect())
    });
    fake
}

#[tokio::test]
async fn the_probe_runs_r0_and_then_r1_and_gives_the_advice() {
    for s in SERVERS {
        let fake = script(s, "hune_ro");
        let keys = patterns(&["app:*", "cache:*", "missing:*"]);
        let report = run_probe(&fake, "hune_ro", RedisAccountCheck::Acl, &keys).await.unwrap();
        assert_eq!(report.failure, None, "{s}");
        assert_eq!(report.advice, vec![Advice { check: "A1", names: vec!["missing:*".to_owned()] }], "{s}");
        // INFO server, then ACL GETUSER of the configured user only. The connection goes back to the pool.
        assert_eq!(
            fake.seen(),
            vec![
                vec![RedisCommand::Info { section: InfoSection::Server }],
                vec![RedisCommand::AclGetUser { user: "hune_ro".into() }]
            ]
        );
        assert_eq!((fake.acquired(), fake.released(), fake.closed()), (1, 1, 0));
        assert!(fake.caps_seen().iter().all(|c| !c.is_data()));
    }
}

#[tokio::test]
async fn the_probe_with_account_check_none_sends_no_acl_getuser() {
    let fake = script("redis", "bad_all");
    let report = run_probe(&fake, "hune_ro", RedisAccountCheck::None, &patterns(&["x:*"])).await.unwrap();
    assert_eq!(report, ProbeReport { failure: None, advice: vec![] });
    assert_eq!(fake.seen().len(), 1);
}

#[tokio::test]
async fn the_probe_stops_at_the_first_failed_check() {
    // R0 fails: ACL GETUSER does not run.
    let fake = FakeRedis::new();
    fake.push_replies(vec![info(&["redis_version:6.0.9", "redis_mode:standalone"])]);
    let r = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap();
    assert_eq!(r.failure.unwrap().reason, "R0: redis_version 6.0.9 is below 6.2.0");
    assert_eq!(fake.seen().len(), 1);
    // R1 fails on each deviant user of each server.
    for s in SERVERS {
        for u in ["hune_read", "bad_nopass"] {
            let fake = script(s, u);
            let r = run_probe(&fake, "u", RedisAccountCheck::Acl, &patterns(&["app:*"])).await.unwrap();
            let f = r.failure.unwrap_or_else(|| panic!("{s} {u}"));
            assert_eq!(f.check, "R1");
            assert!(f.reason.starts_with("R1: "), "{}", f.reason);
            assert!(r.advice.is_empty());
        }
    }
}

#[tokio::test]
async fn noperm_on_a_probe_command_is_a_failure_of_its_check() {
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::error("NOPERM")]);
    let r = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap();
    assert_eq!(r.failure.unwrap().reason, "R0: the account cannot run INFO");
    assert_eq!((fake.released(), fake.closed()), (1, 0), "an error reply came in full: the connection goes back");
    let fake = FakeRedis::new();
    fake.push_replies(vec![reply(REDIS_INFO_SERVER)]).push_replies(vec![Reply::error("NOPERM")]);
    let r = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap();
    assert_eq!(r.failure.unwrap().reason, "R1: the account cannot run ACL GETUSER");
}

#[tokio::test]
async fn an_error_of_the_client_or_another_error_reply_is_an_error_of_the_probe() {
    let fake = FakeRedis::new();
    fake.push_replies(vec![Reply::error("LOADING")]);
    let e = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap_err();
    assert_eq!((e.class, e.prefix.as_deref()), (RedisErrorClass::Server, Some("LOADING")));
    // The connection of a failed probe is closed, not released.
    assert_eq!((fake.released(), fake.closed()), (0, 1));
    let fake = FakeRedis::new();
    fake.push_acquire_error(RedisError::new(RedisErrorClass::Auth, "login"));
    let e = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap_err();
    assert_eq!(e.class, RedisErrorClass::Auth);
    let fake = FakeRedis::new();
    fake.push_error(RedisError::network("cut"));
    assert_eq!(run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap_err().class, RedisErrorClass::Network);
    // The four prefixes of 8f.9 that give `down`, on INFO and on ACL GETUSER.
    for p in ["LOADING", "BUSY", "MASTERDOWN", "TRYAGAIN"] {
        let fake = FakeRedis::new();
        fake.push_replies(vec![Reply::error(p)]);
        let e = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap_err();
        assert_eq!(e.prefix.as_deref(), Some(p));
        let fake = FakeRedis::new();
        fake.push_replies(vec![reply(REDIS_INFO_SERVER)]).push_replies(vec![Reply::error(p)]);
        let e = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap_err();
        assert_eq!(e.prefix.as_deref(), Some(p));
    }
    // A prefix of `source_misconfigured` stays an error: the source maps it with its reason of 8f.9.
    for p in ["MOVED", "WRONGPASS", "CLUSTERDOWN"] {
        let fake = FakeRedis::new();
        fake.push_replies(vec![reply(REDIS_INFO_SERVER)]).push_replies(vec![Reply::error(p)]);
        let e = run_probe(&fake, "u", RedisAccountCheck::Acl, &[]).await.unwrap_err();
        assert!(matches!(map_error(&e, &ReplyCaps::control()), Outcome::Misconfigured { .. }), "{p}");
    }
}

/// R0 and R1 fail closed (L1-01): an error reply other than the four prefixes of `down`, an error reply with no
/// prefix, and a reply that Hune cannot read fail the check. Before the fix they gave an error of the probe:
/// the state `down`, and the queries ran.
#[tokio::test]
async fn r0_and_r1_fail_on_an_error_reply_or_a_reply_that_they_cannot_read() {
    let unreadable = || {
        vec![
            Step::replies(vec![Reply::error("ERR")]),
            Step::replies(vec![Reply::Error(None)]),
            Step::replies(vec![Reply::error("WRONGTYPE")]),
            Step::replies(vec![Reply::Integer(3)]),
            Step::replies(vec![Reply::Null]),
            Step::replies(vec![Reply::Array(vec![])]),
            Step::replies(vec![]),
            Step::replies(vec![Reply::bulk(b"x"), Reply::bulk(b"y")]),
            Step::error(RedisError::decode("A reply of the Redis server is larger than 4 MiB.")),
        ]
    };
    for (i, step) in unreadable().into_iter().enumerate() {
        let fake = FakeRedis::new();
        fake.push(step);
        let r = run_probe(&fake, "u", RedisAccountCheck::Acl, &block()).await.unwrap_or_else(|e| panic!("{i}: {e}"));
        let f = r.failure.unwrap_or_else(|| panic!("{i}"));
        assert_eq!(f.check, "R0", "{i}");
        assert!(r.advice.is_empty());
    }
    // INFO is good, then ACL GETUSER gives each form, and a bulk or a short array.
    let mut cases = unreadable();
    cases.push(Step::replies(vec![Reply::bulk(b"flags")]));
    cases.push(Step::replies(vec![Reply::Array(vec![Reply::bulk(b"flags")])]));
    cases.push(Step::replies(vec![Reply::Array(vec![Reply::bulk(b"flags"), text("on")])]));
    for (i, step) in cases.into_iter().enumerate() {
        let fake = FakeRedis::new();
        fake.push_replies(vec![reply(REDIS_INFO_SERVER)]).push(step);
        let r = run_probe(&fake, "u", RedisAccountCheck::Acl, &block()).await.unwrap_or_else(|e| panic!("{i}: {e}"));
        let f = r.failure.unwrap_or_else(|| panic!("{i}"));
        assert_eq!(f.check, "R1", "{i}");
        // The null of index 4 is the reply for a user that does not exist (rule 1).
        let want = if i == 4 { "R1: the user does not exist" } else { "R1: the rules of the account cannot be read" };
        assert_eq!(f.reason, want, "{i}");
    }
}

#[test]
fn the_deadline_of_the_probe_is_connect_timeout_plus_ten_seconds() {
    assert_eq!(probe_deadline(Duration::from_secs(5)), Duration::from_secs(15));
}

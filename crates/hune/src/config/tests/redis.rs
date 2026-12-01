// SPDX-License-Identifier: MIT OR Apache-2.0
//! Case K26 of 16.x: the block `redis "<id>"` (13.12r), the contradictions C14, C15 and C80 to C84, the
//! warnings W18 and W19, the output of `print-config` and the reference document.
//!
//! Each test starts from the example file LOCAL (mode `open`) or DISTRIBUTED (mode `authzen`) and the example
//! block of 13.12r. The secret files that the block names exist in the test directory.

use super::*;

/// The example block of 13.12r. `authzen` keeps the key `max_concurrent_per_subject`, which the mode `open` forbids.
pub(super) fn block(authzen: bool) -> String {
    let mut text = r#"redis "cache" {
  label                      = "Cache"
  host                       = "keydb"
  port                       = 6379
  tls_mode                   = "verify-full"
  user_file                  = "/run/secrets/redis-cache/username"
  password_file              = "/run/secrets/redis-cache/password"
  account_check              = "acl"
  keys                       = ["rpc:ban:*", "hb:*"]
  redact                     = ["rpc:token:*"]
  connect_timeout            = "5s"
  max_execution_time         = "30s"
  max_result_rows            = 10000
  max_result_bytes           = 16777216
  max_value_bytes            = 1048576
  max_scan_steps             = 10000
  scan_count                 = 100
  max_concurrent             = 4
  queue_wait                 = "5s"
  max_concurrent_per_subject = 2

  tls {
    ca_file = "/run/secrets/redis-cache-ca/ca.crt"
  }
}
"#
    .to_string();
    if !authzen {
        text = text.replace("  max_concurrent_per_subject = 2\n", "");
    }
    text
}

/// The file LOCAL with the example block.
fn open_file(fx: &Fx) -> String {
    append(&fx.local(), &fx.substitute(&block(false)))
}

/// The file DISTRIBUTED with the example block.
fn authzen_file(fx: &Fx) -> String {
    append(&fx.distributed(), &fx.substitute(&block(true)))
}

/// Remove the block `tls` of the block `redis`: the last block `tls` of the file.
fn remove_tls_of_redis(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().rposition(|l| *l == "  tls {").unwrap();
    let last = first + lines[first..].iter().position(|l| *l == "  }").unwrap();
    let mut out: Vec<&str> = lines[..first].to_vec();
    if out.last() == Some(&"") {
        out.pop();
    }
    out.extend(&lines[last + 1..]);
    out.join("\n") + "\n"
}

/// The file LOCAL with the example block, without TLS: `tls_mode = "disable"` and no block `tls`.
fn disabled_file(fx: &Fx) -> String {
    set(&remove_tls_of_redis(&open_file(fx)), "redis.tls_mode", "\"disable\"")
}

/// Give the attribute `old` of the block `redis` another name and another value, for example `user_file` to `user_env`.
fn use_form(text: &str, old: &str, new: &str, rhs: &str) -> String {
    let at = locate(text, "redis", old).unwrap_or_else(|| panic!("{old}"));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[at] = format!("  {new} = {rhs}");
    lines.join("\n") + "\n"
}

/// The line number, from 1, of the attribute `attr` of the block `redis`.
fn attr_line(text: &str, attr: &str) -> usize {
    locate(text, "redis", attr).unwrap_or_else(|| panic!("{attr}")) + 1
}

/// Add an attribute line before the line `before` of the block `redis`.
fn add_line(text: &str, before: &str, line: &str) -> String {
    replace_once(text, before, &format!("{line}\n{before}"))
}

/// The list of items as HCL text, for example `["a", "b"]`.
fn list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("\"{i}\"")).collect();
    format!("[{}]", quoted.join(", "))
}

fn names(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i}")).collect()
}

/// The lines of `print-config` for the block `redis "cache"`, with the paths of the example.
fn redis_lines(fx: &Fx, loaded: &LoadedConfig) -> Vec<String> {
    fx.back(&render_print_config(loaded))
        .lines()
        .filter(|l| l.starts_with("redis \"cache\""))
        .map(str::to_string)
        .collect()
}

/// The warnings of the block `redis "cache"`.
fn redis_warnings(loaded: &LoadedConfig) -> Vec<&Warning> {
    loaded.warnings.iter().filter(|w| w.key.starts_with("redis")).collect()
}

fn load_mode(fx: &Fx, text: &str, mode: ReadMode) -> Result<LoadedConfig, Vec<String>> {
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, text).unwrap();
    load_with(&file, &CapturedEnvironment::default(), mode)
        .map_err(|list| list.iter().map(|e| fx.back(&e.to_string())).collect())
}

// ---------------------------------------------------------------------------------------
// The example block, the typed value and print-config.
// ---------------------------------------------------------------------------------------

#[test]
fn k26_the_example_block_loads_in_the_mode_open_and_in_the_mode_authzen_and_gives_no_warning() {
    let fx = Fx::new();
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "access.mode"), "{:?}", loaded.warnings);
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "server.listen"), "{:?}", loaded.warnings);
}

#[test]
fn k26_the_typed_value_holds_each_key_and_the_bytes_of_the_ca_file() {
    use hune_source::{RedisAccountCheck, RedisTlsMode};
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert_eq!(loaded.config.redis_sources.len(), 1);
    let r = &loaded.config.redis_sources[0];
    assert_eq!(r.id.to_string(), "cache");
    assert_eq!((r.label.as_str(), r.host.as_str(), r.port), ("Cache", "keydb", 6379));
    assert_eq!(r.tls_mode, RedisTlsMode::VerifyFull);
    assert_eq!(r.tls_ca_pem.as_deref(), Some(CA_A.as_bytes()));
    assert_eq!((r.user.as_str(), r.password.as_str()), ("hune_ro", "rdcpass"));
    assert_eq!(r.account_check, RedisAccountCheck::Acl);
    let texts = |patterns: &[hune_core::redis::KeyPattern]| -> Vec<String> {
        patterns.iter().map(|p| p.as_str().to_string()).collect()
    };
    assert_eq!(texts(r.key_lists.keys()), ["rpc:ban:*", "hb:*"]);
    assert_eq!(texts(r.key_lists.redact()), ["rpc:token:*"]);
    assert_eq!(r.connect_timeout, Duration::from_secs(5));
    assert_eq!(r.max_execution_time, Duration::from_secs(30));
    assert_eq!((r.max_result_rows, r.max_result_bytes, r.max_value_bytes), (10_000, 16_777_216, 1_048_576));
    assert_eq!((r.max_scan_steps, r.scan_count, r.max_concurrent), (10_000, 100, 4));
    assert_eq!((r.queue_wait, r.max_concurrent_per_subject), (Duration::from_secs(5), Some(2)));
    // The key lists apply the patterns of 7.83.
    assert!(r.key_lists.is_redacted(b"rpc:token:a"));
    assert!(!r.key_lists.is_redacted(b"rpc:ban:a"));
    // The other values of the keys.
    let text = set(&open_file(&fx), "redis.account_check", "\"none\"");
    assert_eq!(fx.load(&text).unwrap().config.redis_sources[0].account_check, RedisAccountCheck::None);
    // The mode `open` has no key per subject.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert_eq!(loaded.config.redis_sources[0].max_concurrent_per_subject, None);
    // `disable` has no CA bytes.
    let r = &fx.load(&disabled_file(&fx)).unwrap().config.redis_sources[0];
    assert_eq!((r.tls_mode, r.tls_ca_pem.as_ref()), (RedisTlsMode::Disable, None));
    // `redact = []` is valid and redacts no value.
    let r = &fx.load(&set(&open_file(&fx), "redis.redact", "[]")).unwrap().config.redis_sources[0];
    assert!(r.key_lists.redact().is_empty());
    assert!(!r.key_lists.is_redacted(b"rpc:token:a"));
}

#[test]
fn k26_print_config_gives_each_key_with_its_source_and_hides_the_password() {
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    let expected = [
        "redis \"cache\".label = \"Cache\"  # file",
        "redis \"cache\".host = \"keydb\"  # file",
        "redis \"cache\".port = 6379  # file",
        "redis \"cache\".tls_mode = \"verify-full\"  # file",
        "redis \"cache\".tls.ca_file = \"/run/secrets/redis-cache-ca/ca.crt\"  # file",
        "redis \"cache\".user = \"hune_ro\"  # file:/run/secrets/redis-cache/username",
        "redis \"cache\".password = <hidden>  # file:/run/secrets/redis-cache/password",
        "redis \"cache\".account_check = \"acl\"  # file",
        "redis \"cache\".keys = [\"rpc:ban:*\", \"hb:*\"]  # file",
        "redis \"cache\".redact = [\"rpc:token:*\"]  # file",
        "redis \"cache\".connect_timeout = \"5s\"  # file",
        "redis \"cache\".max_execution_time = \"30s\"  # file",
        "redis \"cache\".max_result_rows = 10000  # file",
        "redis \"cache\".max_result_bytes = 16777216  # file",
        "redis \"cache\".max_value_bytes = 1048576  # file",
        "redis \"cache\".max_scan_steps = 10000  # file",
        "redis \"cache\".scan_count = 100  # file",
        "redis \"cache\".max_concurrent = 4  # file",
        "redis \"cache\".queue_wait = \"5s\"  # file",
        "redis \"cache\".max_concurrent_per_subject = 2  # file",
    ];
    assert_eq!(redis_lines(&fx, &loaded), expected);
    let out = render_print_config(&loaded);
    assert!(!out.contains("rdcpass"));
    // `redact = []` shows as an empty list.
    let loaded = fx.load(&set(&open_file(&fx), "redis.redact", "[]")).unwrap();
    assert!(redis_lines(&fx, &loaded).contains(&"redis \"cache\".redact = []  # file".to_string()));
    // The start log shows the source of each value that does not come from the file, and no secret.
    let config = start_log_config_json(&loaded);
    assert!(!config.contains("rdcpass"));
    assert!(config.contains("\"redis \\\"cache\\\".password\":\"<hidden>\""), "{config}");
    let sources = fx.back(&start_log_sources_json(&loaded));
    assert!(sources.contains("\"redis \\\"cache\\\".password\":\"file:/run/secrets/redis-cache/password\""));
    assert!(sources.contains("\"redis \\\"cache\\\".user\":\"file:/run/secrets/redis-cache/username\""));
    assert!(!format!("{:?}", loaded.config).contains("rdcpass"));
    assert!(!format!("{loaded:?}").contains("rdcpass"));
}

#[test]
fn k26_the_forms_env_and_file_show_their_source_and_the_password_stays_hidden() {
    let fx = Fx::new();
    let text = use_form(&open_file(&fx), "user_file", "user_env", "\"RDS_USER\"");
    let text = use_form(&text, "password_file", "password_env", "\"RDS_PASSWORD\"");
    let loaded = fx.load_env(&text, &[("RDS_USER", "role_a"), ("RDS_PASSWORD", "pw-from-env")]).unwrap();
    let out = render_print_config(&loaded);
    assert!(out.contains("redis \"cache\".user = \"role_a\"  # env:RDS_USER\n"), "{out}");
    assert!(out.contains("redis \"cache\".password = <hidden>  # env:RDS_PASSWORD\n"), "{out}");
    assert!(!out.contains("pw-from-env"));
    assert!(!format!("{loaded:?}").contains("pw-from-env"));
    let r = &loaded.config.redis_sources[0];
    assert_eq!((r.user.as_str(), r.password.as_str()), ("role_a", "pw-from-env"));
    // The form V of `user`.
    let text = use_form(&open_file(&fx), "user_file", "user", "\"role_b\"");
    let loaded = fx.load(&text).unwrap();
    assert!(render_print_config(&loaded).contains("redis \"cache\".user = \"role_b\"  # file\n"));
}

#[test]
fn k26_the_blocks_of_the_five_kinds_come_in_the_order_of_the_table() {
    let fx = Fx::new();
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let rd = |id: &str| fx.substitute(&block(false)).replace("redis \"cache\"", &format!("redis \"{id}\""));
    let kf = fx.substitute(&kafka::block(false));
    // The file order is redis, kafka, clickhouse: the output order is clickhouse, kafka, redis.
    let text = format!("{head}\n{}\n{}\n{kf}\nclickhouse \"prod\" {{{ch}", rd("zeta"), rd("alpha"));
    let loaded = fx.load(&text).unwrap();
    let ids: Vec<String> = loaded.config.redis_sources.iter().map(|r| r.id.to_string()).collect();
    assert_eq!(ids, ["zeta", "alpha"]);
    let out = render_print_config(&loaded);
    let at = |needle: &str| out.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("clickhouse \"prod\".label") < at("kafka \"events\".label"));
    assert!(at("kafka \"events\".label") < at("redis \"zeta\".label"));
    assert!(at("redis \"zeta\".label") < at("redis \"alpha\".label"));
}

#[test]
fn k26_a_partial_read_mode_loads_a_block_whose_files_do_not_exist() {
    let fx = Fx::new();
    let text = authzen_file(&fx);
    // The files of the block `redis` do not exist: only a mode that reads no value of the block can load it.
    let no_secrets = text
        .replace(&fx.path("rdc-user"), &fx.path("missing/user"))
        .replace(&fx.path("rdc-pw"), &fx.path("missing/pw"));
    let no_files = no_secrets.replace(&fx.path("rdc-ca.crt"), &fx.path("missing/ca.crt"));
    assert!(fx.errors(&no_secrets).iter().any(|e| e.starts_with("redis \"cache\".user: cannot read the file")));
    // The modes of the store commands read no value outside `storage`, and check no value outside it.
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let loaded = load_mode(&fx, &no_files, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        assert_eq!(loaded.config.redis_sources.len(), 1, "{mode:?}");
        assert!(!render_print_config(&loaded).contains("rdcpass"));
    }
    // The mode `Nothing` reads no `_env` and no `_file` value, and it checks the CA file, which is a path of the file.
    let loaded = load_mode(&fx, &no_secrets, ReadMode::Nothing).unwrap_or_else(|e| panic!("{e:#?}"));
    let r = &loaded.config.redis_sources[0];
    assert_eq!((r.user.as_str(), r.password.as_str()), ("", ""));
    let e = load_mode(&fx, &no_files, ReadMode::Nothing).unwrap_err();
    assert!(e[0].starts_with("redis \"cache\".tls.ca_file: cannot read the file"), "{e:?}");
    // A label that is not a source id: the mode `StoreCommands` does not check it and gives no entry.
    let bad = replace_once(&no_files, "redis \"cache\" {", "redis \"Bad_Label\" {");
    let loaded = load_mode(&fx, &bad, ReadMode::StoreCommands).unwrap();
    assert!(loaded.config.redis_sources.is_empty());
    let e = load_mode(&fx, &bad, ReadMode::ImportWrite).unwrap_err();
    assert!(e[0].starts_with("redis \"Bad_Label\": expected a label that matches"), "{e:?}");
}

// ---------------------------------------------------------------------------------------
// The keys: necessary, forms, secrets, ranges and rules of values.
// ---------------------------------------------------------------------------------------

#[test]
fn k26_each_necessary_key_is_necessary_and_the_error_names_it() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let line = line_of(&base, "redis \"cache\" {");
    // The key `max_concurrent_per_subject` is for the mode `authzen`. The keys `user` and `password` have their own
    // message of a key with forms.
    let other_message = ["redis.max_concurrent_per_subject", "redis.user", "redis.password"];
    let mut count = 0;
    for key in SCHEMA.keys.iter().filter(|k| k.path.starts_with("redis.") && !k.path.starts_with("redis.tls.")) {
        if other_message.contains(&key.path) {
            continue;
        }
        let shown = key.path.replacen("redis", "redis \"cache\"", 1);
        let errors = fx.errors(&remove(&base, key.path));
        assert_eq!(errors.len(), 1, "{shown}: {errors:?}");
        assert!(errors[0].starts_with(&format!("{shown}: missing attribute; expected ")), "{}", errors[0]);
        assert!(errors[0].ends_with(&format!("(line {line})")), "{}", errors[0]);
        count += 1;
    }
    assert_eq!(count, 16);
    // The key `redact` is necessary: the empty list is the explicit value, and absent is an error.
    let e = fx.one(&remove(&base, "redis.redact"));
    assert!(e.starts_with("redis \"cache\".redact: missing attribute; expected a list of 0 to 256 texts"), "{e}");
    // The key of the block `tls` is necessary when the block exists.
    let e = fx.one(&remove(&base, "redis.tls.ca_file"));
    assert!(e.starts_with("redis \"cache\".tls.ca_file: missing attribute; expected an absolute path"), "{e}");
    // `user` and `password` are necessary in each case.
    let text = remove(&base, "redis.user_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".user: missing attribute; give `user`, `user_env` or `user_file` (a text of 1 to 128 bytes with no space and no control character) (line {line})"
        )
    );
    let text = remove(&base, "redis.password_file");
    assert_eq!(
        fx.one(&text),
        format!("redis \"cache\".password: missing secret; give `password_env` or `password_file` (line {line})")
    );
}

#[test]
fn k26_the_user_accepts_three_forms_and_the_password_two() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Two forms stop the start.
    let two = base.replace(
        "  user_file                  =",
        "  user                       = \"x\"\n  user_file                  =",
    );
    let e = fx.one(&two);
    assert!(e.starts_with("redis \"cache\".user: the file gives `user` at line"), "{e}");
    assert!(e.contains("and `user_file`; give exactly one form"), "{e}");
    // The password has no form V.
    let e = fx.one(&use_form(&base, "password_file", "password", "\"/x\""));
    assert!(e.contains("a secret accepts only `password_env` or `password_file`"), "{e}");
    // A variable that does not exist, an empty variable, an absent file, an empty file, a relative path.
    let env_form = |name: &str| use_form(&base, "password_file", "password_env", &quoted(name));
    let e = fx.one(&env_form("RDS_ABSENT"));
    assert_eq!(
        e,
        format!(
            "redis \"cache\".password: the environment variable RDS_ABSENT is not set (line {})",
            locate(&base, "redis", "password_file").unwrap() + 1
        )
    );
    let e = fx.load_env(&env_form("RDS_EMPTY"), &[("RDS_EMPTY", "")]).unwrap_err();
    assert!(e[0].contains("the value of the environment variable RDS_EMPTY is empty"), "{e:?}");
    let e = fx.one(&set(&base, "redis.password_file", "\"/nonexistent/redis-password\""));
    assert!(e.starts_with("redis \"cache\".password: cannot read the file /nonexistent/redis-password:"), "{e}");
    crate::config::test_support::write_file(fx.dir.path().join("empty"), "\n").unwrap();
    let e = fx.one(&set(&base, "redis.password_file", &quoted(&fx.path("empty"))));
    assert!(e.contains(&format!("the file {} is empty", fx.path("empty"))), "{e}");
    let e = fx.one(&set(&base, "redis.password_file", "\"relative\""));
    assert!(e.contains("expected an absolute path of 1 to 4096 bytes"), "{e}");
    // The user from a file: the last line end is removed, also a CRLF.
    crate::config::test_support::write_file(fx.dir.path().join("user-crlf"), "role_c\r\n").unwrap();
    let loaded = fx.load(&set(&base, "redis.user_file", &quoted(&fx.path("user-crlf")))).unwrap();
    assert_eq!(loaded.config.redis_sources[0].user, "role_c");
    // The other keys refuse the forms E and F.
    let e = fx.one(&add_line(&base, "  host ", "  label_file = \"/x\""));
    assert!(e.contains("`label` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "account_check", "account_check_env", "\"X\""));
    assert!(e.contains("`account_check` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "host", "host_file", "\"/x\""));
    assert!(e.contains("`host` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "keys", "keys_env", "\"X\""));
    assert!(e.contains("`keys` accepts only a value in the file, not `_env` or `_file`"), "{e}");
}

#[test]
fn k26_a_secret_in_clear_text_stops_the_start_and_never_shows() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = use_form(&base, "password_file", "password", "\"hunter2\"");
    let e = fx.one(&text);
    assert_eq!(
        e,
        format!(
            "redis \"cache\".password: a secret accepts only `password_env` or `password_file`, but the file gives it in clear text (value hidden) (line {})",
            attr_line(&text, "password")
        )
    );
    assert!(!e.contains("hunter2"));
    // Also with another form.
    let text = text.replace(
        "  password = \"hunter2\"",
        &format!("  password = \"hunter2\"\n  password_file = \"{}\"", fx.path("rdc-pw")),
    );
    let e = fx.one(&text);
    assert!(e.contains("in clear text") && !e.contains("hunter2"), "{e}");
}

#[test]
fn k26_a_value_outside_its_range_is_refused_with_the_key_the_type_and_the_value() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let cases = [
        ("redis.port", "0", "an integer from 1 to 65535"),
        ("redis.port", "65536", "an integer from 1 to 65535"),
        ("redis.max_concurrent", "257", "an integer from 1 to 256"),
        ("redis.max_concurrent", "0", "an integer from 1 to 256"),
        ("redis.max_concurrent_per_subject", "257", "an integer from 1 to 256"),
        ("redis.max_concurrent_per_subject", "0", "an integer from 1 to 256"),
        ("redis.max_scan_steps", "0", "an integer from 1 to 1000000"),
        ("redis.max_scan_steps", "1000001", "an integer from 1 to 1000000"),
        ("redis.scan_count", "9", "an integer from 10 to 1000"),
        ("redis.scan_count", "1001", "an integer from 10 to 1000"),
        ("redis.max_result_rows", "1000000001", "an integer from 1 to 1000000000"),
        ("redis.max_result_rows", "0", "an integer from 1 to 1000000000"),
        ("redis.max_result_bytes", "1048575", "a size in bytes from 1048576 to 1073741824"),
        ("redis.max_result_bytes", "1073741825", "a size in bytes from 1048576 to 1073741824"),
        ("redis.max_value_bytes", "1023", "a size in bytes from 1024 to 67108864"),
        ("redis.max_value_bytes", "67108865", "a size in bytes from 1024 to 67108864"),
        ("redis.connect_timeout", "\"99ms\"", "a duration from 100ms to 1m"),
        ("redis.connect_timeout", "\"61s\"", "a duration from 100ms to 1m"),
        ("redis.queue_wait", "\"61s\"", "a duration from 0s to 1m"),
        ("redis.max_execution_time", "\"0s\"", "a duration from 1s to 1h"),
        ("redis.max_execution_time", "\"3601s\"", "a duration from 1s to 1h"),
        ("redis.tls_mode", "\"require\"", "\"verify-full\" or \"disable\""),
        ("redis.account_check", "\"ACL\"", "\"acl\" or \"none\""),
        ("redis.account_check", "\"yes\"", "\"acl\" or \"none\""),
    ];
    for (key, value, expected) in cases {
        let text = set(&base, key, value);
        let e = fx.one(&text);
        let shown = key.replacen("redis", "redis \"cache\"", 1);
        assert!(e.starts_with(&format!("{shown}: expected {expected}, found {value}")), "{e}");
    }
    // No coercion: a text for an integer, an integer for a text, a text for a list.
    let e = fx.one(&set(&base, "redis.port", "\"6379\""));
    assert!(e.contains("expected an integer from 1 to 65535, found \"6379\""), "{e}");
    let e = fx.one(&set(&base, "redis.scan_count", "100.0"));
    assert!(e.contains("expected an integer from 10 to 1000, found 100.0"), "{e}");
    let e = fx.one(&set(&base, "redis.label", "7"));
    assert!(e.starts_with("redis \"cache\".label: expected a text"), "{e}");
    let e = fx.one(&set(&base, "redis.keys", "\"rpc:*\""));
    assert!(e.starts_with("redis \"cache\".keys: expected a list of 1 to 256 texts"), "{e}");
    let e = fx.one(&set(&base, "redis.redact", "[1]"));
    assert!(e.starts_with("redis \"cache\".redact: expected a list of 0 to 256 texts"), "{e}");
}

#[test]
fn k26_each_numeric_and_duration_key_accepts_its_minimum_and_its_maximum() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    // A key that depends on another goes with its companion: the contradictions C81, C82 and C84 hold.
    let budget = ("server.max_result_memory_bytes", "2147483648");
    let small_result = ("redis.max_value_bytes", "1048576");
    let one_slot = ("redis.max_concurrent_per_subject", "1");
    type Companions<'a> = &'a [(&'a str, &'a str)];
    let cases: [(&str, &str, Companions); 31] = [
        ("redis.port", "1", &[]),
        ("redis.port", "65535", &[]),
        ("redis.max_result_rows", "1", &[]),
        ("redis.max_result_rows", "1000000000", &[]),
        ("redis.max_result_bytes", "1048576", &[]),
        ("redis.max_result_bytes", "1073741824", &[budget]),
        ("redis.max_value_bytes", "1024", &[]),
        ("redis.max_value_bytes", "67108864", &[("redis.max_result_bytes", "67108864"), budget]),
        ("redis.max_scan_steps", "1", &[]),
        ("redis.max_scan_steps", "1000000", &[]),
        ("redis.scan_count", "10", &[]),
        ("redis.scan_count", "1000", &[]),
        ("redis.max_concurrent", "1", &[one_slot]),
        ("redis.max_concurrent", "256", &[]),
        ("redis.max_concurrent_per_subject", "1", &[]),
        ("redis.max_concurrent_per_subject", "4", &[]),
        ("redis.connect_timeout", "\"100ms\"", &[]),
        ("redis.connect_timeout", "\"1m\"", &[]),
        ("redis.queue_wait", "\"0s\"", &[]),
        ("redis.queue_wait", "\"1m\"", &[]),
        ("redis.max_execution_time", "\"1s\"", &[]),
        ("redis.max_execution_time", "\"1h\"", &[]),
        ("redis.label", "\"x\"", &[]),
        ("redis.tls_mode", "\"verify-full\"", &[]),
        ("redis.account_check", "\"none\"", &[]),
        ("redis.account_check", "\"acl\"", &[]),
        ("redis.max_result_bytes", "1048576", &[small_result]),
        ("redis.max_value_bytes", "1048576", &[]),
        ("redis.user", "\"a\"", &[]),
        ("redis.host", "\"a\"", &[]),
        ("redis.host", "\"10.0.0.5\"", &[]),
    ];
    for (key, value, companions) in cases {
        let mut text = set(&base, key, value);
        for (companion, v) in companions {
            text = set(&text, companion, v);
        }
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{key} = {value}");
    }
    // A label of 60 characters. A text of 61 characters is refused.
    assert!(fx.errors(&set(&base, "redis.label", &quoted(&"é".repeat(60)))).is_empty());
    let e = fx.one(&set(&base, "redis.label", &quoted(&"é".repeat(61))));
    assert!(e.contains("expected a text of 1 to 60 characters"), "{e}");
    // The password has 1 to 1024 bytes.
    let long = fx.dir.path().join("long-pw");
    crate::config::test_support::write_file(&long, "p".repeat(1024)).unwrap();
    assert!(fx.errors(&set(&base, "redis.password_file", &quoted(&long.display().to_string()))).is_empty());
    crate::config::test_support::write_file(&long, "p".repeat(1025)).unwrap();
    let e = fx.one(&set(&base, "redis.password_file", &quoted(&long.display().to_string())));
    assert!(e.contains("expected a text of 1 to 1024 bytes"), "{e}");
}

#[test]
fn k26_a_whole_number_of_seconds_is_necessary_for_max_execution_time() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let e = fx.one(&set(&base, "redis.max_execution_time", "\"1500ms\""));
    assert!(
        e.starts_with("redis \"cache\".max_execution_time: expected a whole number of seconds, found \"1500ms\""),
        "{e}"
    );
    assert!(fx.errors(&set(&base, "redis.max_execution_time", "\"2000ms\"")).is_empty());
}

#[test]
fn k26_the_block_label_follows_the_rule_of_13_12() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["0", "a-b", &"a".repeat(40)] {
        let text = replace_once(&base, "redis \"cache\" {", &format!("redis \"{ok}\" {{"));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    for bad in ["Cache", "-a", "a_b", &"a".repeat(41)] {
        let text = replace_once(&base, "redis \"cache\" {", &format!("redis \"{bad}\" {{"));
        let e = fx.one(&text);
        assert!(
            e.starts_with(&format!(
                "redis \"{bad}\": expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found"
            )),
            "{e}"
        );
    }
}

#[test]
fn k26_the_host_is_a_dns_name_or_an_ip_address_with_no_socket_url_login_or_port() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let long = format!("{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(61));
    assert_eq!(long.len(), 253);
    // An IPv6 address has no brackets (13.13): it holds `:`, and it is the only text with `:` that passes.
    for ok in [
        "keydb",
        "KeyDB",
        "10.0.0.5",
        "127.0.0.1",
        "localhost",
        "a-b.c.example.org",
        "0",
        &long,
        "::1",
        "2001:db8::1",
        "fe80::1",
        "::ffff:10.0.0.5",
    ] {
        assert_eq!(fx.errors(&set(&base, "redis.host", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    for bad in [
        "",
        " ",
        "key db",
        " keydb",
        "keydb ",
        "/var/run/redis.sock",
        "/",
        "redis://keydb",
        "rediss://keydb",
        "unix:///tmp/redis.sock",
        "user@keydb",
        "@keydb",
        "keydb?db=1",
        "keydb:6379",
        ":6379",
        "keydb/",
        "keydb.",
        "-keydb",
        "k_db",
        &format!("a{long}"),
    ] {
        let e = fx.one(&set(&base, "redis.host", &quoted(bad)));
        assert!(e.starts_with("redis \"cache\".host: expected "), "{bad}: {e}");
        assert!(e.contains(&format!("found {}", quoted(bad))) || bad.is_empty(), "{bad}: {e}");
    }
    // An IPv6 address in brackets, with a port or with a zone, and an IPv4 address with a port, are refused: the host
    // has no port and no brackets.
    for bad in ["[::1]", "[::1]:6379", "10.0.0.5:6379", "fe80::1%eth0", "::1 ", "localhost:6379"] {
        let text = set(&base, "redis.host", &quoted(bad));
        let e = fx.one(&text);
        assert!(e.starts_with("redis \"cache\".host: expected "), "{bad}: {e}");
    }
    // The engine refuses such a text first. The check of stage 2 is a second guard, with its own text.
    assert_eq!(
        crate::config::stage2::check_redis_host("10.0.0.5:6379").as_deref(),
        Some(
            "expected a DNS name or an IP address that does not start with \"/\" and holds none of \"://\", \"@\", \"?\" and a blank, and a \":\" only in an IPv6 address with no brackets, found \"10.0.0.5:6379\""
        )
    );
    // The check of stage 2 alone, for each refusal of 13.13.
    for bad in ["/x", "a://b", "a@b", "a?b", "a:b", "a b", "a\tb", "[::1]", "::1:x", ":::1", "1.2.3.4:5"] {
        assert!(crate::config::stage2::check_redis_host(bad).is_some(), "{bad}");
    }
    for ok in ["keydb", "10.0.0.5", "a.b", "::1", "2001:db8::1", "::", "::ffff:127.0.0.1"] {
        assert!(crate::config::stage2::check_redis_host(ok).is_none(), "{ok}");
    }
}

#[test]
fn k26_the_list_keys_has_1_to_256_patterns_and_a_prefix_of_one_byte_or_more() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for n in [1, 256] {
        let text = set(&base, "redis.keys", &list(&names("k", n)));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{n}");
        let text = set(&base, "redis.keys", &list(&(0..n).map(|i| format!("p{i}:*")).collect::<Vec<_>>()));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{n}");
    }
    for n in [0, 257] {
        let e = fx.one(&set(&base, "redis.keys", &list(&names("k", n))));
        assert!(
            e.starts_with("redis \"cache\".keys: expected a list of 1 to 256 texts, each of 1 to 512 bytes"),
            "{n}: {e}"
        );
    }
    for ok in ["a", "a*", "rpc:ban:*", "A:b/c.d-e_f", "a{b}", "a$b%c", "a^b", "a|b", "a(b)", &"k".repeat(512), "é"] {
        let text = set(&base, "redis.keys", &format!("[\"{ok}\"]"));
        let errors = fx.errors(&text);
        // A byte outside printable ASCII stops at the engine, with the message of the type.
        assert_eq!(errors.is_empty(), ok != "é", "{ok}: {errors:?}");
    }
    let rule = "expected a key pattern of 1 to 512 printable ASCII bytes with at most one final \"*\", found";
    for bad in ["a*b", "*a*", "a**", "a?", "a[b]", "a]", "a\\\\b", "a b", "a?b*"] {
        let text = set(&base, "redis.keys", &format!("[\"rpc:*\", \"{bad}\"]"));
        assert_eq!(
            fx.one(&text),
            format!("redis \"cache\".keys: {rule} \"{bad}\" (line {})", attr_line(&text, "keys"))
        );
    }
    // The text of 513 bytes, an empty item and a tab stop at the engine, with the message of the type.
    for bad in [&"k".repeat(513), "", "a\\tb"] {
        let e = fx.one(&set(&base, "redis.keys", &format!("[\"{bad}\"]")));
        assert!(
            e.starts_with("redis \"cache\".keys: expected a list of 1 to 256 texts, each of 1 to 512 bytes"),
            "{e}"
        );
    }
    // `*` alone has no prefix.
    let text = set(&base, "redis.keys", "[\"*\"]");
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".keys: expected a key pattern with a prefix of 1 byte or more, found \"*\" (line {})",
            attr_line(&text, "keys")
        )
    );
    // The first bad item gives the error.
    let text = set(&base, "redis.keys", "[\"*\", \"a?\"]");
    assert!(fx.one(&text).contains("with a prefix of 1 byte or more, found \"*\""));
    // A repeated item: the comparison is exact and case-sensitive.
    let text = set(&base, "redis.keys", "[\"a:*\", \"b\", \"a:*\"]");
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".keys: expected a list with no repeated item, found \"a:*\" more than once (line {})",
            attr_line(&text, "keys")
        )
    );
    assert_eq!(fx.errors(&set(&base, "redis.keys", "[\"a:*\", \"A:*\", \"a:\", \"a\"]")), Vec::<String>::new());
}

#[test]
fn k26_the_list_redact_has_0_to_256_patterns_and_star_alone_is_valid() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for n in [0, 1, 256] {
        let text = set(&base, "redis.redact", &list(&names("r", n)));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{n}");
    }
    let e = fx.one(&set(&base, "redis.redact", &list(&names("r", 257))));
    assert!(e.starts_with("redis \"cache\".redact: expected a list of 0 to 256 texts, each of 1 to 512 bytes"), "{e}");
    // `*` alone redacts each key. A pattern can be outside `keys` or inside a pattern of `keys`.
    for ok in ["*", "rpc:token:*", "rpc:ban:secret", "other:*", "r*"] {
        let text = set(&base, "redis.redact", &format!("[\"{ok}\"]"));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    let rule = "expected a key pattern of 1 to 512 printable ASCII bytes with at most one final \"*\", found";
    for bad in ["a*b", "*a*", "a?", "a[b]", "a b"] {
        let text = set(&base, "redis.redact", &format!("[\"{bad}\"]"));
        assert_eq!(
            fx.one(&text),
            format!("redis \"cache\".redact: {rule} \"{bad}\" (line {})", attr_line(&text, "redact"))
        );
    }
    let text = set(&base, "redis.redact", "[\"x\", \"*\", \"x\"]");
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".redact: expected a list with no repeated item, found \"x\" more than once (line {})",
            attr_line(&text, "redact")
        )
    );
    // The same item in `keys` and in `redact` is valid: the lists are separate.
    assert!(fx.errors(&set(&base, "redis.redact", "[\"hb:*\", \"rpc:ban:*\"]")).is_empty());
    // `*` redacts each key, also with `keys` set.
    let loaded = fx.load(&set(&base, "redis.redact", "[\"*\"]")).unwrap();
    assert!(loaded.config.redis_sources[0].key_lists.is_redacted(b"hb:1"));
}

#[test]
fn k26_the_user_default_is_refused_from_each_form_and_the_rule_of_the_characters_holds() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let message = "expected an ACL user other than \"default\", found \"default\"";
    // From V.
    let text = use_form(&base, "user_file", "user", "\"default\"");
    assert_eq!(fx.one(&text), format!("redis \"cache\".user: {message} (line {})", attr_line(&text, "user")));
    // From E.
    let text = use_form(&base, "user_file", "user_env", "\"RDS_USER\"");
    let e = fx.load_env(&text, &[("RDS_USER", "default")]).unwrap_err();
    assert_eq!(e, [format!("redis \"cache\".user: {message} (line {})", attr_line(&text, "user_env"))]);
    // From F.
    crate::config::test_support::write_file(fx.dir.path().join("user-default"), "default\n").unwrap();
    let text = use_form(&base, "user_file", "user_file", &quoted(&fx.path("user-default")));
    let e = fx.errors(&text);
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0], format!("redis \"cache\".user: {message} (line {})", attr_line(&text, "user_file")));
    // The name `Default` and the names that contain `default` are valid: the rule is exact.
    for ok in ["Default", "default2", "my-default", "DEFAULT"] {
        assert_eq!(fx.errors(&use_form(&base, "user_file", "user", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    // 1 to 128 bytes from `!` to `~`.
    for ok in ["a", "!", "~", "a:b@c.d", &"u".repeat(128)] {
        assert_eq!(fx.errors(&use_form(&base, "user_file", "user", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    for bad in ["", " ", "a b", &"u".repeat(129), "é", "a\u{7f}"] {
        let e = fx.one(&use_form(&base, "user_file", "user", &quoted(bad)));
        assert!(e.starts_with("redis \"cache\".user: expected "), "{bad}: {e}");
    }
    // A value of E with a blank or a character outside the range, after the read.
    let text = use_form(&base, "user_file", "user_env", "\"RDS_USER\"");
    for bad in ["a b", "é", "a\tb"] {
        let e = fx.load_env(&text, &[("RDS_USER", bad)]).unwrap_err();
        assert_eq!(e.len(), 1, "{bad}: {e:?}");
        assert!(e[0].starts_with("redis \"cache\".user: expected "), "{bad}: {e:?}");
    }
    let e = fx.load_env(&text, &[("RDS_USER", "é")]).unwrap_err();
    assert!(e[0].contains("expected an ACL user of 1 to 128 bytes from \"!\" to \"~\", found \"é\""), "{e:?}");
    // A file that holds `default` also stops a mode that reads the value, and only that mode.
    let loaded = load_mode(
        &fx,
        &use_form(&base, "user_file", "user_file", &quoted(&fx.path("user-default"))),
        ReadMode::StoreCommands,
    );
    assert!(loaded.is_ok());
}

#[test]
fn k26_an_unknown_key_and_a_duplicate_key_stop_the_start() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for (name, value) in [
        ("url", "\"redis://keydb:6379\""),
        ("database", "0"),
        ("db", "0"),
        ("client_name", "\"hune\""),
        ("cluster", "true"),
        ("sentinel", "true"),
        ("username", "\"x\""),
        ("socket", "\"/x\""),
        ("tls_ca_file", "\"/x\""),
    ] {
        let text = add_line(&base, "  host ", &format!("  {name} = {value}"));
        let e = fx.one(&text);
        assert!(e.starts_with(&format!("redis \"cache\".{name}: unknown attribute")), "{e}");
    }
    let text = add_line(&base, "  keys ", "  keys = [\"x\"]");
    let errors = fx.errors(&text);
    assert!(errors.iter().any(|e| e.contains("duplicate attribute")), "{errors:?}");
    let at = base.rfind("  tls {").unwrap();
    let text = format!("{}  options {{\n  }}\n\n{}", &base[..at], &base[at..]);
    let e = fx.one(&text);
    assert!(e.starts_with("redis \"cache\".options: unknown block"), "{e}");
    let text = replace_once(&base, "    ca_file = ", "    server_name = \"keydb\"\n    ca_file = ");
    let e = fx.one(&text);
    assert!(e.starts_with("redis \"cache\".tls.server_name: unknown attribute"), "{e}");
}

// ---------------------------------------------------------------------------------------
// The modes of the keys: tls_mode, account_check.
// ---------------------------------------------------------------------------------------

#[test]
fn k26_each_tls_mode_has_the_keys_that_it_needs_and_none_that_it_forbids() {
    let fx = Fx::new();
    for (mode, tls) in [("verify-full", true), ("disable", false)] {
        let base = if tls { open_file(&fx) } else { disabled_file(&fx) };
        assert_eq!(fx.errors(&base), Vec::<String>::new(), "{mode}");
        // The CA file is read and checked as the other CA files are.
        if tls {
            let e = fx.one(&set(&base, "redis.tls.ca_file", "\"/nonexistent/ca.crt\""));
            assert!(e.starts_with("redis \"cache\".tls.ca_file: "), "{e}");
            crate::config::test_support::write_file(fx.dir.path().join("bad.pem"), "not a certificate\n").unwrap();
            let e = fx.one(&set(&base, "redis.tls.ca_file", &quoted(&fx.path("bad.pem"))));
            assert!(e.starts_with("redis \"cache\".tls.ca_file: "), "{e}");
            let e = fx.one(&set(&base, "redis.tls.ca_file", "\"relative.pem\""));
            assert!(e.contains("expected an absolute path"), "{e}");
        }
    }
}

#[test]
fn k26_each_account_check_value_loads() {
    use hune_source::RedisAccountCheck;
    let fx = Fx::new();
    for (value, want) in [("acl", RedisAccountCheck::Acl), ("none", RedisAccountCheck::None)] {
        let text = set(&open_file(&fx), "redis.account_check", &quoted(value));
        assert_eq!(fx.load(&text).unwrap().config.redis_sources[0].account_check, want, "{value}");
    }
}

// ---------------------------------------------------------------------------------------
// The contradictions C14, C15 and C80 to C84.
// ---------------------------------------------------------------------------------------

#[test]
fn k26_c14_the_file_has_one_to_sixty_four_source_blocks_in_all_of_the_five_kinds() {
    let fx = Fx::new();
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let body = |text: String, opening: &str| text.split_once(opening).unwrap().1.to_string();
    let pg_body = body(fx.substitute(&postgres::block(false)), "postgres \"metrics\" {");
    let mg_body = body(fx.substitute(&mongodb::block(false, false)), "mongodb \"events\" {");
    let kf_body = body(fx.substitute(&kafka::block(false)), "kafka \"events\" {");
    let rd_body = body(fx.substitute(&block(false)), "redis \"cache\" {");
    let many = |counts: [usize; 5]| {
        let mut text = head.to_string();
        for i in 0..counts[0] {
            text.push_str(&format!("\nclickhouse \"c{i}\" {{{ch}"));
        }
        for i in 0..counts[1] {
            text.push_str(&format!("\npostgres \"p{i}\" {{{pg_body}"));
        }
        for i in 0..counts[2] {
            text.push_str(&format!("\nmongodb \"m{i}\" {{{mg_body}"));
        }
        for i in 0..counts[3] {
            text.push_str(&format!("\nkafka \"k{i}\" {{{kf_body}"));
        }
        for i in 0..counts[4] {
            text.push_str(&format!("\nredis \"r{i}\" {{{rd_body}"));
        }
        text
    };
    let all = "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all";
    // 64 in all, of the five kinds.
    let loaded = fx.load(&many([13, 13, 13, 13, 12])).unwrap();
    assert_eq!((loaded.config.clickhouse.len(), loaded.config.redis_sources.len()), (13, 12));
    // Only redis blocks: one is enough, and 64 are enough.
    assert_eq!(fx.load(&many([0, 0, 0, 0, 1])).unwrap().config.redis_sources.len(), 1);
    assert_eq!(fx.load(&many([0, 0, 0, 0, 64])).unwrap().config.redis_sources.len(), 64);
    // 65 in all is a contradiction; 65 of one kind is an error of the engine.
    assert_eq!(
        fx.one(&many([13, 13, 13, 13, 13])),
        format!("clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis: {all}, found 65")
    );
    assert_eq!(fx.one(&many([0, 0, 0, 0, 65])), "redis: expected 0 to 64 blocks `redis \"<label>\"`, found 65");
    assert_eq!(
        fx.one(&many([0, 0, 0, 0, 0])),
        format!("clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis: {all}, found 0")
    );
}

#[test]
fn k26_stage_2_gives_the_pep_the_redis_block_as_the_server_does() {
    // 11.36r: a `redis` block is a node `source:<id>`. Stage 2 (check-config) and the start of `serve` build the same
    // inputs of the PEP, so the check of the action document sees the block.
    let fx = Fx::new();
    let text = authzen_file(&fx);
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, &text).unwrap();
    let env = CapturedEnvironment::default();
    let checked = hclconf::check_file_with(&file, &crate::config::keys::SCHEMA, &env, ReadMode::All.engine()).unwrap();
    let stage = crate::config::stage2::run(&checked, ReadMode::All).unwrap();
    let from_stage2 = crate::config::stage2::pep_inputs(&checked, &stage).unwrap();
    let loaded = load_with(&file, &env, ReadMode::All).unwrap();
    let from_config = crate::access::PepInputs::from_config(&loaded.config).unwrap().unwrap();
    assert_eq!(from_stage2.sources, from_config.sources);
    let redis: Vec<&crate::access::SourceInfo> =
        from_config.sources.iter().filter(|s| s.kind == hune_source::SourceKind::Redis).collect();
    assert_eq!(redis.len(), 1, "{:?}", from_config.sources);
    assert_eq!(
        (redis[0].id.as_str(), redis[0].label.as_str(), redis[0].max_rows, redis[0].max_seconds),
        ("cache", "Cache", 10_000, 30)
    );
    let doc = from_config.build_document().unwrap().to_value();
    let paths: Vec<&str> = doc["resources"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert!(paths.contains(&"source:cache"), "{paths:?}");
}

#[test]
fn k26_c15_the_action_document_never_sees_two_sources_with_one_label() {
    // In the mode `authzen`, the duplicate label is the only error: the check of the action document does not add one.
    let fx = Fx::new();
    let text = replace_once(&authzen_file(&fx), "redis \"cache\" {", "redis \"prod\" {");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("duplicate label"), "{errors:?}");
}

#[test]
fn k26_c15_a_label_is_unique_across_the_five_kinds() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Later than a clickhouse block.
    let text = replace_once(&base, "redis \"cache\" {", "redis \"prod\" {");
    let first = line_of(&text, "clickhouse \"prod\" {");
    let second = line_of(&text, "redis \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"prod\": duplicate label; the first block with this label is `clickhouse \"prod\"` at line {first} (line {second})"
        )
    );
    // Later than a mongodb, a postgres and a kafka block.
    for (other, kind_block, old) in [
        ("mongodb", fx.substitute(&mongodb::block(false, false)), "mongodb \"events\" {"),
        ("postgres", fx.substitute(&postgres::block(false)), "postgres \"metrics\" {"),
        ("kafka", fx.substitute(&kafka::block(false)), "kafka \"events\" {"),
    ] {
        let text = append(&base, &kind_block);
        let text = replace_once(&text, old, &format!("{other} \"cache\" {{"));
        let first = line_of(&text, "redis \"cache\" {");
        let second = line_of(&text, &format!("{other} \"cache\" {{"));
        assert_eq!(
            fx.one(&text),
            format!(
                "{other} \"cache\": duplicate label; the first block with this label is `redis \"cache\"` at line {first} (line {second})"
            )
        );
    }
    // The first block in the file owns the label, also when it is a redis block.
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let rd = fx.substitute(&block(false)).replace("redis \"cache\"", "redis \"prod\"");
    let text = format!("{head}\n{rd}\nclickhouse \"prod\" {{{ch}");
    let first = line_of(&text, "redis \"prod\" {");
    let second = line_of(&text, "clickhouse \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\": duplicate label; the first block with this label is `redis \"prod\"` at line {first} (line {second})"
        )
    );
    // The same label inside one kind stays an error of the engine.
    let text = append(&base, &fx.substitute(&block(false)));
    let e = fx.one(&text);
    assert!(e.starts_with("redis \"cache\": duplicate label; the first block with this label is at line"), "{e}");
}

#[test]
fn k26_c80_the_block_tls_exists_only_with_verify_full() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // verify-full without the block.
    let text = remove_tls_of_redis(&base);
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".tls: missing block; expected when `redis \"cache\".tls_mode` is \"verify-full\" (line {})",
            line_of(&text, "redis \"cache\" {")
        )
    );
    // disable with the block.
    let text = set(&base, "redis.tls_mode", "\"disable\"");
    let tls_line = text.lines().enumerate().filter(|(_, l)| *l == "  tls {").map(|(i, _)| i + 1).last().unwrap();
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".tls: not permitted when `redis \"cache\".tls_mode` is \"disable\"; the key is only for `redis \"cache\".tls_mode` = \"verify-full\" (line {tls_line})"
        )
    );
    // disable without the block is valid.
    assert!(fx.errors(&disabled_file(&fx)).is_empty());
}

#[test]
fn k26_c81_the_memory_budget_is_at_least_two_times_the_result_bytes_of_each_source() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // The ClickHouse block has the same limit: C11 also finds it.
    let text = set(&base, "server.max_result_memory_bytes", "33554432");
    let text = set(&text, "redis.max_result_bytes", "33554432");
    let errors = fx.errors(&text);
    assert!(
        errors.contains(
            &"server.max_result_memory_bytes, redis \"cache\".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `redis \"cache\".max_result_bytes` (33554432)".to_string()
        ),
        "{errors:#?}"
    );
    // The exact limit (2 x) is valid.
    let text = set(&text, "redis.max_result_bytes", "16777216");
    let text = set(&text, "clickhouse.max_result_bytes", "16777216");
    assert!(fx.errors(&text).is_empty());
    let text = set(&text, "redis.max_result_bytes", "16777217");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("(33554432) is less than 2 x `redis \"cache\".max_result_bytes` (16777217)"));
}

#[test]
fn k26_c82_the_value_for_each_subject_is_at_most_max_concurrent() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let text = set(&base, "redis.max_concurrent_per_subject", "20");
    assert_eq!(
        fx.one(&text),
        "redis \"cache\".max_concurrent_per_subject, redis \"cache\".max_concurrent: `redis \"cache\".max_concurrent_per_subject` (20) is more than `redis \"cache\".max_concurrent` (4)"
    );
    assert!(fx.errors(&set(&base, "redis.max_concurrent_per_subject", "4")).is_empty());
    let text = set(&set(&base, "redis.max_concurrent_per_subject", "256"), "redis.max_concurrent", "256");
    assert!(fx.errors(&text).is_empty());
}

#[test]
fn k26_c83_max_concurrent_per_subject_exists_only_in_the_mode_authzen() {
    let fx = Fx::new();
    let text = append(&fx.local(), &fx.substitute(&block(true)));
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".max_concurrent_per_subject: not permitted when `access.mode` is \"open\"; the key is only for `access.mode` = \"authzen\" (line {})",
            attr_line(&text, "max_concurrent_per_subject")
        )
    );
    let text = remove(&authzen_file(&fx), "redis.max_concurrent_per_subject");
    assert_eq!(
        fx.one(&text),
        format!(
            "redis \"cache\".max_concurrent_per_subject: missing attribute; expected an integer from 1 to 256 (line {})",
            line_of(&text, "redis \"cache\" {")
        )
    );
}

#[test]
fn k26_c84_one_value_fits_in_the_bytes_of_one_result() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = set(&set(&base, "redis.max_value_bytes", "67108864"), "redis.max_result_bytes", "33554432");
    assert_eq!(
        fx.one(&text),
        "redis \"cache\".max_value_bytes, redis \"cache\".max_result_bytes: `redis \"cache\".max_value_bytes` (67108864) is more than `redis \"cache\".max_result_bytes` (33554432)"
    );
    // Equal values are valid.
    let text = set(&set(&base, "redis.max_value_bytes", "33554432"), "redis.max_result_bytes", "33554432");
    assert!(fx.errors(&text).is_empty());
    let text = set(&set(&base, "redis.max_value_bytes", "1048577"), "redis.max_result_bytes", "1048576");
    assert_eq!(fx.errors(&text).len(), 1);
}

#[test]
fn k26_stage_2_and_3_do_not_run_when_the_stage_before_has_an_error() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // A wrong range (stage 1) and a duplicate label (stage 3): only the first one shows.
    let text = replace_once(&base, "redis \"cache\" {", "redis \"prod\" {");
    let text = set(&text, "redis.scan_count", "0");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("redis \"prod\".scan_count:"));
    // A bad item of a list (stage 2) hides C84 (stage 3).
    let text = set(&set(&base, "redis.max_value_bytes", "67108864"), "redis.max_result_bytes", "33554432");
    let text = set(&text, "redis.keys", "[\"a?\"]");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("expected a key pattern of 1 to 512"), "{errors:?}");
}

// ---------------------------------------------------------------------------------------
// The warnings W18 and W19.
// ---------------------------------------------------------------------------------------

#[test]
fn k26_w18_account_check_none() {
    let fx = Fx::new();
    let base = set(&open_file(&fx), "redis.account_check", "\"none\"");
    let loaded = fx.load(&base).unwrap();
    let w = redis_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "redis \"cache\".account_check");
    assert_eq!(
        w[0].message,
        "redis \"cache\".account_check is none: the probe does not check that the account only reads."
    );
    // The warning has no condition on the host or on TLS.
    let loaded = fx.load(&set(&base, "redis.host", "\"127.0.0.1\"")).unwrap();
    assert_eq!(redis_warnings(&loaded).len(), 1);
    // No warning with `acl`.
    assert!(redis_warnings(&fx.load(&open_file(&fx)).unwrap()).is_empty());
}

#[test]
fn k26_w19_tls_mode_disable_for_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let base = disabled_file(&fx);
    let loaded = fx.load(&base).unwrap();
    let w = redis_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "redis \"cache\".tls_mode");
    assert_eq!(
        w[0].message,
        "redis \"cache\".tls_mode is disable for a host that is not a loopback address: the password and the values cross the network in clear text."
    );
    assert_eq!(loaded.warnings.last().unwrap().key, "redis \"cache\".tls_mode");
    // The IPv6 loopback address `::1` is a loopback address too (13.13 accepts an IPv6 address with no brackets).
    for host in ["127.0.0.1", "127.9.9.9", "localhost", "LocalHost", "::1", "0:0:0:0:0:0:0:1"] {
        let loaded = fx.load(&set(&base, "redis.host", &quoted(host))).unwrap();
        assert!(redis_warnings(&loaded).is_empty(), "{host}");
    }
    // A host that is not a loopback address, also an IP address. An IPv4 address in the IPv6 form is not a loopback
    // address of IPv6: the warning is the safe side.
    for host in ["10.0.0.5", "128.0.0.1", "localhost.example.org", "keydb", "2001:db8::1", "::", "::ffff:127.0.0.1"] {
        let loaded = fx.load(&set(&base, "redis.host", &quoted(host))).unwrap();
        assert_eq!(redis_warnings(&loaded).len(), 1, "{host}");
    }
    // No warning with verify-full.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(redis_warnings(&loaded).is_empty());
}

#[test]
fn k26_w18_and_w19_come_together_in_the_order_of_the_table_after_w9_and_w11() {
    let fx = Fx::new();
    let text = set(&disabled_file(&fx), "redis.account_check", "\"none\"");
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["access.mode", "redis \"cache\".account_check", "redis \"cache\".tls_mode"]);
    // With the block `geomap` and a Kafka block that warns, W9 and W10 come before W18.
    let geomap = "geomap {\n  tile_url    = \"https://tiles.example.org/osm/{z}/{x}/{y}.png\"\n  attribution = \"Map tiles: example.org\"\n  max_zoom    = 19\n}";
    let kafka = kafka::block(false)
        .replace("tls_mode                   = \"verify-full\"", "tls_mode                   = \"disable\"");
    let kafka = replace_once(&kafka, "\n  tls {\n    ca_file = \"/run/secrets/kafka-events-ca/ca.crt\"\n  }\n", "");
    let kafka = fx.substitute(&kafka);
    let text = append(&append(&text, geomap), &kafka);
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "access.mode",
            "geomap.tile_url",
            "kafka \"events\".tls_mode",
            "redis \"cache\".account_check",
            "redis \"cache\".tls_mode"
        ]
    );
}

// ---------------------------------------------------------------------------------------
// The reference document.
// ---------------------------------------------------------------------------------------

#[test]
fn k26_the_reference_document_has_the_rows_of_13_12r() {
    let doc = REFERENCE_DOC;
    for row in [
        "| `redis \"<id>\"` | 0 to 64 | always | never |",
        "| `redis \"<id>\".tls` | 0 or 1 | `tls_mode = \"verify-full\"` of the block | `tls_mode = \"disable\"` of the block |",
        "| `redis \"<id>\".host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | `\"keydb\"` |",
        "| `redis \"<id>\".user` | a text of 1 to 128 bytes with no space and no control character | no | V, E, F | always | never | `user_file = \"/run/secrets/redis-cache/username\"` |",
        "| `redis \"<id>\".password` | a text of 1 to 1024 bytes | yes | E, F | always | never | `password_file = \"/run/secrets/redis-cache/password\"` |",
        "| `redis \"<id>\".keys` | a list of 1 to 256 texts, each of 1 to 512 bytes of printable ASCII | no | V | always | never | `[\"rpc:ban:*\", \"hb:*\"]` |",
        "| `redis \"<id>\".redact` | a list of 0 to 256 texts, each of 1 to 512 bytes of printable ASCII | no | V | always | never | `[\"rpc:token:*\"]` |",
        "| `redis \"<id>\".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `tls_mode = \"verify-full\"` | `tls_mode = \"disable\"` |",
        "| `redis \"<id>\".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = \"authzen\"` | `access.mode = \"open\"` | `2` |",
    ] {
        assert!(doc.contains(row), "{row}");
    }
    // Each key of the block has its reference value of 13.12r.
    let values = [
        ("label", "`\"Cache\"`"),
        ("host", "`\"keydb\"`"),
        ("port", "`6379`"),
        ("tls_mode", "`\"verify-full\"`"),
        ("account_check", "`\"acl\"`"),
        ("connect_timeout", "`\"5s\"`"),
        ("max_execution_time", "`\"30s\"`"),
        ("max_result_rows", "`10000`"),
        ("max_result_bytes", "`16777216`"),
        ("max_value_bytes", "`1048576`"),
        ("max_scan_steps", "`10000`"),
        ("scan_count", "`100`"),
        ("max_concurrent", "`4`"),
        ("queue_wait", "`\"5s\"`"),
    ];
    for (key, value) in values {
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| `redis \"<id>\".{key}` |")))
            .unwrap_or_else(|| panic!("{key}"));
        assert!(row.contains(&format!("| {value} |")), "{row}");
    }
    // The reference files hold no `redis` block.
    assert!(!LOCAL.contains("redis") && !DISTRIBUTED.contains("redis"));
}

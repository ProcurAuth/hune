// SPDX-License-Identifier: MIT OR Apache-2.0
//! The block `mysql "<id>"` (13.12e), the contradictions C4, C10, C11 and C30, the warning W8, the output of
//! `print-config` and the reference document.
//!
//! Each test starts from the example file LOCAL (mode `open`) or DISTRIBUTED (mode `authzen`) and the example
//! block of 13.12e. The secret files that the block names exist in the test directory.

use super::*;

/// The example block of 13.12e. `authzen` keeps the key `max_concurrent_per_subject`, which the mode `open` forbids.
pub(super) fn block(authzen: bool) -> String {
    let mut text = r#"mysql "shop" {
  label                      = "Shop"
  host                       = "hune-mysql-ro"
  port                       = 3306
  database                   = "shop"
  user_file                  = "/run/secrets/mysql-shop/username"
  password_file              = "/run/secrets/mysql-shop/password"
  auth_plugin                = "caching_sha2_password"
  tls_mode                   = "verify-full"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6
  ca_file                    = "/run/secrets/mysql-shop-ca/ca.crt"
}
"#
    .to_string();
    if !authzen {
        text = text.replace("  max_concurrent_per_subject = 6\n", "");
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

/// Remove the key `ca_file` of the block `mysql`.
fn remove_tls_of_mysql(text: &str) -> String {
    remove(text, "mysql.ca_file")
}

/// The file LOCAL with the example block, without TLS: `tls_mode = "disable"`, no block `tls` and the plugin
/// `mysql_native_password` (C30 refuses `caching_sha2_password` without TLS).
fn disabled_file(fx: &Fx) -> String {
    let text = set(&remove_tls_of_mysql(&open_file(fx)), "mysql.tls_mode", "\"disable\"");
    set(&text, "mysql.auth_plugin", "\"mysql_native_password\"")
}

/// Give the attribute `old` of the block `mysql` another name and another value, for example `user_file` to `user_env`.
fn use_form(text: &str, old: &str, new: &str, rhs: &str) -> String {
    let at = locate(text, "mysql", old).unwrap_or_else(|| panic!("{old}"));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[at] = format!("  {new} = {rhs}");
    lines.join("\n") + "\n"
}

/// Add an attribute line before the line `before` of the block `mysql`.
fn add_line(text: &str, before: &str, line: &str) -> String {
    replace_once(text, before, &format!("{line}\n{before}"))
}

/// The lines of `print-config` for the block `mysql "shop"`, with the paths of the example.
fn mysql_lines(fx: &Fx, loaded: &LoadedConfig) -> Vec<String> {
    fx.back(&render_print_config(loaded))
        .lines()
        .filter(|l| l.starts_with("mysql \"shop\""))
        .map(str::to_string)
        .collect()
}

/// The warnings of the block `mysql "shop"`.
fn mysql_warnings(loaded: &LoadedConfig) -> Vec<&Warning> {
    loaded.warnings.iter().filter(|w| w.key.starts_with("mysql")).collect()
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
fn my_the_example_block_loads_in_the_mode_open_and_in_the_mode_authzen_and_gives_no_warning() {
    let fx = Fx::new();
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "access.mode"), "{:?}", loaded.warnings);
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "server.listen"), "{:?}", loaded.warnings);
}

#[test]
fn my_the_typed_value_holds_each_key_and_the_bytes_of_the_ca_file() {
    use hune_source::{MySqlAuthPlugin, MySqlTlsMode};
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert_eq!(loaded.config.mysql_sources.len(), 1);
    let m = &loaded.config.mysql_sources[0];
    assert_eq!(m.id.to_string(), "shop");
    assert_eq!(
        (m.label.as_str(), m.host.as_str(), m.port, m.database.as_str()),
        ("Shop", "hune-mysql-ro", 3306, "shop")
    );
    assert_eq!((m.user.as_str(), m.password.as_str()), ("hune_ro", "myspass"));
    assert_eq!((m.auth_plugin, m.tls_mode), (MySqlAuthPlugin::CachingSha2Password, MySqlTlsMode::VerifyFull));
    assert_eq!(m.tls_ca_pem.as_deref(), Some(CA_A.as_bytes()));
    assert_eq!(m.limits.connect_timeout, Duration::from_secs(5));
    assert_eq!(m.limits.max_execution_time, Duration::from_secs(60));
    assert_eq!(
        (m.limits.max_result_rows, m.limits.max_result_bytes, m.max_query_size),
        (100_000, 33_554_432, 1_048_576)
    );
    assert_eq!((m.limits.max_concurrent, m.limits.queue_wait), (16, Duration::from_secs(5)));
    assert_eq!(m.limits.max_concurrent_per_subject, Some(6));
    // The mode `open` has no key per subject.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert_eq!(loaded.config.mysql_sources[0].limits.max_concurrent_per_subject, None);
    // The other values of the closed enums. `disable` has no CA bytes.
    let m = &fx.load(&disabled_file(&fx)).unwrap().config.mysql_sources[0];
    assert_eq!(
        (m.tls_mode, m.auth_plugin, m.tls_ca_pem.as_ref()),
        (MySqlTlsMode::Disable, MySqlAuthPlugin::MysqlNativePassword, None)
    );
    let text = set(&open_file(&fx), "mysql.auth_plugin", "\"mysql_native_password\"");
    let m = &fx.load(&text).unwrap().config.mysql_sources[0];
    assert_eq!((m.auth_plugin, m.tls_mode), (MySqlAuthPlugin::MysqlNativePassword, MySqlTlsMode::VerifyFull));
}

#[test]
fn my_print_config_gives_each_key_with_its_source_and_hides_the_password() {
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    // The lines of 13.20, in the order of the key table.
    let expected = [
        "mysql \"shop\".label = \"Shop\"  # file",
        "mysql \"shop\".host = \"hune-mysql-ro\"  # file",
        "mysql \"shop\".port = 3306  # file",
        "mysql \"shop\".database = \"shop\"  # file",
        "mysql \"shop\".user = \"hune_ro\"  # file:/run/secrets/mysql-shop/username",
        "mysql \"shop\".password = <hidden>  # file:/run/secrets/mysql-shop/password",
        "mysql \"shop\".auth_plugin = \"caching_sha2_password\"  # file",
        "mysql \"shop\".tls_mode = \"verify-full\"  # file",
        "mysql \"shop\".ca_file = \"/run/secrets/mysql-shop-ca/ca.crt\"  # file",
        "mysql \"shop\".connect_timeout = \"5s\"  # file",
        "mysql \"shop\".max_execution_time = \"1m\"  # file",
        "mysql \"shop\".max_result_rows = 100000  # file",
        "mysql \"shop\".max_result_bytes = 33554432  # file",
        "mysql \"shop\".max_query_size = 1048576  # file",
        "mysql \"shop\".max_concurrent = 16  # file",
        "mysql \"shop\".queue_wait = \"5s\"  # file",
        "mysql \"shop\".max_concurrent_per_subject = 6  # file",
    ];
    assert_eq!(mysql_lines(&fx, &loaded), expected);
    let out = render_print_config(&loaded);
    assert!(!out.contains("myspass"));
    // The start log shows the source of each value that does not come from the file, and no secret.
    let config = start_log_config_json(&loaded);
    assert!(!config.contains("myspass"));
    assert!(config.contains("\"mysql \\\"shop\\\".password\":\"<hidden>\""), "{config}");
    assert!(config.contains("\"mysql \\\"shop\\\".port\":3306"), "{config}");
    let sources = fx.back(&start_log_sources_json(&loaded));
    assert!(sources.contains("\"mysql \\\"shop\\\".password\":\"file:/run/secrets/mysql-shop/password\""));
    assert!(sources.contains("\"mysql \\\"shop\\\".user\":\"file:/run/secrets/mysql-shop/username\""));
    assert!(!format!("{:?}", loaded.config).contains("myspass"));
    assert!(!format!("{loaded:?}").contains("myspass"));
}

#[test]
fn my_the_forms_env_and_file_show_their_source_and_the_password_stays_hidden() {
    let fx = Fx::new();
    let text = use_form(&open_file(&fx), "user_file", "user_env", "\"MYS_USER\"");
    let text = use_form(&text, "password_file", "password_env", "\"MYS_PASSWORD\"");
    let loaded = fx.load_env(&text, &[("MYS_USER", "role_a"), ("MYS_PASSWORD", "pw-from-env")]).unwrap();
    let out = render_print_config(&loaded);
    assert!(out.contains("mysql \"shop\".user = \"role_a\"  # env:MYS_USER\n"), "{out}");
    assert!(out.contains("mysql \"shop\".password = <hidden>  # env:MYS_PASSWORD\n"), "{out}");
    assert!(!out.contains("pw-from-env"));
    assert!(!format!("{loaded:?}").contains("pw-from-env"));
    let m = &loaded.config.mysql_sources[0];
    assert_eq!((m.user.as_str(), m.password.as_str()), ("role_a", "pw-from-env"));
    // The form V of `user`.
    let text = use_form(&open_file(&fx), "user_file", "user", "\"role_b\"");
    let loaded = fx.load(&text).unwrap();
    assert!(render_print_config(&loaded).contains("mysql \"shop\".user = \"role_b\"  # file\n"));
}

#[test]
fn my_the_blocks_of_the_seven_kinds_come_in_the_order_of_the_table() {
    let fx = Fx::new();
    // The file has the seven kinds in the reverse order, and the blocks mysql "zeta" and "alpha" in that order.
    let loaded = check_table_order(&fx, "mysql");
    let ids: Vec<String> = loaded.config.mysql_sources.iter().map(|m| m.id.to_string()).collect();
    assert_eq!(ids, ["zeta", "alpha"]);
}

#[test]
fn my_a_partial_read_mode_loads_a_block_whose_files_do_not_exist() {
    let fx = Fx::new();
    let text = authzen_file(&fx);
    // The files of the block `mysql` do not exist: only a mode that reads no value of the block can load it.
    let no_secrets = text
        .replace(&fx.path("mys-user"), &fx.path("missing/user"))
        .replace(&fx.path("mys-pw"), &fx.path("missing/pw"));
    let no_files = no_secrets.replace(&fx.path("mys-ca.crt"), &fx.path("missing/ca.crt"));
    assert!(fx.errors(&no_secrets).iter().any(|e| e.starts_with("mysql \"shop\".user: cannot read the file")));
    // The modes of the store commands read no value outside `storage`, and check no value outside it.
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let loaded = load_mode(&fx, &no_files, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        assert_eq!(loaded.config.mysql_sources.len(), 1, "{mode:?}");
        assert!(!render_print_config(&loaded).contains("myspass"));
    }
    // The mode `Nothing` reads no `_env` and no `_file` value, and it checks the CA file, which is a path of the file.
    let loaded = load_mode(&fx, &no_secrets, ReadMode::Nothing).unwrap_or_else(|e| panic!("{e:#?}"));
    let m = &loaded.config.mysql_sources[0];
    assert_eq!((m.user.as_str(), m.password.as_str()), ("", ""));
    assert!(!render_print_config(&loaded).contains("myspass"));
    let e = load_mode(&fx, &no_files, ReadMode::Nothing).unwrap_err();
    assert!(e[0].starts_with("mysql \"shop\".ca_file: cannot read the file"), "{e:?}");
    // A label that is not a source id: the mode `StoreCommands` does not check it and gives no entry.
    let bad = replace_once(&no_files, "mysql \"shop\" {", "mysql \"Bad_Label\" {");
    let loaded = load_mode(&fx, &bad, ReadMode::StoreCommands).unwrap();
    assert!(loaded.config.mysql_sources.is_empty());
    let e = load_mode(&fx, &bad, ReadMode::ImportWrite).unwrap_err();
    assert!(e[0].starts_with("mysql \"Bad_Label\": expected a label that matches"), "{e:?}");
}

// ---------------------------------------------------------------------------------------
// The keys: necessary, forms, secrets, ranges and rules of values.
// ---------------------------------------------------------------------------------------

#[test]
fn my_each_necessary_key_is_necessary_and_the_error_names_it() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let line = line_of(&base, "mysql \"shop\" {");
    let mut count = 0;
    for key in SCHEMA.keys.iter().filter(|k| k.path.starts_with("mysql.")) {
        if key.path == "mysql.max_concurrent_per_subject" {
            continue;
        }
        let (block_path, attr) = key.path.rsplit_once('.').unwrap();
        let at = locate(&base, block_path, attr)
            .or_else(|| locate(&base, block_path, &format!("{attr}_file")))
            .unwrap_or_else(|| panic!("{}", key.path));
        let mut lines: Vec<&str> = base.lines().collect();
        lines.remove(at);
        let text = lines.join("\n") + "\n";
        let shown = key.path.replacen("mysql", "mysql \"shop\"", 1);
        let errors = fx.errors(&text);
        assert_eq!(errors.len(), 1, "{shown}: {errors:?}");
        assert!(errors[0].starts_with(&format!("{shown}: missing ")), "{}", errors[0]);
        assert!(errors[0].ends_with(&format!("(line {line})")), "{}", errors[0]);
        count += 1;
    }
    assert_eq!(count, 16);
    // The key `ca_file` is necessary with `tls_mode = "verify-full"`.
    let e = fx.one(&remove(&base, "mysql.ca_file"));
    assert!(e.starts_with("mysql \"shop\".ca_file: missing attribute; expected an absolute path"), "{e}");
}

#[test]
fn my_the_user_accepts_three_forms_and_the_password_two() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Two forms stop the start.
    let two = base.replace(
        "  user_file                  =",
        "  user                       = \"x\"\n  user_file                  =",
    );
    let e = fx.one(&two);
    assert!(e.starts_with("mysql \"shop\".user: the file gives `user` at line"), "{e}");
    assert!(e.contains("and `user_file`; give exactly one form"), "{e}");
    // The password has no form V.
    let e = fx.one(&use_form(&base, "password_file", "password", "\"/x\""));
    assert!(e.contains("a secret accepts only `password_env` or `password_file`"), "{e}");
    // No form for the password, and no form for the user.
    let text = remove(&base, "mysql.password_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "mysql \"shop\".password: missing secret; give `password_env` or `password_file` (line {})",
            line_of(&text, "mysql \"shop\" {")
        )
    );
    let text = remove(&base, "mysql.user_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "mysql \"shop\".user: missing attribute; give `user`, `user_env` or `user_file` (a text of 1 to 80 bytes with no control character) (line {})",
            line_of(&text, "mysql \"shop\" {")
        )
    );
    // A variable that does not exist, an empty variable, an absent file, an empty file.
    let env_form = |name: &str| use_form(&base, "password_file", "password_env", &quoted(name));
    let e = fx.one(&env_form("MYS_ABSENT"));
    assert_eq!(
        e,
        format!(
            "mysql \"shop\".password: the environment variable MYS_ABSENT is not set (line {})",
            locate(&base, "mysql", "password_file").unwrap() + 1
        )
    );
    let e = fx.load_env(&env_form("MYS_EMPTY"), &[("MYS_EMPTY", "")]).unwrap_err();
    assert!(e[0].contains("the value of the environment variable MYS_EMPTY is empty"), "{e:?}");
    let e = fx.one(&set(&base, "mysql.password_file", "\"/nonexistent/mysql-password\""));
    assert!(e.starts_with("mysql \"shop\".password: cannot read the file /nonexistent/mysql-password:"), "{e}");
    crate::config::test_support::write_file(fx.dir.path().join("empty"), "\n").unwrap();
    let e = fx.one(&set(&base, "mysql.password_file", &quoted(&fx.path("empty"))));
    assert!(e.contains(&format!("the file {} is empty", fx.path("empty"))), "{e}");
    let e = fx.one(&set(&base, "mysql.password_file", "\"relative\""));
    assert!(e.contains("expected an absolute path of 1 to 4096 bytes"), "{e}");
    let e = fx.one(&env_form("SSL_CERT_FILE"));
    assert!(e.contains("SSL_CERT_FILE"), "{e}");
    // The other keys refuse the forms E and F.
    let e = fx.one(&add_line(&base, "  host ", "  label_file = \"/x\""));
    assert!(e.contains("`label` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "database", "database_env", "\"X\""));
    assert!(e.contains("`database` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "auth_plugin", "auth_plugin_file", "\"/x\""));
    assert!(e.contains("`auth_plugin` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "host", "host_env", "\"X\""));
    assert!(e.contains("`host` accepts only a value in the file, not `_env` or `_file`"), "{e}");
}

#[test]
fn my_a_secret_in_clear_text_stops_the_start_and_never_shows() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = use_form(&base, "password_file", "password", "\"hunter2\"");
    let e = fx.one(&text);
    assert_eq!(
        e,
        format!(
            "mysql \"shop\".password: a secret accepts only `password_env` or `password_file`, but the file gives it in clear text (value hidden) (line {})",
            line_of(&text, "password = ")
        )
    );
    assert!(!e.contains("hunter2"));
    // Also with another form.
    let text = text.replace(
        "  password = \"hunter2\"",
        &format!("  password = \"hunter2\"\n  password_file = \"{}\"", fx.path("mys-pw")),
    );
    let e = fx.one(&text);
    assert!(e.contains("in clear text") && !e.contains("hunter2"), "{e}");
}

#[test]
fn my_a_value_outside_its_range_is_refused_with_the_key_the_type_and_the_value() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let cases = [
        ("mysql.port", "0", "an integer from 1 to 65535"),
        ("mysql.port", "65536", "an integer from 1 to 65535"),
        ("mysql.max_concurrent", "257", "an integer from 1 to 256"),
        ("mysql.max_concurrent", "0", "an integer from 1 to 256"),
        ("mysql.max_concurrent_per_subject", "257", "an integer from 1 to 256"),
        ("mysql.max_concurrent_per_subject", "0", "an integer from 1 to 256"),
        ("mysql.max_result_rows", "1000000001", "an integer from 1 to 1000000000"),
        ("mysql.max_result_rows", "0", "an integer from 1 to 1000000000"),
        ("mysql.max_result_bytes", "1048575", "a size in bytes from 1048576 to 1073741824"),
        ("mysql.max_result_bytes", "1073741825", "a size in bytes from 1048576 to 1073741824"),
        ("mysql.max_query_size", "262143", "a size in bytes from 262144 to 16777216"),
        ("mysql.max_query_size", "16777217", "a size in bytes from 262144 to 16777216"),
        ("mysql.connect_timeout", "\"99ms\"", "a duration from 100ms to 1m"),
        ("mysql.connect_timeout", "\"61s\"", "a duration from 100ms to 1m"),
        ("mysql.queue_wait", "\"61s\"", "a duration from 0s to 1m"),
        ("mysql.max_execution_time", "\"0s\"", "a duration from 1s to 1h"),
        ("mysql.max_execution_time", "\"3601s\"", "a duration from 1s to 1h"),
        ("mysql.tls_mode", "\"require\"", "\"verify-full\" or \"disable\""),
        ("mysql.auth_plugin", "\"sha256_password\"", "\"caching_sha2_password\" or \"mysql_native_password\""),
        ("mysql.auth_plugin", "\"CACHING_SHA2_PASSWORD\"", "\"caching_sha2_password\" or \"mysql_native_password\""),
    ];
    for (key, value, expected) in cases {
        let text = set(&base, key, value);
        let e = fx.one(&text);
        let shown = key.replacen("mysql", "mysql \"shop\"", 1);
        assert!(e.starts_with(&format!("{shown}: expected {expected}, found {value}")), "{e}");
    }
    // No coercion: a text for an integer, an integer for a text.
    let e = fx.one(&set(&base, "mysql.port", "\"3306\""));
    assert!(e.contains("expected an integer from 1 to 65535, found \"3306\""), "{e}");
    let e = fx.one(&set(&base, "mysql.label", "7"));
    assert!(e.starts_with("mysql \"shop\".label: expected a text"), "{e}");
    let e = fx.one(&set(&base, "mysql.database", "7"));
    assert!(e.starts_with("mysql \"shop\".database: expected a text"), "{e}");
    // The user has 1 to 80 bytes.
    assert!(fx.errors(&use_form(&base, "user_file", "user", &quoted(&"u".repeat(80)))).is_empty());
    let e = fx.one(&use_form(&base, "user_file", "user", &quoted(&"u".repeat(81))));
    assert!(e.starts_with("mysql \"shop\".user: expected a text of 1 to 80 bytes with no control character"), "{e}");
}

#[test]
fn my_each_numeric_and_duration_key_accepts_its_minimum_and_its_maximum() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    // A key that depends on another goes with its companion: the contradictions C7 and C8 hold.
    let budget = ("server.max_result_memory_bytes", "2147483648");
    let one_slot = ("mysql.max_concurrent_per_subject", "1");
    type Companions<'a> = &'a [(&'a str, &'a str)];
    let cases: [(&str, &str, Companions); 24] = [
        ("mysql.port", "1", &[]),
        ("mysql.port", "65535", &[]),
        ("mysql.max_result_rows", "1", &[]),
        ("mysql.max_result_rows", "1000000000", &[]),
        ("mysql.max_result_bytes", "1048576", &[]),
        ("mysql.max_result_bytes", "1073741824", &[budget]),
        ("mysql.max_query_size", "262144", &[]),
        ("mysql.max_query_size", "16777216", &[]),
        ("mysql.max_concurrent", "1", &[one_slot]),
        ("mysql.max_concurrent", "256", &[]),
        ("mysql.max_concurrent_per_subject", "1", &[]),
        ("mysql.max_concurrent_per_subject", "16", &[]),
        ("mysql.connect_timeout", "\"100ms\"", &[]),
        ("mysql.connect_timeout", "\"1m\"", &[]),
        ("mysql.queue_wait", "\"0s\"", &[]),
        ("mysql.queue_wait", "\"1m\"", &[]),
        ("mysql.max_execution_time", "\"1s\"", &[]),
        ("mysql.max_execution_time", "\"1h\"", &[]),
        ("mysql.label", "\"x\"", &[]),
        ("mysql.database", "\"a\"", &[]),
        ("mysql.database", "\"0_A\"", &[]),
        ("mysql.host", "\"10.0.0.5\"", &[]),
        ("mysql.host", "\"::1\"", &[]),
        ("mysql.auth_plugin", "\"mysql_native_password\"", &[]),
    ];
    for (key, value, companions) in cases {
        let mut text = set(&base, key, value);
        for (companion, v) in companions {
            text = set(&text, companion, v);
        }
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{key} = {value}");
    }
    // A label of 60 characters. A text of 61 characters is refused.
    assert!(fx.errors(&set(&base, "mysql.label", &quoted(&"é".repeat(60)))).is_empty());
    let e = fx.one(&set(&base, "mysql.label", &quoted(&"é".repeat(61))));
    assert!(e.contains("expected a text of 1 to 60 characters"), "{e}");
}

#[test]
fn my_the_block_label_follows_the_rule_of_13_12() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["0", "a-b", &"a".repeat(40)] {
        let text = replace_once(&base, "mysql \"shop\" {", &format!("mysql \"{ok}\" {{"));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    for bad in ["Shop", "-a", "a_b", &"a".repeat(41)] {
        let text = replace_once(&base, "mysql \"shop\" {", &format!("mysql \"{bad}\" {{"));
        let e = fx.one(&text);
        assert!(
            e.starts_with(&format!(
                "mysql \"{bad}\": expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found"
            )),
            "{e}"
        );
    }
}

#[test]
fn my_the_database_matches_its_rule() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["a", "A_b9", "0", "_", &"a".repeat(64)] {
        assert_eq!(fx.errors(&set(&base, "mysql.database", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    for bad in ["a b", "a-b", "a.b", "a`b", "é", "a;b", "a/b", &"a".repeat(65)] {
        let e = fx.one(&set(&base, "mysql.database", &quoted(bad)));
        assert!(e.starts_with("mysql \"shop\".database: expected a text"), "{bad}: {e}");
    }
    let e = fx.one(&set(&base, "mysql.database", "\"a-b\""));
    assert_eq!(
        e,
        format!(
            "mysql \"shop\".database: expected a text that matches ^[A-Za-z0-9_]{{1,64}}$, found \"a-b\" (line {})",
            locate(&base, "mysql", "database").unwrap() + 1
        )
    );
}

#[test]
fn my_the_host_is_a_dns_name_or_an_ip_address_and_never_a_socket_or_a_connection_string() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["db", "db.example.org", "10.0.0.5", "::1", "2001:db8::1", "DB.Example.ORG", "localhost"] {
        assert_eq!(fx.errors(&set(&base, "mysql.host", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    for bad in [
        "/var/run/mysqld/mysqld.sock",
        "/tmp",
        "bad host",
        "a b",
        "db:3306",
        "mysql://db",
        "mysql://user:pw@db/shop",
        "user@db",
        "root@localhost",
        "db?ssl=false",
        "db/x",
        "@abstract",
        "db ",
        " db",
        "",
    ] {
        let e = fx.one(&set(&base, "mysql.host", &quoted(bad)));
        assert!(
            e.starts_with(&format!(
                "mysql \"shop\".host: expected a DNS name of 1 to 253 bytes, or an IP address, found {}",
                quoted(bad)
            )),
            "{e}"
        );
    }
    let e = fx.one(&set(&base, "mysql.host", &quoted(&"a".repeat(254))));
    assert!(e.contains("1 to 253 bytes"), "{e}");
    // A name of 253 bytes is valid.
    let host = format!("{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(61));
    assert_eq!(host.len(), 253);
    assert!(fx.errors(&set(&base, "mysql.host", &quoted(&host))).is_empty());
}

#[test]
fn my_an_unknown_key_and_a_duplicate_key_stop_the_start() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for (name, value) in [
        ("dsn", "\"mysql://db/shop\""),
        ("socket", "\"/var/run/mysqld/mysqld.sock\""),
        ("charset", "\"utf8mb4\""),
        ("time_zone", "\"UTC\""),
        ("sql_mode", "\"ANSI\""),
        ("option_file", "\"/x\""),
        ("tls_ca_file", "\"/x\""),
        ("ssl_mode", "\"required\""),
    ] {
        let text = add_line(&base, "  host ", &format!("  {name} = {value}"));
        let e = fx.one(&text);
        assert!(e.starts_with(&format!("mysql \"shop\".{name}: unknown attribute")), "{e}");
    }
    let text = add_line(&base, "  port ", "  port = 3307");
    let errors = fx.errors(&text);
    assert!(errors.iter().any(|e| e.contains("duplicate attribute")), "{errors:?}");
    let at = base.rfind("  ca_file ").unwrap();
    let text = format!("{}  options {{\n  }}\n\n{}", &base[..at], &base[at..]);
    let e = fx.one(&text);
    assert!(e.starts_with("mysql \"shop\".options: unknown block"), "{e}");
    let text = format!("{}  server_name = \"hune-mysql-ro\"\n{}", &base[..at], &base[at..]);
    let e = fx.one(&text);
    assert!(e.starts_with("mysql \"shop\".server_name: unknown attribute"), "{e}");
}

// ---------------------------------------------------------------------------------------
// The mode of the keys: tls_mode.
// ---------------------------------------------------------------------------------------

#[test]
fn my_each_tls_mode_has_the_keys_that_it_needs_and_none_that_it_forbids() {
    let fx = Fx::new();
    for (mode, tls) in [("verify-full", true), ("disable", false)] {
        let base = if tls { open_file(&fx) } else { disabled_file(&fx) };
        assert_eq!(fx.errors(&base), Vec::<String>::new(), "{mode}");
        // The CA file is read and checked as the other CA files are.
        if tls {
            let e = fx.one(&set(&base, "mysql.ca_file", "\"/nonexistent/ca.crt\""));
            assert!(e.starts_with("mysql \"shop\".ca_file: "), "{e}");
            crate::config::test_support::write_file(fx.dir.path().join("bad.pem"), "not a certificate\n").unwrap();
            let e = fx.one(&set(&base, "mysql.ca_file", &quoted(&fx.path("bad.pem"))));
            assert!(e.starts_with("mysql \"shop\".ca_file: "), "{e}");
            let e = fx.one(&set(&base, "mysql.ca_file", "\"relative.pem\""));
            assert!(e.contains("expected an absolute path"), "{e}");
        }
    }
}

// ---------------------------------------------------------------------------------------
// The contradictions C4, C10, C11 and C30.
// ---------------------------------------------------------------------------------------

#[test]
fn my_c11_a_label_is_unique_across_the_seven_kinds() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Later than a clickhouse block.
    let text = replace_once(&base, "mysql \"shop\" {", "mysql \"prod\" {");
    let first = line_of(&text, "clickhouse \"prod\" {");
    let second = line_of(&text, "mysql \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "mysql \"prod\": duplicate label; the first block with this label is `clickhouse \"prod\"` at line {first} (line {second})"
        )
    );
    // The other kinds, later than a mysql block.
    for (other, kind_block, old) in [
        ("mongodb", fx.substitute(&mongodb::block(false)), "mongodb \"events\" {"),
        ("postgres", fx.substitute(&postgres::block(false)), "postgres \"metrics\" {"),
        ("kafka", fx.substitute(&kafka::block(false)), "kafka \"events\" {"),
        ("prometheus", fx.substitute(&prometheus::block(false)), "prometheus \"metrics\" {"),
        ("redis", fx.substitute(&redis::block(false)), "redis \"cache\" {"),
    ] {
        let text = append(&base, &kind_block);
        let text = replace_once(&text, old, &format!("{other} \"shop\" {{"));
        let first = line_of(&text, "mysql \"shop\" {");
        let second = line_of(&text, &format!("{other} \"shop\" {{"));
        assert_eq!(
            fx.one(&text),
            format!(
                "{other} \"shop\": duplicate label; the first block with this label is `mysql \"shop\"` at line {first} (line {second})"
            )
        );
    }
    // The first block in the file owns the label, also when it is a mysql block.
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let my = fx.substitute(&block(false)).replace("mysql \"shop\"", "mysql \"prod\"");
    let text = format!("{head}\n{my}\nclickhouse \"prod\" {{{ch}");
    let first = line_of(&text, "mysql \"prod\" {");
    let second = line_of(&text, "clickhouse \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\": duplicate label; the first block with this label is `mysql \"prod\"` at line {first} (line {second})"
        )
    );
    // The same label inside one kind stays an error of the engine.
    let text = append(&base, &fx.substitute(&block(false)));
    let e = fx.one(&text);
    assert!(e.starts_with("mysql \"shop\": duplicate label; the first block with this label is at line"), "{e}");
}

#[test]
fn my_c11_the_action_document_never_sees_two_sources_with_one_label() {
    // In the mode `authzen`, the duplicate label is the only error: the check of the action document does not add one.
    let fx = Fx::new();
    let text = replace_once(&authzen_file(&fx), "mysql \"shop\" {", "mysql \"prod\" {");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("duplicate label"), "{errors:?}");
}

#[test]
fn my_c4_ca_file_exists_only_with_verify_full() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // verify-full without ca_file.
    let text = remove_tls_of_mysql(&base);
    assert_eq!(
        fx.one(&text),
        format!(
            "mysql \"shop\".ca_file: missing attribute; expected an absolute path of 1 to 4096 bytes (line {})",
            line_of(&text, "mysql \"shop\" {")
        )
    );
    // disable with ca_file. The plugin `mysql_native_password` keeps C30 quiet.
    let text = set(&base, "mysql.tls_mode", "\"disable\"");
    let text = set(&text, "mysql.auth_plugin", "\"mysql_native_password\"");
    let ca_line = text.lines().collect::<Vec<_>>().iter().rposition(|l| l.starts_with("  ca_file ")).unwrap() + 1;
    assert_eq!(
        fx.one(&text),
        format!(
            "mysql \"shop\".ca_file: not permitted when `mysql \"shop\".tls_mode` is \"disable\"; the key is only for `mysql \"shop\".tls_mode` = \"verify-full\" (line {ca_line})"
        )
    );
    // disable without ca_file is valid.
    assert!(fx.errors(&disabled_file(&fx)).is_empty());
}

#[test]
fn my_c30_the_plugin_caching_sha2_password_needs_tls() {
    let fx = Fx::new();
    let without_tls = remove_tls_of_mysql(&set(&open_file(&fx), "mysql.tls_mode", "\"disable\""));
    assert_eq!(
        fx.one(&without_tls),
        "mysql \"shop\".auth_plugin, mysql \"shop\".tls_mode: `mysql \"shop\".auth_plugin` (\"caching_sha2_password\") sends the password in clear text on its full login, and `mysql \"shop\".tls_mode` is \"disable\"; give tls_mode = \"verify-full\" or the plugin \"mysql_native_password\""
    );
    // The plugin `mysql_native_password` without TLS, and each plugin with TLS, are valid.
    assert!(fx.errors(&disabled_file(&fx)).is_empty());
    assert!(fx.errors(&open_file(&fx)).is_empty());
    assert!(fx.errors(&set(&open_file(&fx), "mysql.auth_plugin", "\"mysql_native_password\"")).is_empty());
    // The mode error of `ca_file` (stage 1) hides C30 (stage 3): the key `ca_file` stays, with `disable`.
    let both = set(&open_file(&fx), "mysql.tls_mode", "\"disable\"");
    let errors = fx.errors(&both);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("mysql \"shop\".ca_file: not permitted"), "{errors:?}");
}

#[test]
fn my_stage_2_and_3_do_not_run_when_the_stage_before_has_an_error() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // A wrong range (stage 1) and a duplicate label (stage 3): only the first one shows.
    let text = replace_once(&base, "mysql \"shop\" {", "mysql \"prod\" {");
    let text = set(&text, "mysql.port", "0");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("mysql \"prod\".port:"));
    // A bad database (stage 2) hides C30 (stage 3).
    let text = set(&remove_tls_of_mysql(&set(&base, "mysql.tls_mode", "\"disable\"")), "mysql.database", "\"a-b\"");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("expected a text that matches ^[A-Za-z0-9_]{1,64}$"), "{errors:?}");
}

// ---------------------------------------------------------------------------------------
// The warning W8.
// ---------------------------------------------------------------------------------------

#[test]
fn my_w8_tls_mode_disable_for_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let base = disabled_file(&fx);
    let loaded = fx.load(&base).unwrap();
    let w = mysql_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "mysql \"shop\".tls_mode");
    assert_eq!(w[0].message, "mysql \"shop\".tls_mode is disable for a host that is not a loopback address.");
    assert_eq!(loaded.warnings.last().unwrap().key, "mysql \"shop\".tls_mode");
    for host in ["127.0.0.1", "127.9.9.9", "localhost", "LocalHost", "::1"] {
        let loaded = fx.load(&set(&base, "mysql.host", &quoted(host))).unwrap();
        assert!(mysql_warnings(&loaded).is_empty(), "{host}");
    }
    for host in ["10.0.0.7", "::2", "db.example.org", "localhost.example", "128.0.0.1"] {
        let loaded = fx.load(&set(&base, "mysql.host", &quoted(host))).unwrap();
        assert_eq!(mysql_warnings(&loaded).len(), 1, "{host}");
    }
    // No warning with verify-full.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(mysql_warnings(&loaded).is_empty());
}

#[test]
fn my_w8_comes_after_w10_and_w8_in_the_order_of_the_table() {
    let fx = Fx::new();
    let kafka_disabled = {
        let k = fx.substitute(&kafka::block(false));
        remove(&k, "kafka.ca_file")
            .replace("  tls_mode                   = \"verify-full\"", "  tls_mode                   = \"disable\"")
    };
    let text = append(&disabled_file(&fx), &kafka_disabled);
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["access.mode", "kafka \"events\".tls_mode", "mysql \"shop\".tls_mode"]);
    // With the block `geomap`, W10 comes before the warnings of `kafka` and `mysql`.
    let geomap = "geomap {\n  tile_url    = \"https://tiles.example.org/osm/{z}/{x}/{y}.png\"\n  attribution = \"Map tiles: example.org\"\n  max_zoom    = 19\n}";
    let loaded = fx.load(&append(&text, geomap)).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["access.mode", "geomap.tile_url", "kafka \"events\".tls_mode", "mysql \"shop\".tls_mode"]);
}

// ---------------------------------------------------------------------------------------
// The reference document.
// ---------------------------------------------------------------------------------------

#[test]
fn my_the_reference_document_has_the_rows_of_13_12e() {
    let doc = REFERENCE_DOC;
    for row in [
        "| `mysql \"<id>\"` | 0 to 64 | always | never |",
        "| `mysql \"<id>\".host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | `\"hune-mysql-ro\"` |",
        "| `mysql \"<id>\".user` | a text of 1 to 80 bytes with no control character | no | V, E, F | always | never | `user_file = \"/run/secrets/mysql-shop/username\"` |",
        "| `mysql \"<id>\".password` | a text of 1 to 1024 bytes | yes | E, F | always | never | `password_file = \"/run/secrets/mysql-shop/password\"` |",
        "| `mysql \"<id>\".auth_plugin` | \"caching_sha2_password\" or \"mysql_native_password\" | no | V | always | never | `\"caching_sha2_password\"` |",
        "| `mysql \"<id>\".ca_file` | an absolute path of 1 to 4096 bytes | no | V | `mysql.tls_mode = \"verify-full\"` | `mysql.tls_mode = \"disable\"` |",
        "| `mysql \"<id>\".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = \"authzen\"` | `access.mode = \"open\"` | `6` |",
    ] {
        assert!(doc.contains(row), "{row}");
    }
    // Each key of the block has its reference value of 13.12e.
    let values = [
        ("label", "`\"Shop\"`"),
        ("port", "`3306`"),
        ("database", "`\"shop\"`"),
        ("tls_mode", "`\"verify-full\"`"),
        ("connect_timeout", "`\"5s\"`"),
        ("max_execution_time", "`\"1m\"`"),
        ("max_result_rows", "`100000`"),
        ("max_result_bytes", "`33554432`"),
        ("max_query_size", "`1048576`"),
        ("max_concurrent", "`16`"),
        ("queue_wait", "`\"5s\"`"),
    ];
    for (key, value) in values {
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| `mysql \"<id>\".{key}` |")))
            .unwrap_or_else(|| panic!("{key}"));
        assert!(row.contains(&format!("| {value} |")), "{row}");
    }
    // The reference files hold no `mysql` block.
    assert!(!LOCAL.contains("mysql") && !DISTRIBUTED.contains("mysql"));
}

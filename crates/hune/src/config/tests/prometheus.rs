// SPDX-License-Identifier: MIT OR Apache-2.0
//! Case K25p of 16.8: the block `prometheus "<id>"` (13.12p), the checks of 13.13, the contradictions C14, C15 and
//! C60 to C66, the warnings W12 to W14, the output of `print-config` and the reference document.
//!
//! Each test starts from the example file LOCAL (mode `open`) or DISTRIBUTED (mode `authzen`) and the example
//! block of 13.12p. The secret files that the block names exist in the test directory.

use super::*;

/// The example block of 13.12p. `authzen` keeps the key `max_concurrent_per_subject`, which the mode `open` forbids.
pub(super) fn block(authzen: bool) -> String {
    let mut text = r#"prometheus "metrics" {
  label                      = "Metrics"
  url                        = "https://prometheus:9090"
  auth                       = "basic"
  user_file                  = "/run/secrets/prometheus/username"
  password_file              = "/run/secrets/prometheus/password"
  scrape_interval            = "15s"
  flags_check                = "required"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_series                 = 2000
  max_query_size             = 16384
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file     = "/run/secrets/prometheus-ca/ca.crt"
    server_name = "prometheus"
  }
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

/// Remove the block `tls` of the block `prometheus`: the last block `tls` of the file.
fn remove_tls_of_prometheus(text: &str) -> String {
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

/// Give the attribute `old` of the block `prometheus` another name and another value, for example `user_file` to
/// `user_env`.
fn use_form(text: &str, old: &str, new: &str, rhs: &str) -> String {
    let at = locate(text, "prometheus", old).unwrap_or_else(|| panic!("{old}"));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[at] = format!("  {new} = {rhs}");
    lines.join("\n") + "\n"
}

/// Add an attribute line before the line `before` of the block `prometheus`.
fn add_line(text: &str, before: &str, line: &str) -> String {
    replace_once(text, before, &format!("{line}\n{before}"))
}

/// The file LOCAL with the example block and no credential: `auth = "none"`, no `user` and no `password`.
fn no_auth_file(fx: &Fx) -> String {
    let text = set(&open_file(fx), "prometheus.auth", "\"none\"");
    remove(&remove(&text, "prometheus.user_file"), "prometheus.password_file")
}

/// The file LOCAL with the example block and a token: `auth = "bearer"`, no `user` and no `password`.
fn bearer_file(fx: &Fx) -> String {
    let text = set(&open_file(fx), "prometheus.auth", "\"bearer\"");
    let text = use_form(&text, "user_file", "token_file", &quoted(&fx.path("prm-token")));
    remove(&text, "prometheus.password_file")
}

/// The file LOCAL with the example block without TLS: an `http` URL, no block `tls` and no credential.
fn http_file(fx: &Fx, url: &str) -> String {
    set(&remove_tls_of_prometheus(&no_auth_file(fx)), "prometheus.url", &quoted(url))
}

/// The example block with the header of a tenant, for the test of the key table.
pub(super) fn block_with_header(authzen: bool) -> String {
    block(authzen)
        .replace("  scrape_interval ", "  header_name                = \"X-Scope-OrgID\"\n  header_value_file          = \"/run/secrets/prometheus/tenant\"\n  scrape_interval ")
}

/// The file LOCAL with the example block and the header of a tenant.
fn header_file(fx: &Fx) -> String {
    let text = add_line(&open_file(fx), "  scrape_interval ", "  header_name = \"X-Scope-OrgID\"");
    add_line(&text, "  scrape_interval ", &format!("  header_value_file = {}", quoted(&fx.path("prm-tenant"))))
}

/// The lines of `print-config` for the block `prometheus "metrics"`, with the paths of the example.
fn prom_lines(fx: &Fx, loaded: &LoadedConfig) -> Vec<String> {
    fx.back(&render_print_config(loaded))
        .lines()
        .filter(|l| l.starts_with("prometheus \"metrics\""))
        .map(str::to_string)
        .collect()
}

/// The warnings of the block `prometheus "metrics"`.
fn prom_warnings(loaded: &LoadedConfig) -> Vec<&Warning> {
    loaded.warnings.iter().filter(|w| w.key.starts_with("prometheus")).collect()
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
fn k25p_the_example_block_loads_in_the_mode_open_and_in_the_mode_authzen_and_gives_no_warning() {
    let fx = Fx::new();
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "access.mode"), "{:?}", loaded.warnings);
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "server.listen"), "{:?}", loaded.warnings);
}

#[test]
fn k25p_the_typed_value_holds_each_key_and_the_bytes_of_the_ca_file() {
    use hune_source::{PromAuth, PromFlagsCheck, PromHeader};
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert_eq!(loaded.config.prom_sources.len(), 1);
    let p = &loaded.config.prom_sources[0];
    assert_eq!((p.id.to_string().as_str(), p.label.as_str()), ("metrics", "Metrics"));
    assert_eq!((p.https, p.host.as_str(), p.port, p.path_prefix.as_str()), (true, "prometheus", 9090, ""));
    let tls = p.tls.as_ref().unwrap();
    assert_eq!((tls.ca_pem.as_slice(), tls.server_name.as_str()), (CA_A.as_bytes(), "prometheus"));
    assert_eq!(p.auth, PromAuth::Basic { user: "hune_ro".into(), password: "prmpass".into() });
    assert_eq!(p.header, None);
    assert_eq!((p.scrape_interval, p.flags_check), (Duration::from_secs(15), PromFlagsCheck::Required));
    assert_eq!((p.connect_timeout, p.max_execution_time), (Duration::from_secs(5), Duration::from_secs(60)));
    assert_eq!(
        (p.max_result_rows, p.max_result_bytes, p.max_series, p.max_query_size),
        (100_000, 33_554_432, 2000, 16_384)
    );
    assert_eq!((p.max_concurrent, p.queue_wait), (16, Duration::from_secs(5)));
    assert_eq!(p.max_concurrent_per_subject, Some(6));
    // The mode `open` has no key per subject.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert_eq!(loaded.config.prom_sources[0].max_concurrent_per_subject, None);
    // The three values of `auth`, with their keys.
    let p = &fx.load(&no_auth_file(&fx)).unwrap().config.prom_sources[0];
    assert_eq!(p.auth, PromAuth::None);
    let p = &fx.load(&bearer_file(&fx)).unwrap().config.prom_sources[0];
    assert_eq!(p.auth, PromAuth::Bearer { token: "prmtoken.A-b_c~d+e/f==".into() });
    // The values of `flags_check`.
    let text = set(&open_file(&fx), "prometheus.flags_check", "\"none\"");
    assert_eq!(fx.load(&text).unwrap().config.prom_sources[0].flags_check, PromFlagsCheck::None);
    // The header with its value.
    let p = &fx.load(&header_file(&fx)).unwrap().config.prom_sources[0];
    assert_eq!(p.header, Some(PromHeader { name: "X-Scope-OrgID".into(), value: "tenant a".into() }));
    // An `http` URL has no TLS settings, and the port is 80 or 443 when the URL has none.
    let p = &fx.load(&http_file(&fx, "http://prometheus")).unwrap().config.prom_sources[0];
    assert_eq!((p.https, p.port, p.tls.as_ref()), (false, 80, None));
    let text = set(&open_file(&fx), "prometheus.url", "\"https://prometheus\"");
    assert_eq!(fx.load(&text).unwrap().config.prom_sources[0].port, 443);
    // The path prefix.
    let text = set(&open_file(&fx), "prometheus.url", "\"https://mimir:8080/prometheus/a\"");
    let p = &fx.load(&text).unwrap().config.prom_sources[0];
    assert_eq!((p.host.as_str(), p.port, p.path_prefix.as_str()), ("mimir", 8080, "/prometheus/a"));
    // The key `scrape_interval` keeps its milliseconds.
    let text = set(&open_file(&fx), "prometheus.scrape_interval", "\"1500ms\"");
    assert_eq!(fx.load(&text).unwrap().config.prom_sources[0].scrape_interval, Duration::from_millis(1500));
}

#[test]
fn k25p_print_config_gives_each_key_with_its_source_and_hides_the_password() {
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    let expected = [
        "prometheus \"metrics\".label = \"Metrics\"  # file",
        "prometheus \"metrics\".url = \"https://prometheus:9090\"  # file",
        "prometheus \"metrics\".tls.ca_file = \"/run/secrets/prometheus-ca/ca.crt\"  # file",
        "prometheus \"metrics\".tls.server_name = \"prometheus\"  # file",
        "prometheus \"metrics\".auth = \"basic\"  # file",
        "prometheus \"metrics\".user = \"hune_ro\"  # file:/run/secrets/prometheus/username",
        "prometheus \"metrics\".password = <hidden>  # file:/run/secrets/prometheus/password",
        "prometheus \"metrics\".scrape_interval = \"15s\"  # file",
        "prometheus \"metrics\".flags_check = \"required\"  # file",
        "prometheus \"metrics\".connect_timeout = \"5s\"  # file",
        "prometheus \"metrics\".max_execution_time = \"1m\"  # file",
        "prometheus \"metrics\".max_result_rows = 100000  # file",
        "prometheus \"metrics\".max_result_bytes = 33554432  # file",
        "prometheus \"metrics\".max_series = 2000  # file",
        "prometheus \"metrics\".max_query_size = 16384  # file",
        "prometheus \"metrics\".max_concurrent = 16  # file",
        "prometheus \"metrics\".queue_wait = \"5s\"  # file",
        "prometheus \"metrics\".max_concurrent_per_subject = 6  # file",
    ];
    assert_eq!(prom_lines(&fx, &loaded), expected);
    let out = render_print_config(&loaded);
    assert!(!out.contains("prmpass"));
    // The start log shows the source of each value that does not come from the file, and no secret.
    let config = start_log_config_json(&loaded);
    assert!(!config.contains("prmpass"));
    assert!(config.contains("\"prometheus \\\"metrics\\\".password\":\"<hidden>\""), "{config}");
    let sources = fx.back(&start_log_sources_json(&loaded));
    assert!(sources.contains("\"prometheus \\\"metrics\\\".password\":\"file:/run/secrets/prometheus/password\""));
    assert!(sources.contains("\"prometheus \\\"metrics\\\".user\":\"file:/run/secrets/prometheus/username\""));
    assert!(!format!("{:?}", loaded.config).contains("prmpass"));
    assert!(!format!("{loaded:?}").contains("prmpass"));
}

#[test]
fn k25p_print_config_hides_the_token_and_the_header_value() {
    let fx = Fx::new();
    let loaded = fx.load(&bearer_file(&fx)).unwrap();
    let lines = prom_lines(&fx, &loaded);
    assert!(
        lines.contains(&"prometheus \"metrics\".token = <hidden>  # file:/run/secrets/prometheus/token".to_string()),
        "{lines:#?}"
    );
    assert!(!render_print_config(&loaded).contains("prmtoken"));
    assert!(!format!("{:?}", loaded.config).contains("prmtoken"));
    let loaded = fx.load(&header_file(&fx)).unwrap();
    let lines = prom_lines(&fx, &loaded);
    assert!(
        lines.contains(&"prometheus \"metrics\".header_name = \"X-Scope-OrgID\"  # file".to_string()),
        "{lines:#?}"
    );
    assert!(
        lines.contains(
            &"prometheus \"metrics\".header_value = <hidden>  # file:/run/secrets/prometheus/tenant".to_string()
        ),
        "{lines:#?}"
    );
    assert!(!render_print_config(&loaded).contains("tenant a"));
    assert!(!format!("{:?}", loaded.config).contains("tenant a"));
    // The header keys come before `scrape_interval` in the table.
    let at = |needle: &str| lines.iter().position(|l| l.contains(needle)).unwrap();
    assert!(at("header_value") < at("scrape_interval") && at("password") < at("header_name"));
}

#[test]
fn k25p_the_forms_env_and_file_show_their_source_and_the_secrets_stay_hidden() {
    let fx = Fx::new();
    let text = use_form(&open_file(&fx), "user_file", "user_env", "\"PRS_USER\"");
    let text = use_form(&text, "password_file", "password_env", "\"PRS_PASSWORD\"");
    let loaded = fx.load_env(&text, &[("PRS_USER", "role_a"), ("PRS_PASSWORD", "pw-from-env")]).unwrap();
    let out = render_print_config(&loaded);
    assert!(out.contains("prometheus \"metrics\".user = \"role_a\"  # env:PRS_USER\n"), "{out}");
    assert!(out.contains("prometheus \"metrics\".password = <hidden>  # env:PRS_PASSWORD\n"), "{out}");
    assert!(!out.contains("pw-from-env"));
    assert!(!format!("{loaded:?}").contains("pw-from-env"));
    // The form V of `user`.
    let text = use_form(&open_file(&fx), "user_file", "user", "\"role_b\"");
    let loaded = fx.load(&text).unwrap();
    assert!(render_print_config(&loaded).contains("prometheus \"metrics\".user = \"role_b\"  # file\n"));
    // The token and the header value by `_env`: the same checks apply to the value from the variable.
    let text = use_form(&bearer_file(&fx), "token_file", "token_env", "\"PRS_TOKEN\"");
    let loaded = fx.load_env(&text, &[("PRS_TOKEN", "abc.def")]).unwrap();
    assert!(render_print_config(&loaded).contains("prometheus \"metrics\".token = <hidden>  # env:PRS_TOKEN\n"));
    let text = use_form(&header_file(&fx), "header_value_file", "header_value_env", "\"PRS_TENANT\"");
    let loaded = fx.load_env(&text, &[("PRS_TENANT", "t-1")]).unwrap();
    assert!(
        render_print_config(&loaded).contains("prometheus \"metrics\".header_value = <hidden>  # env:PRS_TENANT\n")
    );
}

#[test]
fn k25p_the_blocks_of_the_five_kinds_come_in_the_order_of_the_table() {
    let fx = Fx::new();
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let pr = |id: &str| fx.substitute(&block(false)).replace("prometheus \"metrics\"", &format!("prometheus \"{id}\""));
    let kf = fx.substitute(&kafka::block(false));
    // The file order is prometheus, kafka, clickhouse: the output order is clickhouse, kafka, prometheus.
    let text = format!("{head}\n{}\n{}\n{kf}\nclickhouse \"prod\" {{{ch}", pr("zeta"), pr("alpha"));
    let loaded = fx.load(&text).unwrap();
    let ids: Vec<String> = loaded.config.prom_sources.iter().map(|p| p.id.to_string()).collect();
    assert_eq!(ids, ["zeta", "alpha"]);
    let out = render_print_config(&loaded);
    let at = |needle: &str| out.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("clickhouse \"prod\".label") < at("kafka \"events\".label"));
    assert!(at("kafka \"events\".label") < at("prometheus \"zeta\".label"));
    assert!(at("prometheus \"zeta\".label") < at("prometheus \"alpha\".label"));
}

#[test]
fn k25p_a_partial_read_mode_loads_a_block_whose_files_do_not_exist() {
    let fx = Fx::new();
    let text = authzen_file(&fx);
    let no_secrets = text
        .replace(&fx.path("prm-user"), &fx.path("missing/user"))
        .replace(&fx.path("prm-pw"), &fx.path("missing/pw"));
    let no_files = no_secrets.replace(&fx.path("prm-ca.crt"), &fx.path("missing/ca.crt"));
    assert!(fx.errors(&no_secrets).iter().any(|e| e.starts_with("prometheus \"metrics\".user: cannot read the file")));
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let loaded = load_mode(&fx, &no_files, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        assert_eq!(loaded.config.prom_sources.len(), 1, "{mode:?}");
        assert!(!render_print_config(&loaded).contains("prmpass"));
    }
    // The mode `Nothing` reads no `_env` and no `_file` value, and it checks the CA file, which is a path of the file.
    let loaded = load_mode(&fx, &no_secrets, ReadMode::Nothing).unwrap_or_else(|e| panic!("{e:#?}"));
    let p = &loaded.config.prom_sources[0];
    assert_eq!(p.auth, hune_source::PromAuth::Basic { user: String::new(), password: String::new() });
    let e = load_mode(&fx, &no_files, ReadMode::Nothing).unwrap_err();
    assert!(e[0].starts_with("prometheus \"metrics\".tls.ca_file: cannot read the file"), "{e:?}");
    // A label that is not a source id: the mode `StoreCommands` does not check it and gives no entry.
    let bad = replace_once(&no_files, "prometheus \"metrics\" {", "prometheus \"Bad_Label\" {");
    let loaded = load_mode(&fx, &bad, ReadMode::StoreCommands).unwrap();
    assert!(loaded.config.prom_sources.is_empty());
    let e = load_mode(&fx, &bad, ReadMode::ImportWrite).unwrap_err();
    assert!(e[0].starts_with("prometheus \"Bad_Label\": expected a label that matches"), "{e:?}");
}

// ---------------------------------------------------------------------------------------
// The keys: necessary, forms, secrets, ranges and rules of values.
// ---------------------------------------------------------------------------------------

#[test]
fn k25p_each_necessary_key_is_necessary_and_the_error_names_it() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let line = line_of(&base, "prometheus \"metrics\" {");
    let not_necessary = [
        "prometheus.max_concurrent_per_subject",
        "prometheus.user",
        "prometheus.password",
        "prometheus.token",
        "prometheus.header_name",
        "prometheus.header_value",
    ];
    let mut count = 0;
    for key in
        SCHEMA.keys.iter().filter(|k| k.path.starts_with("prometheus.") && !k.path.starts_with("prometheus.tls."))
    {
        if not_necessary.contains(&key.path) {
            continue;
        }
        let shown = key.path.replacen("prometheus", "prometheus \"metrics\"", 1);
        let errors = fx.errors(&remove(&base, key.path));
        assert_eq!(errors.len(), 1, "{shown}: {errors:?}");
        assert!(errors[0].starts_with(&format!("{shown}: missing attribute; expected ")), "{}", errors[0]);
        assert!(errors[0].ends_with(&format!("(line {line})")), "{}", errors[0]);
        count += 1;
    }
    assert_eq!(count, 13);
    // The two keys of the block `tls` are necessary when the block exists.
    let e = fx.one(&remove(&base, "prometheus.tls.ca_file"));
    assert!(e.starts_with("prometheus \"metrics\".tls.ca_file: missing attribute; expected an absolute path"), "{e}");
    let e = fx.one(&remove(&base, "prometheus.tls.server_name"));
    assert!(e.starts_with("prometheus \"metrics\".tls.server_name: missing attribute; expected a DNS name"), "{e}");
}

#[test]
fn k25p_the_user_accepts_three_forms_and_each_secret_two() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Two forms stop the start.
    let two = base.replace(
        "  user_file                  =",
        "  user                       = \"x\"\n  user_file                  =",
    );
    let e = fx.one(&two);
    assert!(e.starts_with("prometheus \"metrics\".user: the file gives `user` at line"), "{e}");
    assert!(e.contains("and `user_file`; give exactly one form"), "{e}");
    // The password, the token and the header value have no form V.
    let e = fx.one(&use_form(&base, "password_file", "password", "\"/x\""));
    assert!(e.contains("a secret accepts only `password_env` or `password_file`"), "{e}");
    let e = fx.one(&use_form(&bearer_file(&fx), "token_file", "token", "\"abc\""));
    assert!(e.contains("a secret accepts only `token_env` or `token_file`"), "{e}");
    let e = fx.one(&use_form(&header_file(&fx), "header_value_file", "header_value", "\"abc\""));
    assert!(e.contains("a secret accepts only `header_value_env` or `header_value_file`"), "{e}");
    // A variable that does not exist, an empty variable, an absent file, an empty file.
    let env_form = |name: &str| use_form(&base, "password_file", "password_env", &quoted(name));
    let e = fx.one(&env_form("PRS_ABSENT"));
    assert!(e.starts_with("prometheus \"metrics\".password: the environment variable PRS_ABSENT is not set"), "{e}");
    let e = fx.load_env(&env_form("PRS_EMPTY"), &[("PRS_EMPTY", "")]).unwrap_err();
    assert!(e[0].contains("the value of the environment variable PRS_EMPTY is empty"), "{e:?}");
    let e = fx.one(&set(&base, "prometheus.password_file", "\"/nonexistent/prometheus-password\""));
    assert!(
        e.starts_with("prometheus \"metrics\".password: cannot read the file /nonexistent/prometheus-password:"),
        "{e}"
    );
    crate::config::test_support::write_file(fx.dir.path().join("empty"), "\n").unwrap();
    let e = fx.one(&set(&base, "prometheus.password_file", &quoted(&fx.path("empty"))));
    assert!(e.contains(&format!("the file {} is empty", fx.path("empty"))), "{e}");
    // The other keys refuse the forms E and F.
    for (old, new) in [("auth", "auth_env"), ("flags_check", "flags_check_file"), ("url", "url_env")] {
        let e = fx.one(&use_form(&base, old, new, "\"X\""));
        assert!(e.contains(&format!("`{old}` accepts only a value in the file, not `_env` or `_file`")), "{e}");
    }
    let e = fx.one(&use_form(&header_file(&fx), "header_name", "header_name_env", "\"X\""));
    assert!(e.contains("`header_name` accepts only a value in the file, not `_env` or `_file`"), "{e}");
}

#[test]
fn k25p_a_secret_in_clear_text_stops_the_start_and_never_shows() {
    let fx = Fx::new();
    for (text, key, attr) in [
        (use_form(&open_file(&fx), "password_file", "password", "\"hunter2\""), "password", "password = "),
        (use_form(&bearer_file(&fx), "token_file", "token", "\"hunter2\""), "token", "token = "),
        (
            use_form(&header_file(&fx), "header_value_file", "header_value", "\"hunter2\""),
            "header_value",
            "header_value = ",
        ),
    ] {
        let e = fx.one(&text);
        assert_eq!(
            e,
            format!(
                "prometheus \"metrics\".{key}: a secret accepts only `{key}_env` or `{key}_file`, but the file gives it in clear text (value hidden) (line {})",
                line_of(&text, attr)
            )
        );
        assert!(!e.contains("hunter2"));
    }
}

#[test]
fn k25p_a_value_outside_its_range_is_refused_with_the_key_the_type_and_the_value() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let cases = [
        ("prometheus.max_concurrent", "257", "an integer from 1 to 256"),
        ("prometheus.max_concurrent", "0", "an integer from 1 to 256"),
        ("prometheus.max_concurrent_per_subject", "257", "an integer from 1 to 256"),
        ("prometheus.max_concurrent_per_subject", "0", "an integer from 1 to 256"),
        ("prometheus.max_series", "0", "an integer from 1 to 100000"),
        ("prometheus.max_series", "100001", "an integer from 1 to 100000"),
        ("prometheus.max_result_rows", "1000000001", "an integer from 1 to 1000000000"),
        ("prometheus.max_result_rows", "0", "an integer from 1 to 1000000000"),
        ("prometheus.max_result_bytes", "1048575", "a size in bytes from 1048576 to 1073741824"),
        ("prometheus.max_result_bytes", "1073741825", "a size in bytes from 1048576 to 1073741824"),
        ("prometheus.max_query_size", "1023", "a size in bytes from 1024 to 65536"),
        ("prometheus.max_query_size", "65537", "a size in bytes from 1024 to 65536"),
        ("prometheus.connect_timeout", "\"99ms\"", "a duration from 100ms to 1m"),
        ("prometheus.connect_timeout", "\"61s\"", "a duration from 100ms to 1m"),
        ("prometheus.queue_wait", "\"61s\"", "a duration from 0s to 1m"),
        ("prometheus.max_execution_time", "\"0s\"", "a duration from 1s to 1h"),
        ("prometheus.max_execution_time", "\"3601s\"", "a duration from 1s to 1h"),
        ("prometheus.scrape_interval", "\"999ms\"", "a duration from 1s to 1h"),
        ("prometheus.scrape_interval", "\"3601s\"", "a duration from 1s to 1h"),
        ("prometheus.auth", "\"digest\"", "\"none\", \"basic\" or \"bearer\""),
        ("prometheus.auth", "\"Basic\"", "\"none\", \"basic\" or \"bearer\""),
        ("prometheus.flags_check", "\"optional\"", "\"required\" or \"none\""),
        ("prometheus.flags_check", "true", "\"required\" or \"none\""),
    ];
    for (key, value, expected) in cases {
        let text = set(&base, key, value);
        let e = fx.one(&text);
        let shown = key.replacen("prometheus", "prometheus \"metrics\"", 1);
        assert!(e.starts_with(&format!("{shown}: expected {expected}, found {value}")), "{e}");
    }
    // No coercion: a text for an integer, an integer for a text.
    let e = fx.one(&set(&base, "prometheus.max_series", "\"2000\""));
    assert!(e.contains("expected an integer from 1 to 100000, found \"2000\""), "{e}");
    let e = fx.one(&set(&base, "prometheus.label", "7"));
    assert!(e.starts_with("prometheus \"metrics\".label: expected a text"), "{e}");
    let e = fx.one(&set(&base, "prometheus.scrape_interval", "15"));
    assert!(e.contains("expected a duration from 1s to 1h, found 15"), "{e}");
}

#[test]
fn k25p_each_numeric_and_duration_key_accepts_its_minimum_and_its_maximum() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    // A key that depends on another goes with its companion: the contradictions C64 and C65 hold.
    let budget = ("server.max_result_memory_bytes", "2147483648");
    let one_slot = ("prometheus.max_concurrent_per_subject", "1");
    type Companions<'a> = &'a [(&'a str, &'a str)];
    let cases: [(&str, &str, Companions); 26] = [
        ("prometheus.max_result_rows", "1", &[]),
        ("prometheus.max_result_rows", "1000000000", &[]),
        ("prometheus.max_result_bytes", "1048576", &[]),
        ("prometheus.max_result_bytes", "1073741824", &[budget]),
        ("prometheus.max_series", "1", &[]),
        ("prometheus.max_series", "100000", &[]),
        ("prometheus.max_query_size", "1024", &[]),
        ("prometheus.max_query_size", "65536", &[]),
        ("prometheus.max_concurrent", "1", &[one_slot]),
        ("prometheus.max_concurrent", "256", &[]),
        ("prometheus.max_concurrent_per_subject", "1", &[]),
        ("prometheus.max_concurrent_per_subject", "16", &[]),
        ("prometheus.connect_timeout", "\"100ms\"", &[]),
        ("prometheus.connect_timeout", "\"1m\"", &[]),
        ("prometheus.queue_wait", "\"0s\"", &[]),
        ("prometheus.queue_wait", "\"1m\"", &[]),
        ("prometheus.max_execution_time", "\"1s\"", &[]),
        ("prometheus.max_execution_time", "\"1h\"", &[]),
        ("prometheus.scrape_interval", "\"1s\"", &[]),
        ("prometheus.scrape_interval", "\"1h\"", &[]),
        ("prometheus.label", "\"x\"", &[]),
        ("prometheus.auth", "\"none\"", &[]),
        ("prometheus.flags_check", "\"none\"", &[]),
        ("prometheus.flags_check", "\"required\"", &[]),
        ("prometheus.tls.server_name", "\"a\"", &[]),
        ("prometheus.tls.server_name", "\"prometheus.example.org\"", &[]),
    ];
    for (key, value, companions) in cases {
        let mut text = set(&base, key, value);
        if key == "prometheus.auth" {
            text = remove(&remove(&text, "prometheus.user_file"), "prometheus.password_file");
        }
        for (companion, v) in companions {
            text = set(&text, companion, v);
        }
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{key} = {value}");
    }
    // A label of 60 characters. A text of 61 characters is refused.
    assert!(fx.errors(&set(&base, "prometheus.label", &quoted(&"é".repeat(60)))).is_empty());
    let e = fx.one(&set(&base, "prometheus.label", &quoted(&"é".repeat(61))));
    assert!(e.contains("expected a text of 1 to 60 characters"), "{e}");
}

#[test]
fn k25p_a_whole_number_of_seconds_is_necessary_for_max_execution_time_only() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let e = fx.one(&set(&base, "prometheus.max_execution_time", "\"1500ms\""));
    assert!(
        e.starts_with(
            "prometheus \"metrics\".max_execution_time: expected a whole number of seconds, found \"1500ms\""
        ),
        "{e}"
    );
    assert!(fx.errors(&set(&base, "prometheus.max_execution_time", "\"2000ms\"")).is_empty());
    // The other durations keep their milliseconds.
    for key in ["prometheus.scrape_interval", "prometheus.connect_timeout", "prometheus.queue_wait"] {
        assert!(fx.errors(&set(&base, key, "\"1500ms\"")).is_empty(), "{key}");
    }
}

#[test]
fn k25p_the_block_label_follows_the_rule_of_13_12() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["0", "a-b", &"a".repeat(40)] {
        let text = replace_once(&base, "prometheus \"metrics\" {", &format!("prometheus \"{ok}\" {{"));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    for bad in ["Metrics", "-a", "a_b", &"a".repeat(41)] {
        let text = replace_once(&base, "prometheus \"metrics\" {", &format!("prometheus \"{bad}\" {{"));
        let e = fx.one(&text);
        assert!(
            e.starts_with(&format!(
                "prometheus \"{bad}\": expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found"
            )),
            "{e}"
        );
    }
}

#[test]
fn k25p_an_unknown_key_and_a_duplicate_key_stop_the_start() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for (name, value) in [
        ("headers", "\"x\""),
        ("insecure_skip_verify", "true"),
        ("proxy_url", "\"http://x\""),
        ("tenant", "\"x\""),
        ("bearer_token", "\"x\""),
        ("tls_mode", "\"verify-full\""),
        ("lookback_delta", "\"5m\""),
    ] {
        let text = add_line(&base, "  scrape_interval ", &format!("  {name} = {value}"));
        let e = fx.one(&text);
        assert!(e.starts_with(&format!("prometheus \"metrics\".{name}: unknown attribute")), "{e}");
    }
    let text = add_line(&base, "  scrape_interval ", "  auth = \"none\"");
    let errors = fx.errors(&text);
    assert!(errors.iter().any(|e| e.contains("duplicate attribute")), "{errors:?}");
    let at = base.rfind("  tls {").unwrap();
    let text = format!("{}  options {{\n  }}\n\n{}", &base[..at], &base[at..]);
    let e = fx.one(&text);
    assert!(e.starts_with("prometheus \"metrics\".options: unknown block"), "{e}");
    let text = replace_once(
        &base,
        "    server_name = \"prometheus\"",
        "    insecure = true\n    server_name = \"prometheus\"",
    );
    let e = fx.one(&text);
    assert!(e.starts_with("prometheus \"metrics\".tls.insecure: unknown attribute"), "{e}");
}

// ---------------------------------------------------------------------------------------
// The checks of 13.13: the URL, the path prefix, the header, the token, the user.
// ---------------------------------------------------------------------------------------

#[test]
fn k25p_the_url_accepts_a_path_prefix_of_one_to_eight_segments() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let with = |url: &str| set(&base, "prometheus.url", &quoted(url));
    for ok in [
        "https://prometheus:9090",
        "https://prometheus",
        "https://127.0.0.1:9090",
        "https://[::1]:9090",
        "https://mimir:8080/prometheus",
        "https://mimir:8080/prometheus/api",
        "https://a.example/A.b_c~d-e",
        &format!("https://a.example/{}", "a".repeat(64)),
        &format!("https://a.example{}", "/s".repeat(8)),
        "https://a.example/..a",
        "https://a.example/a..",
        "https://a.example/...",
    ] {
        assert_eq!(fx.errors(&with(ok)), Vec::<String>::new(), "{ok}");
    }
    let prefix_rule = "expected a path prefix of 1 to 8 segments of [A-Za-z0-9._~-], found";
    for (url, found) in [
        ("https://a.example/a//b", "\"/a//b\""),
        ("https://a.example/", "\"/\""),
        ("https://a.example/a/", "\"/a/\""),
        ("https://a.example//a", "\"//a\""),
        ("https://a.example/./a", "\"/./a\""),
        ("https://a.example/a/../b", "\"/a/../b\""),
        ("https://a.example/..", "\"/..\""),
        ("https://a.example/a%2Fb", "\"/a%2Fb\""),
        ("https://a.example/a:b", "\"/a:b\""),
        ("https://a.example/a;b", "\"/a;b\""),
        ("https://a.example/a@b", ""),
    ] {
        let text = with(url);
        let e = fx.one(&text);
        if found.is_empty() {
            assert!(e.contains("expected an absolute URL in canonical form"), "{url}: {e}");
        } else {
            assert_eq!(
                e,
                format!(
                    "prometheus \"metrics\".url: {prefix_rule} {found} (line {})",
                    locate(&text, "prometheus", "url").unwrap() + 1
                ),
                "{url}"
            );
        }
    }
    // 9 segments, and a segment of 65 bytes.
    for url in [format!("https://a.example{}", "/s".repeat(9)), format!("https://a.example/{}", "a".repeat(65))] {
        let e = fx.one(&with(&url));
        assert!(e.contains(prefix_rule), "{e}");
    }
    // The example of 13.13 with the error text of the table.
    let e = fx.one(&with("https://a.example/a//b"));
    assert!(e.contains("expected a path prefix of 1 to 8 segments of [A-Za-z0-9._~-], found \"/a//b\""), "{e}");
}

#[test]
fn k25p_the_url_refuses_what_13_13_refuses() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for bad in [
        "ftp://prometheus",
        "prometheus:9090",
        "//prometheus",
        "HTTPS://prometheus",
        "https://Prometheus",
        "https://user@prometheus",
        "https://user:pw@prometheus",
        "https://prometheus?x=1",
        "https://prometheus/a?x=1",
        "https://prometheus/a#f",
        "https://prometheus#f",
        "https://prometheus:",
        "https://prometheus:0",
        "https://prometheus:09090",
        "https://prometheus:65536",
        "https://prometheus:9090:1",
        "https://",
        "https://pro metheus",
        "https://pro_metheus",
        "https://prometheus/a b",
    ] {
        let text = set(&base, "prometheus.url", &quoted(bad));
        let e = fx.one(&text);
        assert_eq!(
            e,
            format!(
                "prometheus \"metrics\".url: expected an absolute URL in canonical form with the scheme http or https, a host, an optional port and an optional path prefix, and with no query, fragment or user info, found {} (line {})",
                hclconf::value::json_string(bad),
                locate(&text, "prometheus", "url").unwrap() + 1
            ),
            "{bad}"
        );
    }
}

#[test]
fn k25p_the_header_name_is_a_token_that_hune_does_not_set() {
    let fx = Fx::new();
    let base = header_file(&fx);
    for ok in [
        "X-Scope-OrgID",
        "X-Tenant",
        "a",
        "Accept-Language",
        "X-Forwarded",
        "Proxy",
        "Tex",
        &"a".repeat(64),
        "A!#$%&'*+.^_`|~-1",
    ] {
        assert_eq!(fx.errors(&set(&base, "prometheus.header_name", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    // Each refused name, with no regard to case.
    let refused = [
        "Host",
        "Authorization",
        "Proxy-Authorization",
        "Content-Type",
        "Content-Length",
        "Transfer-Encoding",
        "TE",
        "Trailer",
        "Connection",
        "Keep-Alive",
        "Upgrade",
        "Expect",
        "Accept",
        "Accept-Encoding",
        "User-Agent",
        "Cookie",
        "Forwarded",
        "Proxy-Connection",
        "Proxy-Foo",
        "Proxy-",
        "X-Forwarded-For",
        "X-Forwarded-Host",
        "X-Forwarded-",
    ];
    for name in refused {
        for variant in [name.to_string(), name.to_ascii_lowercase(), name.to_ascii_uppercase()] {
            let text = set(&base, "prometheus.header_name", &quoted(&variant));
            assert_eq!(
                fx.one(&text),
                format!(
                    "prometheus \"metrics\".header_name: expected a header name that Hune does not set, found \"{variant}\" (line {})",
                    line_of(&text, "header_name = ")
                )
            );
        }
    }
    // A character that is not a token character, and a name of 65 bytes.
    for bad in [
        "X Scope", "X:Scope", "X/Scope", "X(Scope)", "X,Scope", "X;Scope", "X<Scope>", "X=Scope", "X?Scope", "X@Scope",
        "X[Scope]", "X{Scope}", "é",
    ] {
        let e = fx.one(&set(&base, "prometheus.header_name", &quoted(bad)));
        assert!(
            e.contains("expected a header name of 1 to 64 bytes of the token characters of RFC 9110")
                || e.contains("expected a text of 1 to 64 bytes"),
            "{bad}: {e}"
        );
    }
    let e = fx.one(&set(&base, "prometheus.header_name", &quoted(&"a".repeat(65))));
    assert!(e.contains("expected a text of 1 to 64 bytes"), "{e}");
}

#[test]
fn k25p_the_header_value_is_visible_ascii_with_no_space_at_either_end() {
    let fx = Fx::new();
    let base = header_file(&fx);
    let with = |content: &str| {
        crate::config::test_support::write_file(fx.dir.path().join("prm-tenant"), content).unwrap();
        fx.errors(&base)
    };
    for ok in ["a\n", "tenant a\n", "a b c\n", "x:y;z=1, w\n", "~\n", &format!("{}\n", "a".repeat(1024))] {
        assert_eq!(with(ok), Vec::<String>::new(), "{ok:?}");
    }
    for bad in [" a\n", "a \n", "a\tb\n", "é\n", "a\u{7f}b\n", "a\rb\n", "a\nb\n", &format!("{}\n", "a".repeat(1025))]
    {
        let errors = with(bad);
        assert_eq!(errors.len(), 1, "{bad:?}: {errors:?}");
        assert!(
            errors[0].starts_with("prometheus \"metrics\".header_value: expected ")
                && errors[0].contains("found (value hidden)")
                && !errors[0].contains('é'),
            "{bad:?}: {errors:?}"
        );
    }
    // The value from `_env` gets the same check.
    let text = use_form(&base, "header_value_file", "header_value_env", "\"PRS_TENANT\"");
    let e = fx.load_env(&text, &[("PRS_TENANT", "a\u{7f}")]).unwrap_err();
    assert!(
        e[0].starts_with("prometheus \"metrics\".header_value: expected 1 to 1024 bytes of visible ASCII"),
        "{e:?}"
    );
}

#[test]
fn k25p_the_token_has_the_characters_of_rfc_6750() {
    let fx = Fx::new();
    let base = bearer_file(&fx);
    let with = |content: &str| {
        crate::config::test_support::write_file(fx.dir.path().join("prm-token"), content).unwrap();
        fx.errors(&base)
    };
    for ok in ["a\n", "abc.DEF-123_~+/\n", "abc=\n", "abc==\n", &format!("{}\n", "a".repeat(4096))] {
        assert_eq!(with(ok), Vec::<String>::new(), "{ok:?}");
    }
    for bad in [
        "a b\n",
        "a=b\n",
        "=\n",
        "==\n",
        "a,b\n",
        "a:b\n",
        "a\"b\n",
        "é\n",
        "a\tb\n",
        &format!("{}\n", "a".repeat(4097)),
    ] {
        let errors = with(bad);
        assert_eq!(errors.len(), 1, "{bad:?}: {errors:?}");
        assert!(
            errors[0].starts_with("prometheus \"metrics\".token: expected ")
                && errors[0].contains("found (value hidden)"),
            "{bad:?}: {errors:?}"
        );
        assert!(!errors[0].contains("a b") && !errors[0].contains("a,b"), "{errors:?}");
    }
    // The value from `_env` gets the same check.
    let text = use_form(&base, "token_file", "token_env", "\"PRS_TOKEN\"");
    let e = fx.load_env(&text, &[("PRS_TOKEN", "a b")]).unwrap_err();
    assert!(
        e[0].starts_with(
            "prometheus \"metrics\".token: expected 1 to 4096 bytes of the characters of the token of RFC 6750"
        ),
        "{e:?}"
    );
    assert!(!e[0].contains("a b"), "{e:?}");
}

#[test]
fn k25p_the_user_holds_no_colon() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["a", "hune_ro", "a b", "é", "a;b", &"a".repeat(255)] {
        let text = use_form(&base, "user_file", "user", &quoted(ok));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    let text = use_form(&base, "user_file", "user", "\"a:b\"");
    assert_eq!(
        fx.one(&text),
        format!(
            "prometheus \"metrics\".user: expected a text of 1 to 255 bytes with no control character and no \":\", found \"a:b\" (line {})",
            line_of(&text, "  user = ")
        )
    );
    let text = use_form(&base, "user_file", "user", &quoted(&"a".repeat(256)));
    assert!(fx.one(&text).contains("expected a text of 1 to 255 bytes"));
    // The user from a file or a variable gets the same check.
    crate::config::test_support::write_file(fx.dir.path().join("prm-user"), "a:b\n").unwrap();
    let e = fx.one(&base);
    assert!(e.starts_with("prometheus \"metrics\".user: expected a text of 1 to 255 bytes"), "{e}");
    let text = use_form(&base, "user_file", "user_env", "\"PRS_USER\"");
    let e = fx.load_env(&text, &[("PRS_USER", "x:y")]).unwrap_err();
    assert!(e[0].contains("no \":\", found \"x:y\""), "{e:?}");
}

#[test]
fn k25p_the_block_tls_checks_the_ca_file_and_the_server_name() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let e = fx.one(&set(&base, "prometheus.tls.ca_file", "\"/nonexistent/ca.crt\""));
    assert!(e.starts_with("prometheus \"metrics\".tls.ca_file: "), "{e}");
    crate::config::test_support::write_file(fx.dir.path().join("bad.pem"), "not a certificate\n").unwrap();
    let e = fx.one(&set(&base, "prometheus.tls.ca_file", &quoted(&fx.path("bad.pem"))));
    assert!(e.starts_with("prometheus \"metrics\".tls.ca_file: "), "{e}");
    let e = fx.one(&set(&base, "prometheus.tls.ca_file", "\"relative.pem\""));
    assert!(e.contains("expected an absolute path"), "{e}");
    for bad in ["a b", "a_b", "-a", "a..b", "é"] {
        let e = fx.one(&set(&base, "prometheus.tls.server_name", &quoted(bad)));
        assert!(e.starts_with("prometheus \"metrics\".tls.server_name: expected a DNS name"), "{bad}: {e}");
    }
}

// ---------------------------------------------------------------------------------------
// The contradictions C14, C15 and C60 to C66.
// ---------------------------------------------------------------------------------------

#[test]
fn k25p_c14_the_file_has_one_to_sixty_four_source_blocks_in_all_of_the_five_kinds() {
    let fx = Fx::new();
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let body = |text: String, marker: &str| text.split_once(marker).unwrap().1.to_string();
    let pg_body = body(fx.substitute(&postgres::block(false)), "postgres \"metrics\" {");
    let mg_body = body(fx.substitute(&mongodb::block(false, false)), "mongodb \"events\" {");
    let kf_body = body(fx.substitute(&kafka::block(false)), "kafka \"events\" {");
    let pr_body = body(fx.substitute(&block(false)), "prometheus \"metrics\" {");
    let many = |counts: [usize; 5]| {
        let mut text = head.to_string();
        for i in 0..counts[0] {
            text.push_str(&format!("\nclickhouse \"c{i}\" {{{ch}"));
        }
        for (kind, bodies, n) in [
            ("postgres", &pg_body, counts[1]),
            ("mongodb", &mg_body, counts[2]),
            ("kafka", &kf_body, counts[3]),
            ("prometheus", &pr_body, counts[4]),
        ] {
            for i in 0..n {
                text.push_str(&format!("\n{kind} \"{}{i}\" {{{bodies}", &kind[..1]));
            }
        }
        text
    };
    let all = "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all";
    let names = "clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis";
    // 64 in all, of the five kinds (the labels c0, p0, m0, k0 and p0 of prometheus differ from the postgres labels).
    let text = many([13, 13, 13, 13, 12]).replace("prometheus \"p", "prometheus \"q");
    let loaded = fx.load(&text).unwrap();
    assert_eq!((loaded.config.clickhouse.len(), loaded.config.prom_sources.len()), (13, 12));
    // Only prometheus blocks: one is enough, and 64 are enough.
    assert_eq!(fx.load(&many([0, 0, 0, 0, 1])).unwrap().config.prom_sources.len(), 1);
    assert_eq!(fx.load(&many([0, 0, 0, 0, 64])).unwrap().config.prom_sources.len(), 64);
    // 65 in all is a contradiction; 65 of one kind is an error of the engine.
    let text = many([13, 13, 13, 13, 13]).replace("prometheus \"p", "prometheus \"q");
    assert_eq!(fx.one(&text), format!("{names}: {all}, found 65"));
    assert_eq!(
        fx.one(&many([0, 0, 0, 0, 65])),
        "prometheus: expected 0 to 64 blocks `prometheus \"<label>\"`, found 65"
    );
    assert_eq!(fx.one(&many([0, 0, 0, 0, 0])), format!("{names}: {all}, found 0"));
}

#[test]
fn k25p_c15_a_label_is_unique_across_the_five_kinds() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Later than a clickhouse block.
    let text = replace_once(&base, "prometheus \"metrics\" {", "prometheus \"prod\" {");
    let first = line_of(&text, "clickhouse \"prod\" {");
    let second = line_of(&text, "prometheus \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "prometheus \"prod\": duplicate label; the first block with this label is `clickhouse \"prod\"` at line {first} (line {second})"
        )
    );
    // Later than a kafka block, a mongodb block, and a postgres block.
    for (other, kind_block, old) in [
        ("kafka", fx.substitute(&kafka::block(false)), "kafka \"events\" {"),
        ("mongodb", fx.substitute(&mongodb::block(false, false)), "mongodb \"events\" {"),
        ("postgres", fx.substitute(&postgres::block(false)), "postgres \"metrics\" {"),
    ] {
        let text = replace_once(&append(&base, &kind_block), old, &format!("{other} \"metrics\" {{"));
        let first = line_of(&text, "prometheus \"metrics\" {");
        let second = line_of(&text, &format!("{other} \"metrics\" {{"));
        assert_eq!(
            fx.one(&text),
            format!(
                "{other} \"metrics\": duplicate label; the first block with this label is `prometheus \"metrics\"` at line {first} (line {second})"
            )
        );
    }
    // The first block in the file owns the label, also when it is a prometheus block.
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let pr = fx.substitute(&block(false)).replace("prometheus \"metrics\"", "prometheus \"prod\"");
    let text = format!("{head}\n{pr}\nclickhouse \"prod\" {{{ch}");
    let first = line_of(&text, "prometheus \"prod\" {");
    let second = line_of(&text, "clickhouse \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\": duplicate label; the first block with this label is `prometheus \"prod\"` at line {first} (line {second})"
        )
    );
    // The same label inside one kind stays an error of the engine.
    let text = append(&base, &fx.substitute(&block(false)));
    let e = fx.one(&text);
    assert!(
        e.starts_with("prometheus \"metrics\": duplicate label; the first block with this label is at line"),
        "{e}"
    );
    // In the mode `authzen`, the duplicate label is the only error: the check of the action document adds none.
    let text = replace_once(&authzen_file(&fx), "prometheus \"metrics\" {", "prometheus \"prod\" {");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("duplicate label"), "{errors:?}");
}

#[test]
fn k25p_c60_an_https_url_needs_the_block_tls_and_an_http_url_forbids_it() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // An https URL without the block.
    let text = remove_tls_of_prometheus(&base);
    assert_eq!(
        fx.one(&text),
        "prometheus \"metrics\".url, prometheus \"metrics\".tls: `prometheus \"metrics\".url` (\"https://prometheus:9090\") needs the block tls"
    );
    // An http URL with the block.
    let text = set(&no_auth_file(&fx), "prometheus.url", "\"http://prometheus:9090\"");
    assert_eq!(
        fx.one(&text),
        "prometheus \"metrics\".url, prometheus \"metrics\".tls: `prometheus \"metrics\".url` (\"http://prometheus:9090\") has the scheme http and forbids the block tls"
    );
    // The URL with a path prefix keeps its text in the message.
    let text = set(&remove_tls_of_prometheus(&base), "prometheus.url", "\"https://mimir:8080/prometheus\"");
    assert!(fx.one(&text).contains("(\"https://mimir:8080/prometheus\") needs the block tls"));
    // An http URL without the block is valid.
    assert!(fx.errors(&http_file(&fx, "http://prometheus:9090")).is_empty());
}

#[test]
fn k25p_c61_each_value_of_auth_has_the_keys_that_it_needs_and_none_that_it_forbids() {
    let fx = Fx::new();
    let mode_error = |auth: &str, key: &str, only: &str, text: &str, needle: &str| {
        format!(
            "prometheus \"metrics\".{key}: not permitted when `prometheus \"metrics\".auth` is \"{auth}\"; the key is only for `prometheus \"metrics\".auth` = \"{only}\" (line {})",
            locate(text, "prometheus", needle).unwrap() + 1
        )
    };
    // `none` with each key: three errors, in the order of the table.
    let text = set(&bearer_file(&fx), "prometheus.auth", "\"none\"");
    assert_eq!(fx.errors(&text), [mode_error("none", "token", "bearer", &text, "token_file")]);
    let text = set(&open_file(&fx), "prometheus.auth", "\"none\"");
    assert_eq!(
        fx.errors(&text),
        [
            mode_error("none", "user", "basic", &text, "user_file"),
            mode_error("none", "password", "basic", &text, "password_file")
        ]
    );
    let all_three = add_line(&text, "  scrape_interval ", &format!("  token_file = {}", quoted(&fx.path("prm-token"))));
    assert_eq!(
        fx.errors(&all_three),
        [
            mode_error("none", "user", "basic", &all_three, "user_file"),
            mode_error("none", "password", "basic", &all_three, "password_file"),
            mode_error("none", "token", "bearer", &all_three, "token_file")
        ]
    );
    // `basic` with a token, `bearer` with a user and a password.
    let text =
        add_line(&open_file(&fx), "  scrape_interval ", &format!("  token_file = {}", quoted(&fx.path("prm-token"))));
    assert_eq!(fx.one(&text), mode_error("basic", "token", "bearer", &text, "token_file"));
    let text = set(&open_file(&fx), "prometheus.auth", "\"bearer\"");
    let text = add_line(&text, "  scrape_interval ", &format!("  token_file = {}", quoted(&fx.path("prm-token"))));
    assert_eq!(
        fx.errors(&text),
        [
            mode_error("bearer", "user", "basic", &text, "user_file"),
            mode_error("bearer", "password", "basic", &text, "password_file")
        ]
    );
    // The forms of the keys do not change the rule.
    let text = use_form(&set(&open_file(&fx), "prometheus.auth", "\"none\""), "user_file", "user", "\"x\"");
    assert!(fx.errors(&text).contains(&mode_error("none", "user", "basic", &text, "user")));
    // `basic` needs both keys, `bearer` needs the token.
    let line = line_of(&open_file(&fx), "prometheus \"metrics\" {");
    assert_eq!(
        fx.one(&remove(&open_file(&fx), "prometheus.user_file")),
        format!(
            "prometheus \"metrics\".user: missing attribute; give `user`, `user_env` or `user_file` (a text of 1 to 255 bytes with no control character) (line {line})"
        )
    );
    assert_eq!(
        fx.one(&remove(&open_file(&fx), "prometheus.password_file")),
        format!(
            "prometheus \"metrics\".password: missing secret; give `password_env` or `password_file` (line {line})"
        )
    );
    let errors = fx.errors(&remove(&remove(&open_file(&fx), "prometheus.user_file"), "prometheus.password_file"));
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].starts_with("prometheus \"metrics\".user: missing") && errors[1].contains(".password: missing"));
    assert_eq!(
        fx.one(&remove(&bearer_file(&fx), "prometheus.token_file")),
        format!("prometheus \"metrics\".token: missing secret; give `token_env` or `token_file` (line {line})")
    );
    // Each valid combination.
    for text in [open_file(&fx), no_auth_file(&fx), bearer_file(&fx)] {
        assert!(fx.errors(&text).is_empty());
    }
}

#[test]
fn k25p_c62_basic_and_bearer_need_an_https_url() {
    let fx = Fx::new();
    let message = |auth: &str, url: &str| {
        let _ = url;
        format!(
            "prometheus \"metrics\".auth, prometheus \"metrics\".url: `prometheus \"metrics\".auth` (\"{auth}\") sends a secret in each request, and `prometheus \"metrics\".url` has the scheme \"http\"; give an https URL or auth = \"none\""
        )
    };
    // `basic` with an http URL (and no block tls, so that C60 stays silent).
    let text = set(&remove_tls_of_prometheus(&open_file(&fx)), "prometheus.url", "\"http://prometheus:9090\"");
    assert_eq!(fx.one(&text), message("basic", "http://prometheus:9090"));
    let text = set(&remove_tls_of_prometheus(&bearer_file(&fx)), "prometheus.url", "\"http://prometheus:9090\"");
    assert_eq!(fx.one(&text), message("bearer", "http://prometheus:9090"));
    // A loopback address does not change the rule.
    let text = set(&remove_tls_of_prometheus(&open_file(&fx)), "prometheus.url", "\"http://127.0.0.1:9090\"");
    assert_eq!(fx.one(&text), message("basic", "http://127.0.0.1:9090"));
    // With an http URL and the block tls, C60 and C62 come together.
    let text = set(&open_file(&fx), "prometheus.url", "\"http://prometheus:9090\"");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("forbids the block tls") && errors[1].contains("sends a secret"), "{errors:?}");
    // `none` with an http URL is valid.
    assert!(fx.errors(&http_file(&fx, "http://prometheus:9090")).is_empty());
}

#[test]
fn k25p_c62_the_custom_header_needs_an_https_url() {
    let fx = Fx::new();
    let message = "prometheus \"metrics\".header_value, prometheus \"metrics\".url: `prometheus \"metrics\".header_value` is a secret of each request, and `prometheus \"metrics\".url` has the scheme \"http\"; give an https URL or remove the header";
    let with_header = |text: &str| {
        let text = add_line(text, "  scrape_interval ", "  header_name = \"X-Scope-OrgID\"");
        add_line(&text, "  scrape_interval ", &format!("  header_value_file = {}", quoted(&fx.path("prm-tenant"))))
    };
    // `auth = "none"` and the header with an http URL.
    assert_eq!(fx.one(&with_header(&http_file(&fx, "http://prometheus:9090"))), message);
    // A loopback address and a path prefix do not change the rule.
    assert_eq!(fx.one(&with_header(&http_file(&fx, "http://127.0.0.1:9090"))), message);
    assert_eq!(fx.one(&with_header(&http_file(&fx, "http://mimir:8080/prometheus"))), message);
    // The form `_env` of the value counts as the key.
    let text = use_form(
        &with_header(&http_file(&fx, "http://prometheus:9090")),
        "header_value_file",
        "header_value_env",
        "\"PRS_TENANT\"",
    );
    let e = fx.load_env(&text, &[("PRS_TENANT", "tenant-7")]).unwrap_err();
    assert_eq!(e, [message.to_string()]);
    // With `basic` too, the two rules of C62 come together.
    let text = set(&remove_tls_of_prometheus(&header_file(&fx)), "prometheus.url", "\"http://prometheus:9090\"");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("sends a secret") && errors[1] == message, "{errors:?}");
    // The header with an https URL is valid.
    assert!(fx.errors(&header_file(&fx)).is_empty());
}

#[test]
fn k25p_c63_the_header_name_and_the_header_value_exist_together_or_not_at_all() {
    let fx = Fx::new();
    let base = header_file(&fx);
    assert!(fx.errors(&base).is_empty());
    let line = line_of(&base, "prometheus \"metrics\" {");
    assert_eq!(
        fx.one(&remove(&base, "prometheus.header_value_file")),
        format!(
            "prometheus \"metrics\".header_value: missing secret; give `header_value_env` or `header_value_file` (line {line})"
        )
    );
    assert_eq!(
        fx.one(&remove(&base, "prometheus.header_name")),
        format!(
            "prometheus \"metrics\".header_name: missing attribute; expected a header name of 1 to 64 bytes (line {line})"
        )
    );
    // No header: valid. The key `header_value` as a variable counts as the key.
    assert!(fx.errors(&open_file(&fx)).is_empty());
    let text = remove(&base, "prometheus.header_name");
    let text = use_form(&text, "header_value_file", "header_value_env", "\"PRS_TENANT\"");
    let e = fx.load_env(&text, &[("PRS_TENANT", "x")]).unwrap_err();
    assert!(e[0].starts_with("prometheus \"metrics\".header_name: missing attribute"), "{e:?}");
}

#[test]
fn k25p_c64_the_memory_budget_is_at_least_two_times_the_result_bytes_of_each_source() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // The ClickHouse block has the same limit: C11 also finds it.
    let text = set(&base, "server.max_result_memory_bytes", "33554432");
    let errors = fx.errors(&text);
    assert!(
        errors.contains(
            &"server.max_result_memory_bytes, prometheus \"metrics\".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `prometheus \"metrics\".max_result_bytes` (33554432)".to_string()
        ),
        "{errors:#?}"
    );
    // The exact limit (2 x) is valid.
    let text = set(&text, "prometheus.max_result_bytes", "16777216");
    let text = set(&text, "clickhouse.max_result_bytes", "16777216");
    assert!(fx.errors(&text).is_empty());
    let text = set(&text, "prometheus.max_result_bytes", "16777217");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("(33554432) is less than 2 x `prometheus \"metrics\".max_result_bytes` (16777217)"));
}

#[test]
fn k25p_c65_the_value_for_each_subject_is_at_most_max_concurrent() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let text = set(&base, "prometheus.max_concurrent_per_subject", "20");
    assert_eq!(
        fx.one(&text),
        "prometheus \"metrics\".max_concurrent_per_subject, prometheus \"metrics\".max_concurrent: `prometheus \"metrics\".max_concurrent_per_subject` (20) is more than `prometheus \"metrics\".max_concurrent` (16)"
    );
    assert!(fx.errors(&set(&base, "prometheus.max_concurrent_per_subject", "16")).is_empty());
    let text = set(&set(&base, "prometheus.max_concurrent_per_subject", "256"), "prometheus.max_concurrent", "256");
    assert!(fx.errors(&text).is_empty());
}

#[test]
fn k25p_c66_max_concurrent_per_subject_exists_only_in_the_mode_authzen() {
    let fx = Fx::new();
    let text = append(&fx.local(), &fx.substitute(&block(true)));
    assert_eq!(
        fx.one(&text),
        format!(
            "prometheus \"metrics\".max_concurrent_per_subject: not permitted when `access.mode` is \"open\"; the key is only for `access.mode` = \"authzen\" (line {})",
            line_of(&text, "max_concurrent_per_subject")
        )
    );
    let text = remove(&authzen_file(&fx), "prometheus.max_concurrent_per_subject");
    assert_eq!(
        fx.one(&text),
        format!(
            "prometheus \"metrics\".max_concurrent_per_subject: missing attribute; expected an integer from 1 to 256 (line {})",
            line_of(&text, "prometheus \"metrics\" {")
        )
    );
}

#[test]
fn k25p_stage_2_and_3_do_not_run_when_the_stage_before_has_an_error() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // A wrong range (stage 1) and a duplicate label (stage 3): only the first one shows.
    let text = replace_once(&base, "prometheus \"metrics\" {", "prometheus \"prod\" {");
    let text = set(&text, "prometheus.max_series", "0");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("prometheus \"prod\".max_series:"));
    // A bad URL (stage 2) hides C60 and C62 (stage 3).
    let text = set(&remove_tls_of_prometheus(&base), "prometheus.url", "\"https://a.example/a//b\"");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("expected a path prefix"), "{errors:?}");
}

// ---------------------------------------------------------------------------------------
// The warnings W12 to W14.
// ---------------------------------------------------------------------------------------

#[test]
fn k25p_w12_an_http_url_to_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let base = http_file(&fx, "http://prometheus:9090");
    let loaded = fx.load(&base).unwrap();
    let w = prom_warnings(&loaded);
    assert_eq!(w[0].key, "prometheus \"metrics\".url");
    assert_eq!(w[0].message, "prometheus \"metrics\".url has no TLS to a host that is not a loopback address.");
    for host in ["127.0.0.1:9090", "127.9.9.9", "localhost:9090", "[::1]:9090"] {
        let loaded = fx.load(&http_file(&fx, &format!("http://{host}"))).unwrap();
        assert!(prom_warnings(&loaded).is_empty(), "{host}");
    }
    // A path prefix does not change the rule.
    let loaded = fx.load(&http_file(&fx, "http://mimir:8080/prometheus")).unwrap();
    assert_eq!(prom_warnings(&loaded)[0].key, "prometheus \"metrics\".url");
    // No warning with an https URL.
    assert!(prom_warnings(&fx.load(&open_file(&fx)).unwrap()).is_empty());
}

#[test]
fn k25p_w13_flags_check_none() {
    let fx = Fx::new();
    let loaded = fx.load(&set(&open_file(&fx), "prometheus.flags_check", "\"none\"")).unwrap();
    let w = prom_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "prometheus \"metrics\".flags_check");
    assert_eq!(
        w[0].message,
        "prometheus \"metrics\".flags_check is none: the probe does not check the write routes of the server; the network must guard them (8d.12)."
    );
    // A loopback host does not remove it.
    let text = set(&http_file(&fx, "http://127.0.0.1:9090"), "prometheus.flags_check", "\"none\"");
    assert_eq!(prom_warnings(&fx.load(&text).unwrap()).len(), 1);
    // The Mimir block of 13.12p.
    let text = set(&open_file(&fx), "prometheus.url", "\"https://mimir:8080/prometheus\"");
    let text = set(&text, "prometheus.flags_check", "\"none\"");
    let text = add_line(&text, "  scrape_interval ", "  header_name = \"X-Scope-OrgID\"");
    let text =
        add_line(&text, "  scrape_interval ", &format!("  header_value_file = {}", quoted(&fx.path("prm-tenant"))));
    let loaded = fx.load(&text).unwrap();
    assert_eq!(prom_warnings(&loaded).len(), 1);
    assert_eq!(loaded.config.prom_sources[0].path_prefix, "/prometheus");
}

#[test]
fn k25p_w14_auth_none_for_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    // An https URL with `auth = "none"`: only W14.
    let loaded = fx.load(&no_auth_file(&fx)).unwrap();
    let w = prom_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "prometheus \"metrics\".auth");
    assert_eq!(
        w[0].message,
        "prometheus \"metrics\".auth is none for a host that is not a loopback address: the server sees no credential."
    );
    for host in ["127.0.0.1:9090", "localhost:9090", "[::1]:9090"] {
        let text = set(&no_auth_file(&fx), "prometheus.url", &quoted(&format!("https://{host}")));
        assert!(prom_warnings(&fx.load(&text).unwrap()).is_empty(), "{host}");
    }
    // No warning with a credential.
    assert!(prom_warnings(&fx.load(&bearer_file(&fx)).unwrap()).is_empty());
}

#[test]
fn k25p_w12_to_w14_come_in_the_order_of_the_table_after_w9() {
    let fx = Fx::new();
    let text = set(&http_file(&fx, "http://prometheus:9090"), "prometheus.flags_check", "\"none\"");
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "access.mode",
            "prometheus \"metrics\".url",
            "prometheus \"metrics\".flags_check",
            "prometheus \"metrics\".auth"
        ]
    );
    // With the block `geomap`, W9 comes before W12.
    let geomap = "geomap {\n  tile_url    = \"https://tiles.example.org/osm/{z}/{x}/{y}.png\"\n  attribution = \"Map tiles: example.org\"\n  max_zoom    = 19\n}";
    let loaded = fx.load(&append(&text, geomap)).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys[..3], ["access.mode", "geomap.tile_url", "prometheus \"metrics\".url"]);
}

// ---------------------------------------------------------------------------------------
// The reference document.
// ---------------------------------------------------------------------------------------

#[test]
fn k25p_the_reference_document_has_the_rows_of_13_12p() {
    let doc = REFERENCE_DOC;
    for row in [
        "| `prometheus \"<id>\"` | 0 to 64 | always | never |",
        "| `prometheus \"<id>\".tls` | 0 or 1 | the `url` of the block has the scheme `https` | the `url` of the block has the scheme `http` |",
        "| `prometheus \"<id>\".url` | a text of 1 to 2048 bytes with no control character | no | V | always | never | `\"https://prometheus:9090\"` |",
        "| `prometheus \"<id>\".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | an `https` URL | an `http` URL |",
        "| `prometheus \"<id>\".tls.server_name` | a DNS name of 1 to 253 bytes | no | V | an `https` URL | an `http` URL | `\"prometheus\"` |",
        "| `prometheus \"<id>\".auth` | \"none\", \"basic\" or \"bearer\" | no | V | always | never | `\"basic\"` |",
        "| `prometheus \"<id>\".user` | a text of 1 to 255 bytes with no control character | no | V, E, F | `auth = \"basic\"` | `auth` is not `\"basic\"` | `user_file = \"/run/secrets/prometheus/username\"` |",
        "| `prometheus \"<id>\".password` | a text of 1 to 1024 bytes | yes | E, F | `auth = \"basic\"` | `auth` is not `\"basic\"` | `password_file = \"/run/secrets/prometheus/password\"` |",
        "| `prometheus \"<id>\".token` | a text of 1 to 4096 bytes | yes | E, F | `auth = \"bearer\"` | `auth` is not `\"bearer\"` | `token_file = \"/run/secrets/prometheus/token\"` |",
        "| `prometheus \"<id>\".header_name` | a text of 1 to 64 bytes with no space and no control character | no | V | `header_value` exists | never | `\"X-Scope-OrgID\"` |",
        "| `prometheus \"<id>\".header_value` | a text of 1 to 1024 bytes | yes | E, F | `header_name` exists | never | `header_value_file = \"/run/secrets/prometheus/tenant\"` |",
        "| `prometheus \"<id>\".max_query_size` | a size in bytes from 1024 to 65536 | no | V | always | never | `16384` |",
        "| `prometheus \"<id>\".max_series` | an integer from 1 to 100000 | no | V | always | never | `2000` |",
        "| `prometheus \"<id>\".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = \"authzen\"` | `access.mode = \"open\"` | `6` |",
    ] {
        assert!(doc.contains(row), "{row}");
    }
    // Each key of the block has its reference value of 13.12p.
    let values = [
        ("label", "`\"Metrics\"`"),
        ("scrape_interval", "`\"15s\"`"),
        ("flags_check", "`\"required\"`"),
        ("connect_timeout", "`\"5s\"`"),
        ("max_execution_time", "`\"1m\"`"),
        ("max_result_rows", "`100000`"),
        ("max_result_bytes", "`33554432`"),
        ("max_concurrent", "`16`"),
        ("queue_wait", "`\"5s\"`"),
    ];
    for (key, value) in values {
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| `prometheus \"<id>\".{key}` |")))
            .unwrap_or_else(|| panic!("{key}"));
        assert!(row.contains(&format!("| {value} |")), "{row}");
    }
    // The reference files hold no `prometheus` block.
    assert!(!LOCAL.contains("prometheus") && !DISTRIBUTED.contains("prometheus"));
}

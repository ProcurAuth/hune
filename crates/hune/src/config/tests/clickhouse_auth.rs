// SPDX-License-Identifier: MIT OR Apache-2.0
//! Case K29 of 16.5: the key `auth` of a block `clickhouse "<id>"` (13.12), the keys `client_cert_file` and
//! `client_key`, their checks of 13.13, the contradictions C23 to C25 and the lines of `print-config`.
//!
//! Each test starts from the example file LOCAL. Its block `clickhouse "prod"` has an `https` URL and
//! `auth = "password"`. The certificate and the key of the example paths exist in the test directory.

use super::*;

const SEC1_KEY: &str = include_str!("../../../../../tests/fixtures/config/client-sec1.key");
const P521_KEY: &str = include_str!("../../../../../tests/fixtures/config/client-p521.key");
const OTHER_KEY: &str = include_str!("../../../../../tests/fixtures/config/client-other.key");
const RSA_CERT: &str = include_str!("../../../../../tests/fixtures/config/client-rsa.pem");
const RSA_KEY: &str = include_str!("../../../../../tests/fixtures/config/client-rsa.key");

/// The file LOCAL with the client certificate of 13.12: `auth = "client_certificate"`, the two files, no password.
fn cert_file(fx: &Fx) -> String {
    let text = set(&fx.local(), "clickhouse.auth", "\"client_certificate\"");
    let at = locate(&text, "clickhouse", "password_file").unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[at] = format!(
        "  client_cert_file = {}\n  client_key_file = {}",
        quoted(&fx.path("chc-tls.crt")),
        quoted(&fx.path("chc-tls.key"))
    );
    lines.join("\n") + "\n"
}

/// Write a test file and give its path.
fn file_with(fx: &Fx, name: &str, content: &str) -> String {
    crate::config::test_support::write_file(fx.dir.path().join(name), content).unwrap();
    fx.path(name)
}

/// The base64 lines of a key. No message may hold one of them.
fn assert_no_key_bytes(message: &str, key: &str) {
    for line in key.lines().filter(|l| !l.starts_with("-----") && l.len() > 8) {
        assert!(!message.contains(line), "{message}");
    }
}

/// The lines of `print-config` for the account of the block `clickhouse "prod"`.
fn account_lines(fx: &Fx, loaded: &LoadedConfig) -> Vec<String> {
    let names = [".auth = ", ".user = ", ".password = ", ".client_cert_file = ", ".client_key = "];
    fx.back(&render_print_config(loaded))
        .lines()
        .filter(|l| l.starts_with("clickhouse \"prod\"") && names.iter().any(|n| l.contains(n)))
        .map(str::to_string)
        .collect()
}

#[test]
fn k29_an_absent_auth_stops_the_start() {
    let fx = Fx::new();
    let text = remove(&fx.local(), "clickhouse.auth");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\".auth: missing attribute; expected \"password\", \"client_certificate\" or \"user_only\" (line {})",
            line_of(&text, "clickhouse \"prod\" {")
        )
    );
    let text = set(&fx.local(), "clickhouse.auth", "\"mtls\"");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\".auth: expected \"password\", \"client_certificate\" or \"user_only\", found \"mtls\" (line {})",
            line_of(&text, "auth ")
        )
    );
}

#[test]
fn k29_the_password_method_is_unchanged_and_refuses_the_certificate_keys() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.local()).unwrap();
    assert_eq!(crate::config::test_support::ch_password(&loaded.config.clickhouse[0]), "chpass");
    assert_eq!(
        account_lines(&fx, &loaded),
        [
            "clickhouse \"prod\".auth = \"password\"  # file",
            "clickhouse \"prod\".user = \"hune\"  # file",
            "clickhouse \"prod\".password = <hidden>  # file:/run/secrets/clickhouse/password",
        ]
    );
    // C23: a key of the other method is a mode error of the engine, with its own line.
    for (line, attr) in [
        (format!("  client_cert_file = {}", quoted(&fx.path("chc-tls.crt"))), "client_cert_file"),
        (format!("  client_key_file = {}", quoted(&fx.path("chc-tls.key"))), "client_key"),
        ("  client_key_env = \"CH_KEY\"".to_string(), "client_key"),
    ] {
        let text = replace_once(&fx.local(), "  database ", &format!("{line}\n  database "));
        assert_eq!(
            fx.one(&text),
            format!(
                "clickhouse \"prod\".{attr}: not permitted when `clickhouse \"prod\".auth` is \"password\"; the key is only for `clickhouse \"prod\".auth` = \"client_certificate\" (line {})",
                line_of(&text, &line)
            )
        );
    }
    // The password stays necessary.
    let text = remove(&fx.local(), "clickhouse.password_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\".password: missing secret; give `password_env` or `password_file` (line {})",
            line_of(&text, "clickhouse \"prod\" {")
        )
    );
}

#[test]
fn k29_the_certificate_method_loads_the_two_files_and_prints_their_sources() {
    let fx = Fx::new();
    let loaded = fx.load(&cert_file(&fx)).unwrap_or_else(|e| panic!("{e:#?}"));
    let ch = &loaded.config.clickhouse[0];
    assert_eq!(ch.user, "hune");
    let ClickHouseAuthConfig::ClientCertificate { cert_file, cert_pem, key } = &ch.auth else {
        panic!("{:?}", ch.auth)
    };
    assert_eq!(cert_file.display().to_string(), fx.path("chc-tls.crt"));
    assert_eq!(cert_pem.as_slice(), CLIENT_CERT.as_bytes());
    // The value of `_file` loses its last line end only (13.5).
    assert_eq!(key.expose(), CLIENT_KEY.strip_suffix('\n').unwrap());
    assert!(!format!("{loaded:?}").contains(key.expose().lines().nth(1).unwrap()));
    assert_eq!(
        account_lines(&fx, &loaded),
        [
            "clickhouse \"prod\".auth = \"client_certificate\"  # file",
            "clickhouse \"prod\".user = \"hune\"  # file",
            "clickhouse \"prod\".client_cert_file = \"/run/secrets/clickhouse-client/tls.crt\"  # file",
            "clickhouse \"prod\".client_key = <hidden>  # file:/run/secrets/clickhouse-client/tls.key",
        ]
    );
    // The start log has the source of the key and never the key (13.22).
    let sources = start_log_sources_json(&loaded);
    assert!(
        sources.contains(&format!("\"clickhouse \\\"prod\\\".client_key\":\"file:{}\"", fx.path("chc-tls.key"))),
        "{sources}"
    );
    let config = start_log_config_json(&loaded);
    assert!(config.contains("\"clickhouse \\\"prod\\\".client_key\":\"<hidden>\""), "{config}");
    assert_no_key_bytes(&config, CLIENT_KEY);
}

#[test]
fn k29_c23_the_certificate_method_refuses_the_password_and_needs_both_keys() {
    let fx = Fx::new();
    let base = cert_file(&fx);
    let line = format!("  password_file = {}", quoted(&fx.path("ch-pw")));
    let text = replace_once(&base, "  database ", &format!("{line}\n  database "));
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\".password: not permitted when `clickhouse \"prod\".auth` is \"client_certificate\"; the key is only for `clickhouse \"prod\".auth` = \"password\" (line {})",
            line_of(&text, &line)
        )
    );
    let block = line_of(&base, "clickhouse \"prod\" {");
    let text = remove(&base, "clickhouse.client_key_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\".client_key: missing secret; give `client_key_env` or `client_key_file` (line {block})"
        )
    );
    let text = remove(&base, "clickhouse.client_cert_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\".client_cert_file: missing attribute; expected an absolute path of 1 to 4096 bytes (line {block})"
        )
    );
    // The user stays necessary: ClickHouse reads it from the header, never from the certificate (8.3).
    let text = remove(&base, "clickhouse.user");
    assert!(
        fx.one(&text)
            .starts_with("clickhouse \"prod\".user: missing attribute; give `user`, `user_env` or `user_file`")
    );
}

#[test]
fn k29_the_forms_of_the_two_keys() {
    let fx = Fx::new();
    let base = cert_file(&fx);
    // The key in clear text: a secret error that never shows the value.
    let text = set(&base, "clickhouse.client_key", "\"-----BEGIN PRIVATE KEY-----\"");
    let e = fx.one(&text);
    assert_eq!(
        e,
        format!(
            "clickhouse \"prod\".client_key: a secret accepts only `client_key_env` or `client_key_file`, but the file gives it in clear text (value hidden) (line {})",
            line_of(&text, "client_key =")
        )
    );
    // The key in a variable, without its last line end.
    let text = rename(&base, "clickhouse.client_key_file", "client_key_env");
    let text = set(&text, "clickhouse.client_key_env", "\"CH_CLIENT_KEY\"");
    let value = CLIENT_KEY.trim_end();
    let loaded = fx.load_env(&text, &[("CH_CLIENT_KEY", value)]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(
        account_lines(&fx, &loaded)
            .contains(&"clickhouse \"prod\".client_key = <hidden>  # env:CH_CLIENT_KEY".to_string())
    );
    // Two forms of the key.
    let both = replace_once(&base, "  database ", "  client_key_env = \"CH_CLIENT_KEY\"\n  database ");
    assert!(fx.one(&both).contains("give exactly one form"), "{}", fx.one(&both));
    // The certificate file is a path key: absolute, and no `_env` or `_file` form.
    let text = set(&base, "clickhouse.client_cert_file", "\"tls.crt\"");
    assert!(
        fx.one(&text).contains("expected an absolute path of 1 to 4096 bytes, found \"tls.crt\""),
        "{}",
        fx.one(&text)
    );
    let text = rename(&base, "clickhouse.client_cert_file", "client_cert_file_env");
    let text = set(&text, "clickhouse.client_cert_file_env", "\"CERT\"");
    assert!(
        fx.one(&text).contains("`client_cert_file` accepts only a value in the file, not `_env` or `_file`"),
        "{}",
        fx.one(&text)
    );
}

#[test]
fn k29_the_checks_of_13_13_name_the_fault_and_never_show_the_key() {
    let fx = Fx::new();
    let base = cert_file(&fx);
    // A certificate file with no certificate, or with a key in it.
    for (content, detail) in [
        ("\n", "no PEM block CERTIFICATE; expected 1 to 64"),
        (CLIENT_KEY, "a PEM block that is not CERTIFICATE at line 1"),
    ] {
        let path = file_with(&fx, "bad.crt", content);
        let text = set(&base, "clickhouse.client_cert_file", &quoted(&path));
        let e = fx.one(&text);
        assert!(e.contains(&format!("the certificate file {path} is not valid: {detail}")), "{e}");
        assert_no_key_bytes(&e, CLIENT_KEY);
    }
    // A key in another form, or of another type.
    let cases = [
        (
            SEC1_KEY,
            "expected one PEM block \"PRIVATE KEY\" (PKCS #8), found the block \"EC PRIVATE KEY\" (value hidden)",
        ),
        (
            P521_KEY,
            "expected an ECDSA P-256 or P-384 key, an Ed25519 key or an RSA key of 2048 to 4096 bits, found another key (value hidden)",
        ),
    ];
    for (key, message) in cases {
        let path = file_with(&fx, "bad.key", key);
        let text = set(&base, "clickhouse.client_key_file", &quoted(&path));
        let e = fx.one(&text);
        assert_eq!(
            e,
            format!("clickhouse \"prod\".client_key: {message} (line {})", line_of(&text, "client_key_file"))
        );
        assert_no_key_bytes(&e, key);
    }
    let encrypted = CLIENT_KEY.replace("PRIVATE KEY", "ENCRYPTED PRIVATE KEY");
    let path = file_with(&fx, "enc.key", &encrypted);
    let e = fx.one(&set(&base, "clickhouse.client_key_file", &quoted(&path)));
    assert!(e.contains("found the block \"ENCRYPTED PRIVATE KEY\" (value hidden)"), "{e}");
    assert_no_key_bytes(&e, &encrypted);
}

#[test]
fn k29_c24_the_certificate_method_needs_an_https_url() {
    let fx = Fx::new();
    let text = remove(&cert_file(&fx), "clickhouse.ca_file");
    let text = set(&text, "clickhouse.url", "\"http://127.0.0.1:8123\"");
    assert_eq!(
        fx.errors(&text),
        [
            "clickhouse \"prod\".auth, clickhouse \"prod\".url: `clickhouse \"prod\".auth` (\"client_certificate\") sends the certificate in the TLS handshake, and `clickhouse \"prod\".url` has the scheme \"http\"; give an https URL"
        ]
    );
    // The same block with the password is valid: C24 is the rule of the certificate only.
    let text = remove(&fx.local(), "clickhouse.ca_file");
    assert!(fx.load(&set(&text, "clickhouse.url", "\"http://127.0.0.1:8123\"")).is_ok());
}

#[test]
fn k29_c25_the_key_matches_the_first_certificate() {
    let fx = Fx::new();
    let base = cert_file(&fx);
    let path = file_with(&fx, "other.key", OTHER_KEY);
    let text = set(&base, "clickhouse.client_key_file", &quoted(&path));
    let e = fx.errors(&text);
    assert_eq!(
        e,
        [
            "clickhouse \"prod\".client_key, clickhouse \"prod\".client_cert_file: the key of `clickhouse \"prod\".client_key` (value hidden) is not the key of the first certificate of `clickhouse \"prod\".client_cert_file` (\"/run/secrets/clickhouse-client/tls.crt\")"
        ]
    );
    assert_no_key_bytes(&e[0], OTHER_KEY);
    // An RSA certificate with its key passes, and with the ECDSA key it fails.
    let cert = file_with(&fx, "rsa.crt", RSA_CERT);
    let key = file_with(&fx, "rsa.key", RSA_KEY);
    let text =
        set(&set(&base, "clickhouse.client_cert_file", &quoted(&cert)), "clickhouse.client_key_file", &quoted(&key));
    assert!(fx.load(&text).is_ok(), "{:#?}", fx.errors(&text));
    let text = set(&base, "clickhouse.client_cert_file", &quoted(&cert));
    assert!(fx.one(&text).contains("is not the key of the first certificate"), "{}", fx.one(&text));
    // A chain: the first certificate is the certificate of the key, and another certificate follows.
    let chain = file_with(&fx, "chain.crt", &format!("{CLIENT_CERT}{CA_A}"));
    assert!(fx.load(&set(&base, "clickhouse.client_cert_file", &quoted(&chain))).is_ok());
    let reversed = file_with(&fx, "reversed.crt", &format!("{CA_A}{CLIENT_CERT}"));
    assert!(
        fx.one(&set(&base, "clickhouse.client_cert_file", &quoted(&reversed)))
            .contains("is not the key of the first certificate")
    );
}

#[test]
fn k29_no_key_turns_the_check_of_the_server_off() {
    // 8.6: the owner refused a mode with no check of the certificate. Each such name is an unknown attribute.
    let fx = Fx::new();
    for attr in ["insecure_skip_verify = true", "verify = false", "skip_verify = true", "verification_mode = \"none\""]
    {
        let text = replace_once(&cert_file(&fx), "  database ", &format!("  {attr}\n  database "));
        let e = fx.one(&text);
        let name = attr.split(' ').next().unwrap();
        assert!(e.starts_with(&format!("clickhouse \"prod\".{name}: unknown attribute")), "{attr}: {e}");
    }
    let text = replace_once(&cert_file(&fx), "  database ", "  insecure = true\n  database ");
    assert!(fx.one(&text).contains("clickhouse \"prod\".insecure: unknown attribute"));
}

#[test]
fn k29_the_partial_read_modes_skip_the_files_and_the_key() {
    let fx = Fx::new();
    let text = cert_file(&fx);
    let text = set(&text, "clickhouse.client_cert_file", "\"/nonexistent/tls.crt\"");
    let text = set(&text, "clickhouse.client_key_file", "\"/nonexistent/tls.key\"");
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, &text).unwrap();
    let env = CapturedEnvironment::from_pairs(Vec::<(String, String)>::new());
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite, ReadMode::Files] {
        let loaded = load_with(&file, &env, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        let ClickHouseAuthConfig::ClientCertificate { cert_pem, key, .. } = &loaded.config.clickhouse[0].auth else {
            panic!("{mode:?}")
        };
        assert!(cert_pem.is_empty() && key.expose().is_empty(), "{mode:?}");
    }
    // The complete mode reads both and stops.
    let e = fx.errors(&text);
    assert!(e.iter().any(|l| l.contains("client_key: cannot read the file /nonexistent/tls.key")), "{e:#?}");
}

/// The file LOCAL with the login `auth = "user_only"` of 13.12: the user and no secret key.
fn user_only_file(fx: &Fx) -> String {
    remove(&set(&fx.local(), "clickhouse.auth", "\"user_only\""), "clickhouse.password_file")
}

#[test]
fn k29_the_user_only_method_loads_with_no_secret_and_prints_the_user() {
    let fx = Fx::new();
    let loaded = fx.load(&user_only_file(&fx)).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(matches!(loaded.config.clickhouse[0].auth, ClickHouseAuthConfig::UserOnly));
    assert_eq!(
        account_lines(&fx, &loaded),
        ["clickhouse \"prod\".auth = \"user_only\"  # file", "clickhouse \"prod\".user = \"hune\"  # file"]
    );
}

#[test]
fn k29_c23_the_user_only_method_refuses_each_key_of_a_secret() {
    let fx = Fx::new();
    for (line, attr) in [
        ("  password_file = \"/run/secrets/clickhouse/password\"".to_string(), "password"),
        ("  password_env = \"CH_PASSWORD\"".to_string(), "password"),
        (format!("  client_cert_file = {}", quoted(&fx.path("chc-tls.crt"))), "client_cert_file"),
        (format!("  client_key_file = {}", quoted(&fx.path("chc-tls.key"))), "client_key"),
    ] {
        let text = replace_once(&user_only_file(&fx), "  database ", &format!("{line}\n  database "));
        let want = if attr == "password" { "password" } else { "client_certificate" };
        assert_eq!(
            fx.one(&text),
            format!(
                "clickhouse \"prod\".{attr}: not permitted when `clickhouse \"prod\".auth` is \"user_only\"; the key is only for `clickhouse \"prod\".auth` = \"{want}\" (line {})",
                line_of(&text, &line)
            )
        );
    }
}

#[test]
fn k29_the_user_only_method_allows_http_and_warns_for_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let base = remove_ca_file_of_clickhouse(&user_only_file(&fx));
    // W4 and then W21, one line each, for the same block.
    let remote = set(&base, "clickhouse.url", "\"http://clickhouse:8123\"");
    let warnings = fx.load(&remote).unwrap().warnings;
    let keys: Vec<&str> = warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["access.mode", "clickhouse \"prod\".url", "clickhouse \"prod\".auth"]);
    assert_eq!(
        warnings[2].message,
        "clickhouse \"prod\".auth is user_only for a host that is not a loopback address: the server sees a user and no secret."
    );
    // A loopback host gives neither warning.
    let local = set(&base, "clickhouse.url", "\"http://127.0.0.1:8123\"");
    let keys: Vec<String> = fx.load(&local).unwrap().warnings.iter().map(|w| w.key.clone()).collect();
    assert_eq!(keys, ["access.mode"]);
    // Another method gives no W21, with an https URL or not.
    let password = set(&fx.local(), "clickhouse.url", "\"https://clickhouse:8443\"");
    let keys: Vec<String> = fx.load(&password).unwrap().warnings.iter().map(|w| w.key.clone()).collect();
    assert_eq!(keys, ["access.mode"]);
}

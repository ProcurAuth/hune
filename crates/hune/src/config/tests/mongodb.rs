// SPDX-License-Identifier: MIT OR Apache-2.0
//! Case K18 of 16.5: the block `mongodb "<id>"` (13.12b): the key `uri` and its three forms, the checks of the URI of
//! 13.13 (a secret in the file, the parser of the driver, the refused options, the login, the files), the
//! contradictions C14, C15, C23 to C25, C27 and C49, the warnings W8 and W16, the refusal of a build without the
//! driver, the read modes, the output of `print-config` and the reference document.
//!
//! Each test starts from the example file LOCAL (mode `open`) or DISTRIBUTED (mode `authzen`) and the example block
//! of 13.12b. The files that the block names exist in the test directory. The test build acts as a build with the
//! driver, except in the tests of the refusal.

use super::*;

/// The URI of the file `/run/secrets/mongodb-events/uri` of 13.12b. It holds the password `mgepass`.
pub(super) const URI_TEXT: &str = "mongodb://hune_ro:mgepass@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt";

/// The hidden form of [`URI_TEXT`] (13.20).
const URI_HIDDEN: &str = "mongodb://hune_ro:<hidden>@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt";

/// The URI of the operator of the owner decision of 2026-12-02 (8b.4, 13.12b): MONGODB-X509, a client certificate, no
/// check of the certificate of the server. It holds no secret, so the file can hold it.
const X509_URI: &str = "mongodb://mongo-1.example.org:27017/analytics?authMechanism=MONGODB-X509&authSource=%24external&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt&tlsCertificateKeyFile=/run/secrets/mongodb-events/client.pem&tlsInsecure=true&directConnection=true&serverSelectionTimeoutMS=5000";

/// The example block of 13.12b. `authzen` keeps the key `max_concurrent_per_subject`, which the mode `open` forbids.
pub(super) fn block(authzen: bool) -> String {
    let mut text = r#"mongodb "events" {
  label                      = "Events"
  uri_file                   = "/run/secrets/mongodb-events/uri"
  databases                  = ["analytics"]
  collections                = ["node_load", "node_events"]
  read_preference            = "secondaryPreferred"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6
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

/// The file LOCAL with the example block and this URI as a value in the file (the form V).
fn with_uri(fx: &Fx, uri: &str) -> String {
    use_form(&open_file(fx), "uri_file", "uri", &quoted(&fx.substitute(uri)))
}

/// Give the attribute `old` of the block `mongodb` another name and another value, for example `uri_file` to
/// `uri_env`.
fn use_form(text: &str, old: &str, new: &str, rhs: &str) -> String {
    let at = locate(text, "mongodb", old).unwrap_or_else(|| panic!("{old}"));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[at] = format!("  {new} = {rhs}");
    lines.join("\n") + "\n"
}

/// Add an attribute line before the line `before` of the block `mongodb`.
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

/// The lines of `print-config` for the block `mongodb "events"`, with the paths of the example.
fn mongo_lines(fx: &Fx, loaded: &LoadedConfig) -> Vec<String> {
    fx.back(&render_print_config(loaded))
        .lines()
        .filter(|l| l.starts_with("mongodb \"events\""))
        .map(str::to_string)
        .collect()
}

/// The warnings of the `mongodb` blocks.
fn mongo_warnings(loaded: &LoadedConfig) -> Vec<&Warning> {
    loaded.warnings.iter().filter(|w| w.key.starts_with("mongodb")).collect()
}

/// The error of the key `uri` of the example block, without its key path and its line.
fn uri_error(fx: &Fx, text: &str) -> String {
    let e = fx.one(text);
    let rest = e.strip_prefix("mongodb \"events\".uri: ").unwrap_or_else(|| panic!("{e}"));
    let line = line_of(text, "  uri = ");
    rest.strip_suffix(&format!(" (line {line})")).unwrap_or_else(|| panic!("{e}")).to_string()
}

// ---------------------------------------------------------------------------------------
// The example block and print-config.
// ---------------------------------------------------------------------------------------

#[test]
fn the_example_block_loads_in_the_mode_open_without_warning_of_its_own() {
    let fx = Fx::new();
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "access.mode"), "{:?}", loaded.warnings);
}

#[test]
fn the_example_block_loads_in_the_mode_authzen_and_gives_no_warning() {
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "server.listen"), "{:?}", loaded.warnings);
}

#[test]
fn print_config_gives_the_lines_of_13_20_and_hides_the_password_of_the_uri() {
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    let expected = [
        "mongodb \"events\".label = \"Events\"  # file".to_string(),
        format!("mongodb \"events\".uri = \"{URI_HIDDEN}\"  # file:/run/secrets/mongodb-events/uri"),
        "mongodb \"events\".databases = [\"analytics\"]  # file".to_string(),
        "mongodb \"events\".collections = [\"node_load\", \"node_events\"]  # file".to_string(),
        "mongodb \"events\".read_preference = \"secondaryPreferred\"  # file".to_string(),
        "mongodb \"events\".connect_timeout = \"5s\"  # file".to_string(),
        "mongodb \"events\".max_execution_time = \"1m\"  # file".to_string(),
        "mongodb \"events\".max_result_rows = 100000  # file".to_string(),
        "mongodb \"events\".max_result_bytes = 33554432  # file".to_string(),
        "mongodb \"events\".max_query_size = 1048576  # file".to_string(),
        "mongodb \"events\".max_concurrent = 16  # file".to_string(),
        "mongodb \"events\".queue_wait = \"5s\"  # file".to_string(),
        "mongodb \"events\".max_concurrent_per_subject = 6  # file".to_string(),
    ];
    assert_eq!(mongo_lines(&fx, &loaded), expected);
    assert!(!render_print_config(&loaded).contains("mgepass"));
    // The start log shows the hidden URI too, and the source of each value that does not come from the file (T139).
    let config = fx.back(&start_log_config_json(&loaded));
    assert!(!config.contains("mgepass"), "{config}");
    assert!(config.contains(&format!("\"mongodb \\\"events\\\".uri\":\"{URI_HIDDEN}\"")), "{config}");
    let sources = fx.back(&start_log_sources_json(&loaded));
    assert!(sources.contains("\"mongodb \\\"events\\\".uri\":\"file:/run/secrets/mongodb-events/uri\""), "{sources}");
    assert!(!sources.contains("mgepass"));
}

#[test]
fn the_three_forms_of_the_uri_show_their_source_and_hide_the_password() {
    let fx = Fx::new();
    // The form E: the password stays hidden.
    let text = use_form(&open_file(&fx), "uri_file", "uri_env", "\"MGS_URI\"");
    let uri = fx.substitute(URI_TEXT).replace("mgepass", "pw-from-env");
    let loaded = fx.load_env(&text, &[("MGS_URI", uri.as_str())]).unwrap();
    let out = fx.back(&render_print_config(&loaded));
    assert!(out.contains(&format!("mongodb \"events\".uri = \"{URI_HIDDEN}\"  # env:MGS_URI\n")), "{out}");
    assert!(!out.contains("pw-from-env"));
    assert!(!format!("{loaded:?}").contains("pw-from-env"), "the Debug text of the load hides the password");
    assert!(!start_log_config_json(&loaded).contains("pw-from-env"));
    // The form V of a URI with no secret: the value shows as it is.
    let plain =
        "mongodb://hune_ro@db.example:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt";
    let loaded = fx.load(&with_uri(&fx, plain)).unwrap();
    let out = fx.back(&render_print_config(&loaded));
    assert!(out.contains(&format!("mongodb \"events\".uri = \"{plain}\"  # file\n")), "{out}");
    assert_eq!(loaded.config.mongo_sources[0].uri.user.as_deref(), Some("hune_ro"));
    // The form V of the X509 URI of the operator: no secret, so the file can hold it.
    let loaded = fx.load(&with_uri(&fx, X509_URI)).unwrap();
    let out = fx.back(&render_print_config(&loaded));
    assert!(out.contains(&format!("mongodb \"events\".uri = \"{X509_URI}\"  # file\n")), "{out}");
}

#[test]
fn the_uri_has_exactly_one_form() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Two forms stop the start.
    let two = add_line(&base, "  uri_file ", "  uri_env = \"MGS_URI\"");
    let e = fx.one(&two);
    assert!(e.starts_with("mongodb \"events\".uri: the file gives `uri_env` at line"), "{e}");
    assert!(e.contains("and `uri_file`; give exactly one form"), "{e}");
    // No form stops the start.
    let e = fx.one(&remove(&base, "mongodb.uri_file"));
    assert!(e.contains("mongodb \"events\".uri: missing attribute; give `uri`, `uri_env` or `uri_file`"), "{e}");
    // A variable that does not exist, an empty variable, an absent file, an empty file, a relative path.
    let env_form = use_form(&base, "uri_file", "uri_env", "\"MGS_ABSENT\"");
    assert_eq!(
        fx.one(&env_form),
        format!(
            "mongodb \"events\".uri: the environment variable MGS_ABSENT is not set (line {})",
            line_of(&env_form, "uri_env")
        )
    );
    let env_form = use_form(&base, "uri_file", "uri_env", "\"MGS_EMPTY\"");
    let e = fx.load_env(&env_form, &[("MGS_EMPTY", "")]).unwrap_err();
    assert!(e[0].contains("the value of the environment variable MGS_EMPTY is empty"), "{e:?}");
    let e = fx.one(&set(&base, "mongodb.uri_file", "\"/nonexistent/mongo-uri\""));
    assert!(e.starts_with("mongodb \"events\".uri: cannot read the file /nonexistent/mongo-uri:"), "{e}");
    crate::config::test_support::write_file(fx.dir.path().join("empty"), "\n").unwrap();
    let e = fx.one(&set(&base, "mongodb.uri_file", &quoted(&fx.path("empty"))));
    assert!(e.contains(&format!("the file {} is empty", fx.path("empty"))), "{e}");
    let e = fx.one(&set(&base, "mongodb.uri_file", "\"relative\""));
    assert!(e.contains("expected an absolute path of 1 to 4096 bytes"), "{e}");
    // The other keys refuse the forms E and F.
    let e = fx.one(&add_line(&base, "  databases ", "  label_file = \"/x\""));
    assert!(e.contains("`label` accepts only a value in the file, not `_env` or `_file`"), "{e}");
}

#[test]
fn a_uri_in_the_file_with_a_password_stops_the_start_and_never_shows_it() {
    let fx = Fx::new();
    let text = with_uri(&fx, URI_TEXT);
    let e = uri_error(&fx, &text);
    assert_eq!(
        e,
        "expected a URI with no secret in clear text; give it with `uri_file` or `uri_env`, found a password in the user information (value hidden)"
    );
    assert!(!fx.one(&text).contains("mgepass"));
    // Each read mode refuses it, also the modes that do not check the source blocks (13.5, 13.18).
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, &text).unwrap();
    for mode in [ReadMode::Nothing, ReadMode::Files, ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let e = load_with(&file, &CapturedEnvironment::default(), mode).unwrap_err();
        assert!(
            e[0].to_string().contains("no secret in clear text") && !e[0].to_string().contains("mgepass"),
            "{mode:?}"
        );
    }
    // An empty password is a password too.
    let e = uri_error(&fx, &with_uri(&fx, "mongodb://hune_ro:@db/?authSource=admin"));
    assert!(e.ends_with("found a password in the user information (value hidden)"), "{e}");
}

#[test]
fn a_uri_in_the_file_with_an_option_of_a_credential_stops_the_start_and_names_the_option() {
    let fx = Fx::new();
    for (option, value) in [
        ("tlsCertificateKeyFilePassword", "k3y-pass"),
        ("proxyPassword", "pr0xy-pass"),
        ("authMechanismProperties", "AWS_SESSION_TOKEN:t0ken"),
        ("TLSCERTIFICATEKEYFILEPASSWORD", "k3y-pass"),
    ] {
        let text = with_uri(&fx, &format!("mongodb://hune_ro@db/?tls=true&{option}={value}"));
        let e = fx.one(&text);
        let canonical = hune_source::mongo_uri::SECRET_OPTIONS.iter().find(|n| n.eq_ignore_ascii_case(option)).unwrap();
        assert!(e.contains(&format!("found the option `{canonical}` (value hidden)")), "{e}");
        assert!(!e.contains(value), "{e}");
    }
    // The same options from `uri_env` pass this check and meet the next one: the driver of this build refuses
    // `tlsCertificateKeyFilePassword`, and the error hides the value.
    let text = use_form(&open_file(&fx), "uri_file", "uri_env", "\"MGS_URI\"");
    let e = fx
        .load_env(&text, &[("MGS_URI", "mongodb://hune_ro:pw-xyz@db/?tls=true&tlsCertificateKeyFilePassword=k3y-pass")])
        .unwrap_err();
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(
        e[0].starts_with("mongodb \"events\".uri: expected a MongoDB connection string that the driver accepts"),
        "{e:?}"
    );
    assert!(!e[0].contains("k3y-pass") && !e[0].contains("pw-xyz"), "{e:?}");
    assert!(e[0].contains("tlsCertificateKeyFilePassword=<hidden>"), "{e:?}");
}

#[test]
fn an_error_of_the_key_table_never_shows_the_uri() {
    // T139: the error of stage 1 for a URI hides the value in each form, as for a secret.
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = use_form(&base, "uri_file", "uri", "\"mongodb://hune_ro:pw-xyz@db /\"");
    let e = fx.one(&text);
    assert!(e.starts_with("mongodb \"events\".uri: expected a text of 1 to 4096 bytes"), "{e}");
    assert!(e.contains("found (value hidden)") && !e.contains("pw-xyz"), "{e}");
    let text = use_form(&base, "uri_file", "uri_env", "\"MGS_URI\"");
    let e = fx.load_env(&text, &[("MGS_URI", "mongodb://hune_ro:pw-xyz@db /")]).unwrap_err();
    assert!(e[0].contains("(value hidden)") && !e[0].contains("pw-xyz"), "{e:?}");
}

#[test]
fn the_debug_text_of_the_load_never_holds_the_password() {
    let fx = Fx::new();
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(!format!("{:?}", loaded.config).contains("mgepass"));
    assert!(!format!("{loaded:?}").contains("mgepass"));
    assert_eq!(loaded.config.mongo_sources[0].uri.expose(), fx.substitute(URI_TEXT), "the driver gets the text");
}

// ---------------------------------------------------------------------------------------
// The checks of the URI (13.13).
// ---------------------------------------------------------------------------------------

#[test]
fn a_uri_that_the_driver_refuses_gives_the_message_of_the_driver_with_the_secret_hidden() {
    let fx = Fx::new();
    let text = use_form(&open_file(&fx), "uri_file", "uri_env", "\"MGS_URI\"");
    for (uri, part) in [
        ("hune_ro:pw-xyz@db", "connection string contains no scheme"),
        ("mongodb://hune_ro:pw-xyz@db/?bogusOption=1", "bogusoption is an invalid option"),
        ("mongodb://hune_ro:pw-xyz@a,b/?directConnection=true", "direct"),
        ("mongodb://hune_ro:pw-xyz@db/?compressors=zstd", "compressors is an invalid option"),
        ("mongodb://hune_ro:pw-xyz@db/?socketTimeoutMS=10", "socketTimeoutMS"),
        ("mongodb://hune_ro:pw-xyz@db/?tlsAllowInvalidHostnames=true", "tlsallowinvalidhostnames"),
        ("mongodb://hune_ro:pw-xyz@db/?authMechanism=GSSAPI", "GSSAPI"),
    ] {
        let e = fx.load_env(&text, &[("MGS_URI", uri)]).unwrap_err();
        assert_eq!(e.len(), 1, "{uri}: {e:?}");
        assert!(
            e[0].starts_with(
                "mongodb \"events\".uri: expected a MongoDB connection string that the driver accepts, found \""
            ),
            "{e:?}"
        );
        assert!(e[0].contains(part), "{uri}: {e:?}");
        assert!(!e[0].contains("pw-xyz"), "{uri}: {e:?}");
    }
}

#[test]
fn a_password_with_an_unencoded_question_mark_or_a_kelvin_sign_never_shows() {
    // C-2 of the security review C. The driver ends the user information at the first `?`, so it does not see this
    // password. In the file, the check of a secret finds it. From a variable, the start refuses the text before the
    // driver, and the message hides the text up to the last `@`.
    let fx = Fx::new();
    let uri = "mongodb://hune_ro:pa?ss@db-1:27017/?tls=true";
    assert_eq!(
        uri_error(&fx, &with_uri(&fx, uri)),
        "expected a URI with no secret in clear text; give it with `uri_file` or `uri_env`, found a password in the user information (value hidden)"
    );
    let text = use_form(&open_file(&fx), "uri_file", "uri_env", "\"MGS_URI\"");
    let e = fx.load_env(&text, &[("MGS_URI", uri)]).unwrap_err();
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(
        e[0].starts_with(
            "mongodb \"events\".uri: expected a URI with no `@` after the first `?`, found \"mongodb://<hidden>@db-1:27017/?tls=true\""
        ),
        "{e:?}"
    );
    assert!(!e[0].contains("pa?ss") && !e[0].contains(":pa"), "{e:?}");
    // The driver lowercases U+212A KELVIN SIGN to `k`, and so does the check of a secret in the file.
    let e =
        uri_error(&fx, &with_uri(&fx, "mongodb://hune_ro@db/?tls=true&tlsCertificate\u{212A}eyFilePassword=k3y-pass"));
    assert_eq!(
        e,
        "expected a URI with no secret in clear text; give it with `uri_file` or `uri_env`, found the option `tlsCertificateKeyFilePassword` (value hidden)"
    );
}

#[test]
fn the_scheme_mongodb_srv_stops_the_start() {
    let fx = Fx::new();
    let e = uri_error(&fx, &with_uri(&fx, "mongodb+srv://hune_ro@cluster.example.org/?tls=true"));
    assert_eq!(
        e,
        "expected the scheme mongodb, found the scheme mongodb+srv in \"mongodb+srv://hune_ro@cluster.example.org/?tls=true\": this build has no resolver of DNS SRV records (8b.4)"
    );
}

#[test]
fn each_option_that_hune_sets_itself_stops_the_start_by_its_name() {
    let fx = Fx::new();
    for (option, value, reason) in [
        ("appName", "other", "Hune sets the name of the application (8b.11)"),
        ("readPreference", "primary", "the key read_preference sets the read preference of each command (8b.5)"),
        ("readConcernLevel", "majority", "each command has the read concern local (8b.5)"),
        ("w", "majority", "Hune sends no write, so a write concern has no effect"),
        ("retryReads", "true", "a query never gets a retry (8b.5)"),
        ("maxPoolSize", "100", "the pool of the source follows max_concurrent (8b.9)"),
        ("uuidRepresentation", "javaLegacy", "the driver keeps the value and never uses it"),
        ("authMechanismProperties", "SERVICE_NAME:x", ""),
    ] {
        let uri = format!("mongodb://hune_ro@db/?{option}={value}");
        let text = use_form(&open_file(&fx), "uri_file", "uri_env", "\"MGS_URI\"");
        let e = fx.load_env(&text, &[("MGS_URI", uri.as_str())]).unwrap_err();
        assert_eq!(e.len(), 1, "{e:?}");
        // The value of `authMechanismProperties` can hold a credential, so the message hides it (13.20).
        let shown = hune_source::mongo_uri::hide_secrets(&uri);
        assert!(
            e[0].starts_with(&format!(
                "mongodb \"events\".uri: expected a URI with no option `{option}`, found \"{shown}\": {reason}"
            )),
            "{e:?}"
        );
    }
}

#[test]
fn a_uri_with_no_login_or_an_unsupported_mechanism_stops_the_start() {
    let fx = Fx::new();
    let e = uri_error(&fx, &with_uri(&fx, "mongodb://db:27017/?tls=true"));
    assert_eq!(
        e,
        "expected a URI with a login: a user name, or authMechanism=MONGODB-X509, found \"mongodb://db:27017/?tls=true\""
    );
    let e = uri_error(&fx, &with_uri(&fx, "mongodb://db/?authMechanism=MONGODB-OIDC"));
    assert!(e.contains("found the mechanism MONGODB-OIDC"), "{e}");
    let e = uri_error(&fx, &with_uri(&fx, "mongodb://db/?authMechanism=MONGODB-X509&tls=true"));
    assert!(e.starts_with("expected the option `tlsCertificateKeyFile` with the login MONGODB-X509"), "{e}");
}

#[test]
fn the_files_of_the_uri_get_the_checks_of_13_13() {
    let fx = Fx::new();
    // A relative path.
    let e = uri_error(&fx, &with_uri(&fx, "mongodb://hune_ro@db/?tlsCAFile=ca.pem"));
    assert!(e.starts_with("expected an absolute path in the option `tlsCAFile`"), "{e}");
    // A CA file that does not exist, and one that is not a CA file.
    let e = uri_error(&fx, &with_uri(&fx, "mongodb://hune_ro@db/?tlsCAFile=/nonexistent/ca.pem"));
    assert!(e.starts_with("cannot read the file /nonexistent/ca.pem: ") && e.ends_with("(option tlsCAFile)"), "{e}");
    crate::config::test_support::write_file(fx.dir.path().join("bad.pem"), "not a certificate\n").unwrap();
    let e = uri_error(&fx, &with_uri(&fx, &format!("mongodb://hune_ro@db/?tlsCAFile={}", fx.path("bad.pem"))));
    assert!(e.contains("is not valid: text outside the PEM blocks at line 1 (option tlsCAFile)"), "{e}");
    // A key file that does not exist, a key with a password, a file with no key.
    let x509 = |key: &str| format!("mongodb://db/?authMechanism=MONGODB-X509&tls=true&tlsCertificateKeyFile={key}");
    let e = uri_error(&fx, &with_uri(&fx, &x509("/nonexistent/client.pem")));
    assert!(e.starts_with("cannot read the file /nonexistent/client.pem: "), "{e}");
    assert!(e.ends_with("(option tlsCertificateKeyFile)"), "{e}");
    let encrypted = include_str!("../../../../../tests/fixtures/config/client-encrypted-key.pem");
    let cert = CLIENT_PEM.split("-----BEGIN PRIVATE KEY-----").next().unwrap();
    crate::config::test_support::write_file(fx.dir.path().join("enc.pem"), format!("{cert}{encrypted}")).unwrap();
    let e = uri_error(&fx, &with_uri(&fx, &x509(&fx.path("enc.pem"))));
    assert!(e.contains("a PEM block that is not a certificate or a private key with no password"), "{e}");
    let e = uri_error(&fx, &with_uri(&fx, &x509("/run/secrets/mongodb-events-ca/ca.crt")));
    assert!(e.contains("0 private keys; expected exactly 1"), "{e}");
    // The good files load, and the typed block holds their bytes.
    let loaded = fx.load(&with_uri(&fx, X509_URI)).unwrap();
    let m = &loaded.config.mongo_sources[0];
    assert_eq!(m.tls_ca_pem.as_deref(), Some(CA_A.as_bytes()));
    assert_eq!(m.tls_certificate_key_pem.as_deref(), Some(CLIENT_PEM.as_bytes()));
}

// ---------------------------------------------------------------------------------------
// The other keys: ranges and rules of values.
// ---------------------------------------------------------------------------------------

#[test]
fn each_key_of_the_block_is_necessary_and_the_error_names_it() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let line = line_of(&base, "mongodb \"events\" {");
    let mut count = 0;
    for key in SCHEMA.keys.iter().filter(|k| k.path.starts_with("mongodb.")) {
        if key.path == "mongodb.max_concurrent_per_subject" {
            continue;
        }
        let (block_path, attr) = key.path.rsplit_once('.').unwrap();
        let at = locate(&base, block_path, attr)
            .or_else(|| locate(&base, block_path, &format!("{attr}_file")))
            .unwrap_or_else(|| panic!("{}", key.path));
        let mut lines: Vec<&str> = base.lines().collect();
        lines.remove(at);
        let text = lines.join("\n") + "\n";
        let shown = key.path.replacen("mongodb", "mongodb \"events\"", 1);
        let errors = fx.errors(&text);
        assert!(errors.len() == 1, "{shown}: {errors:?}");
        assert!(errors[0].starts_with(&format!("{shown}: missing ")), "{}", errors[0]);
        assert!(errors[0].ends_with(&format!("(line {line})")), "{}", errors[0]);
        count += 1;
    }
    assert_eq!(count, 12);
}

#[test]
fn a_value_outside_its_range_is_refused_with_the_key_the_type_and_the_value() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let cases = [
        ("mongodb.max_concurrent", "257", "an integer from 1 to 256"),
        ("mongodb.max_concurrent", "0", "an integer from 1 to 256"),
        ("mongodb.max_concurrent_per_subject", "257", "an integer from 1 to 256"),
        ("mongodb.max_concurrent_per_subject", "0", "an integer from 1 to 256"),
        ("mongodb.max_result_rows", "1000000001", "an integer from 1 to 1000000000"),
        ("mongodb.max_result_rows", "0", "an integer from 1 to 1000000000"),
        ("mongodb.max_result_bytes", "1048575", "a size in bytes from 1048576 to 1073741824"),
        ("mongodb.max_result_bytes", "1073741825", "a size in bytes from 1048576 to 1073741824"),
        ("mongodb.max_query_size", "262143", "a size in bytes from 262144 to 8388608"),
        ("mongodb.max_query_size", "8388609", "a size in bytes from 262144 to 8388608"),
        ("mongodb.connect_timeout", "\"99ms\"", "a duration from 100ms to 1m"),
        ("mongodb.connect_timeout", "\"61s\"", "a duration from 100ms to 1m"),
        ("mongodb.queue_wait", "\"61s\"", "a duration from 0s to 1m"),
        ("mongodb.max_execution_time", "\"0s\"", "a duration from 1s to 1h"),
        ("mongodb.max_execution_time", "\"3601s\"", "a duration from 1s to 1h"),
        (
            "mongodb.read_preference",
            "\"Primary\"",
            "\"primary\", \"primaryPreferred\", \"secondary\", \"secondaryPreferred\" or \"nearest\"",
        ),
    ];
    for (key, value, expected) in cases {
        let text = set(&base, key, value);
        let e = fx.one(&text);
        let shown = key.replacen("mongodb", "mongodb \"events\"", 1);
        assert!(e.starts_with(&format!("{shown}: expected {expected}, found {value}")), "{e}");
    }
    // No coercion: an integer for a text, a text for a list.
    let e = fx.one(&set(&base, "mongodb.label", "7"));
    assert!(e.starts_with("mongodb \"events\".label: expected a text"), "{e}");
    let e = fx.one(&set(&base, "mongodb.databases", "\"analytics\""));
    assert!(e.starts_with("mongodb \"events\".databases: expected a list of 1 to 8 texts"), "{e}");
    // The URI is a text of 1 to 4096 bytes with no blank.
    let e = fx.one(&set(&base, "mongodb.uri", "\"mongodb://hune_ro@db /\""));
    assert!(
        e.starts_with(
            "mongodb \"events\".uri: expected a text of 1 to 4096 bytes with no space and no control character"
        ),
        "{e}"
    );
    let e = fx.one(&set(&base, "mongodb.uri", &quoted(&format!("mongodb://hune_ro@db/?appName={}", "a".repeat(4096)))));
    assert!(e.starts_with("mongodb \"events\".uri: expected a text of 1 to 4096 bytes"), "{e}");
}

#[test]
fn each_numeric_and_duration_key_accepts_its_minimum_and_its_maximum() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let cases = [
        ("mongodb.max_result_rows", "1"),
        ("mongodb.max_result_rows", "1000000000"),
        ("mongodb.max_result_bytes", "1048576"),
        ("mongodb.max_query_size", "262144"),
        ("mongodb.max_query_size", "8388608"),
        ("mongodb.max_concurrent", "256"),
        ("mongodb.connect_timeout", "\"100ms\""),
        ("mongodb.connect_timeout", "\"1m\""),
        ("mongodb.queue_wait", "\"0s\""),
        ("mongodb.queue_wait", "\"1m\""),
        ("mongodb.max_execution_time", "\"1s\""),
        ("mongodb.max_execution_time", "\"1h\""),
    ];
    for (key, value) in cases {
        let mut text = set(&base, key, value);
        if key == "mongodb.max_result_bytes" || key == "mongodb.max_result_rows" {
            text = set(&text, "server.max_result_memory_bytes", "2147483648");
        }
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{key} = {value}");
    }
    let text = set(&base, "mongodb.max_result_bytes", "1073741824");
    let text = set(&text, "server.max_result_memory_bytes", "2147483648");
    assert_eq!(fx.errors(&text), Vec::<String>::new());
    let text = set(&set(&base, "mongodb.max_concurrent", "1"), "mongodb.max_concurrent_per_subject", "1");
    assert_eq!(fx.errors(&text), Vec::<String>::new());
}

#[test]
fn a_whole_number_of_seconds_is_necessary_for_max_execution_time() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let e = fx.one(&set(&base, "mongodb.max_execution_time", "\"1500ms\""));
    assert!(
        e.starts_with("mongodb \"events\".max_execution_time: expected a whole number of seconds, found \"1500ms\""),
        "{e}"
    );
    assert!(fx.errors(&set(&base, "mongodb.max_execution_time", "\"2000ms\"")).is_empty());
}

#[test]
fn the_label_text_is_1_to_60_characters_and_the_block_label_follows_13_12() {
    let fx = Fx::new();
    let base = open_file(&fx);
    assert!(fx.errors(&set(&base, "mongodb.label", &quoted(&"é".repeat(60)))).is_empty());
    let e = fx.one(&set(&base, "mongodb.label", &quoted(&"é".repeat(61))));
    assert!(e.contains("expected a text of 1 to 60 characters"), "{e}");
    for ok in ["0", "a-b", &"a".repeat(40)] {
        let text = replace_once(&base, "mongodb \"events\" {", &format!("mongodb \"{ok}\" {{"));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    for bad in ["Events", "-a", "a_b", &"a".repeat(41)] {
        let text = replace_once(&base, "mongodb \"events\" {", &format!("mongodb \"{bad}\" {{"));
        let e = fx.one(&text);
        assert!(
            e.starts_with(&format!(
                "mongodb \"{bad}\": expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found"
            )),
            "{e}"
        );
    }
}

#[test]
fn the_list_databases_has_1_to_8_names_with_no_repeat() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for n in [1, 8] {
        assert_eq!(fx.errors(&set(&base, "mongodb.databases", &list(&names("db", n)))), Vec::<String>::new(), "{n}");
    }
    for n in [0, 9] {
        let e = fx.one(&set(&base, "mongodb.databases", &list(&names("db", n))));
        assert!(
            e.starts_with("mongodb \"events\".databases: expected a list of 1 to 8 texts, each of 1 to 63 bytes"),
            "{n}: {e}"
        );
    }
    for item in ["a", "A", "a_b", "a-b", "0", &"d".repeat(63)] {
        assert_eq!(fx.errors(&set(&base, "mongodb.databases", &format!("[\"{item}\"]"))), Vec::<String>::new());
    }
    for bad in ["a.b", "a b", "a$", "é", "a/b", "", &"d".repeat(64)] {
        let e = fx.one(&set(&base, "mongodb.databases", &format!("[\"{bad}\"]")));
        assert!(e.starts_with("mongodb \"events\".databases: expected "), "{bad}: {e}");
    }
    let e = fx.one(&set(&base, "mongodb.databases", "[\"a.b\"]"));
    assert!(e.contains("expected an item that matches ^[A-Za-z0-9_-]{1,63}$, found \"a.b\""), "{e}");
    let e = fx.one(&set(&base, "mongodb.databases", "[\"a\", \"b\", \"a\"]"));
    assert!(e.contains("expected a list with no repeated item, found \"a\" more than once"), "{e}");
    assert_eq!(fx.errors(&set(&base, "mongodb.databases", "[\"a\", \"A\"]")), Vec::<String>::new());
}

#[test]
fn the_list_collections_has_1_to_64_names_with_no_repeat() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for n in [1, 64] {
        assert_eq!(fx.errors(&set(&base, "mongodb.collections", &list(&names("c", n)))), Vec::<String>::new(), "{n}");
    }
    for n in [0, 65] {
        let e = fx.one(&set(&base, "mongodb.collections", &list(&names("c", n))));
        assert!(
            e.starts_with("mongodb \"events\".collections: expected a list of 1 to 64 texts, each of 1 to 100 bytes"),
            "{n}: {e}"
        );
    }
    for ok in ["a", "_a", "0", "a.b", "a-b", "node_load", "system", "systemx.y", &format!("a{}", "b".repeat(99))] {
        assert_eq!(fx.errors(&set(&base, "mongodb.collections", &format!("[\"{ok}\"]"))), Vec::<String>::new(), "{ok}");
    }
    for bad in ["system.profile", "system.views", "$cmd", "a b", ".a", "-a", "a$b", "é", &"b".repeat(101)] {
        let e = fx.one(&set(&base, "mongodb.collections", &format!("[\"{bad}\"]")));
        assert!(e.starts_with("mongodb \"events\".collections: expected "), "{bad}: {e}");
    }
    let e = fx.one(&set(&base, "mongodb.collections", "[\"x\", \"x\"]"));
    assert!(e.contains("expected a list with no repeated item, found \"x\" more than once"), "{e}");
}

#[test]
fn a_removed_key_is_an_unknown_key_and_a_duplicate_key_stops_the_start() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // The keys of the connection before the URI are unknown: no alias (8b.4, CHANGELOG).
    for (name, value) in [
        ("topology", "\"direct\""),
        ("host", "\"db\""),
        ("port", "27017"),
        ("hosts", "[\"a:1\", \"b:1\"]"),
        ("replica_set", "\"rs0\""),
        ("user", "\"hune_ro\""),
        ("password_file", "\"/x\""),
        ("auth_database", "\"admin\""),
        ("tls_mode", "\"verify-full\""),
        ("srv", "true"),
        ("auth_mechanism", "\"PLAIN\""),
        ("read_concern", "\"majority\""),
    ] {
        let text = add_line(&base, "  databases ", &format!("  {name} = {value}"));
        let e = fx.one(&text);
        let shown = name.strip_suffix("_file").unwrap_or(name);
        assert!(e.starts_with(&format!("mongodb \"events\".{shown}")) && e.contains("unknown attribute"), "{e}");
    }
    let text = format!("{}  tls {{\n    ca_file = \"/x\"\n  }}\n}}\n", base.trim_end().strip_suffix('}').unwrap());
    let e = fx.one(&text);
    assert!(e.starts_with("mongodb \"events\".tls: unknown block"), "{e}");
    let errors = fx.errors(&add_line(&base, "  databases ", "  queue_wait = \"1s\""));
    assert!(errors.iter().any(|e| e.contains("duplicate attribute")), "{errors:?}");
}

// ---------------------------------------------------------------------------------------
// The contradictions C14, C15, C23 to C25, C27 and C49.
// ---------------------------------------------------------------------------------------

#[test]
fn c14_the_file_has_one_to_sixty_four_source_blocks_in_all_of_the_seven_kinds() {
    let fx = Fx::new();
    let many = |counts: [usize; 7]| seven_kinds_file(&fx, counts);
    let all = "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all";
    let names = "clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis";
    let loaded = fx.load(&many([10, 9, 9, 9, 9, 9, 9])).unwrap();
    assert_eq!((loaded.config.clickhouse.len(), loaded.config.mongo_sources.len()), (10, 9));
    assert_eq!(fx.load(&many([0, 0, 1, 0, 0, 0, 0])).unwrap().config.mongo_sources.len(), 1);
    assert_eq!(fx.load(&many([0, 0, 64, 0, 0, 0, 0])).unwrap().config.mongo_sources.len(), 64);
    assert_eq!(fx.one(&many([10, 10, 9, 9, 9, 9, 9])), format!("{names}: {all}, found 65"));
    assert_eq!(
        fx.one(&many([0, 0, 65, 0, 0, 0, 0])),
        "mongodb: expected 0 to 64 blocks `mongodb \"<label>\"`, found 65"
    );
    assert_eq!(fx.one(&many([0; 7])), format!("{names}: {all}, found 0"));
}

#[test]
fn c15_a_label_is_unique_across_the_seven_kinds() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = replace_once(&base, "mongodb \"events\" {", "mongodb \"prod\" {");
    let first = line_of(&text, "clickhouse \"prod\" {");
    let second = line_of(&text, "mongodb \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "mongodb \"prod\": duplicate label; the first block with this label is `clickhouse \"prod\"` at line {first} (line {second})"
        )
    );
    for (other, kind_block, old) in [
        ("postgres", fx.substitute(&postgres::block(false)), "postgres \"metrics\" {"),
        ("kafka", fx.substitute(&kafka::block(false)), "kafka \"events\" {"),
        ("redis", fx.substitute(&redis::block(false)), "redis \"cache\" {"),
    ] {
        let text = append(&base, &kind_block);
        let text = replace_once(&text, old, &format!("{other} \"events\" {{"));
        let first = line_of(&text, "mongodb \"events\" {");
        let second = line_of(&text, &format!("{other} \"events\" {{"));
        assert_eq!(
            fx.one(&text),
            format!(
                "{other} \"events\": duplicate label; the first block with this label is `mongodb \"events\"` at line {first} (line {second})"
            )
        );
    }
    let text = append(&base, &fx.substitute(&block(false)));
    let e = fx.one(&text);
    assert!(e.starts_with("mongodb \"events\": duplicate label; the first block with this label is at line"), "{e}");
}

#[test]
fn c23_the_memory_budget_is_at_least_two_times_the_result_bytes_of_each_source() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = set(&base, "server.max_result_memory_bytes", "33554432");
    let errors = fx.errors(&text);
    assert!(
        errors.contains(
            &"server.max_result_memory_bytes, mongodb \"events\".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `mongodb \"events\".max_result_bytes` (33554432)".to_string()
        ),
        "{errors:#?}"
    );
    let text = set(&text, "mongodb.max_result_bytes", "16777216");
    let text = set(&text, "clickhouse.max_result_bytes", "16777216");
    assert!(fx.errors(&text).is_empty());
}

#[test]
fn c24_the_value_for_each_subject_is_at_most_max_concurrent() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    assert_eq!(
        fx.one(&set(&base, "mongodb.max_concurrent_per_subject", "20")),
        "mongodb \"events\".max_concurrent_per_subject, mongodb \"events\".max_concurrent: `mongodb \"events\".max_concurrent_per_subject` (20) is more than `mongodb \"events\".max_concurrent` (16)"
    );
    assert!(fx.errors(&set(&base, "mongodb.max_concurrent_per_subject", "16")).is_empty());
}

#[test]
fn c25_max_concurrent_per_subject_exists_only_in_the_mode_authzen() {
    let fx = Fx::new();
    let text = append(&fx.local(), &fx.substitute(&block(true)));
    assert_eq!(
        fx.one(&text),
        format!(
            "mongodb \"events\".max_concurrent_per_subject: not permitted when `access.mode` is \"open\"; the key is only for `access.mode` = \"authzen\" (line {})",
            line_of(&text, "max_concurrent_per_subject")
        )
    );
}

#[test]
fn c27_the_list_databases_holds_none_of_admin_local_and_config() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for name in ["admin", "local", "config"] {
        let text = set(&base, "mongodb.databases", &format!("[\"analytics\", \"{name}\"]"));
        assert_eq!(
            fx.one(&text),
            format!(
                "mongodb \"events\".databases: expected a name that is not \"admin\", \"local\" or \"config\", found \"{name}\" (line {})",
                line_of(&text, "databases")
            )
        );
    }
    assert!(fx.errors(&set(&base, "mongodb.databases", "[\"Admin\", \"LOCAL\", \"Config\"]")).is_empty());
    assert_eq!(fx.errors(&set(&base, "mongodb.databases", "[\"admin\", \"local\"]")).len(), 2);
}

#[test]
fn c49_the_timeouts_of_the_uri_have_the_value_of_connect_timeout() {
    let fx = Fx::new();
    // The URI of the operator has serverSelectionTimeoutMS=5000 and the block has 5s: valid.
    assert!(fx.errors(&with_uri(&fx, X509_URI)).is_empty());
    let text = with_uri(&fx, &X509_URI.replace("serverSelectionTimeoutMS=5000", "serverSelectionTimeoutMS=30000"));
    assert_eq!(
        fx.one(&text),
        "mongodb \"events\".uri, mongodb \"events\".connect_timeout: the option `serverSelectionTimeoutMS` of `mongodb \"events\".uri` (30000) differs from `mongodb \"events\".connect_timeout` (\"5s\"); give the same time or remove the option"
    );
    let text = with_uri(&fx, "mongodb://hune_ro@db/?connectTimeoutMS=4999&serverSelectionTimeoutMS=4999");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("the option `connectTimeoutMS`") && errors[1].contains("`serverSelectionTimeoutMS`"));
    let text = with_uri(&fx, "mongodb://hune_ro@db/?connectTimeoutMS=100");
    assert!(fx.errors(&set(&text, "mongodb.connect_timeout", "\"100ms\"")).is_empty());
    // No option: no contradiction.
    assert!(fx.errors(&with_uri(&fx, "mongodb://hune_ro@db/")).is_empty());
}

#[test]
fn stage_2_and_3_do_not_run_when_stage_1_has_an_error() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = replace_once(&base, "mongodb \"events\" {", "mongodb \"prod\" {");
    let text = set(&text, "mongodb.max_concurrent", "0");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("mongodb \"prod\".max_concurrent:"));
    // A bad URI (stage 2) hides C49 (stage 3).
    let text = with_uri(&fx, "mongodb://hune_ro@db/?appName=x&serverSelectionTimeoutMS=1");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("no option `appName`"), "{errors:?}");
}

// ---------------------------------------------------------------------------------------
// The warnings W8 and W16.
// ---------------------------------------------------------------------------------------

#[test]
fn w8_a_uri_with_no_tls_for_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let loaded = fx.load(&with_uri(&fx, "mongodb://hune_ro@db.example:27017/?directConnection=true")).unwrap();
    let w = mongo_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "mongodb \"events\".uri");
    assert_eq!(w[0].message, "mongodb \"events\".uri has no TLS for a host that is not a loopback address.");
    assert_eq!(loaded.warnings.last().unwrap().key, "mongodb \"events\".uri");
    for uri in [
        "mongodb://hune_ro@127.0.0.1/",
        "mongodb://hune_ro@LocalHost:27018/",
        "mongodb://hune_ro@[::1]:27017/",
        "mongodb://hune_ro@localhost:1,127.9.9.9:2/",
        "mongodb://hune_ro@%2Ftmp%2Fmongodb-27017.sock/",
        "mongodb://hune_ro@db.example/?tls=true",
    ] {
        assert!(mongo_warnings(&fx.load(&with_uri(&fx, uri)).unwrap()).is_empty(), "{uri}");
    }
    // One remote host is enough, and the block gets one warning.
    let loaded = fx.load(&with_uri(&fx, "mongodb://hune_ro@localhost:1,mongo-2:2,mongo-3:3/?tls=false")).unwrap();
    assert_eq!(mongo_warnings(&loaded).len(), 1);
}

#[test]
fn w16_tls_insecure_gives_a_warning_at_each_start_that_names_the_source_and_the_option() {
    let fx = Fx::new();
    let loaded = fx.load(&with_uri(&fx, X509_URI)).unwrap();
    let w = mongo_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "mongodb \"events\".uri");
    assert_eq!(
        w[0].message,
        "mongodb \"events\".uri has tlsInsecure=true: Hune does not check the certificate and the host name of the server, so a person in the middle can read and change the link."
    );
    let loaded = fx.load(&with_uri(&fx, "mongodb://hune_ro@db/?tlsAllowInvalidCertificates=true")).unwrap();
    assert!(
        mongo_warnings(&loaded)[0].message.starts_with("mongodb \"events\".uri has tlsAllowInvalidCertificates=true:")
    );
    // `false` gives no warning. W16 comes after W15 and before W18 (13.15).
    assert!(mongo_warnings(&fx.load(&with_uri(&fx, "mongodb://hune_ro@db/?tlsInsecure=false")).unwrap()).is_empty());
    let mysql = fx
        .substitute(&mysql::block(false))
        .replace("\"verify-full\"", "\"disable\"")
        .replace("\"caching_sha2_password\"", "\"mysql_native_password\"");
    let mysql = mysql.split("\n  tls {").next().unwrap().to_string() + "\n}\n";
    let loaded = fx.load(&append(&with_uri(&fx, X509_URI), &mysql)).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).filter(|k| k.starts_with("m")).collect();
    assert_eq!(keys, ["mysql \"shop\".tls_mode", "mongodb \"events\".uri"]);
}

#[test]
fn each_mongodb_block_gets_its_own_warning_in_file_order() {
    let fx = Fx::new();
    let base = with_uri(&fx, "mongodb://hune_ro@db/?tlsInsecure=true");
    let second = base.split_once("\nmongodb \"events\" {").unwrap().1;
    let text = format!("{base}\nmongodb \"other\" {{{second}");
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = mongo_warnings(&loaded).iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["mongodb \"events\".uri", "mongodb \"other\".uri"]);
}

// ---------------------------------------------------------------------------------------
// The build without the driver and the read modes.
// ---------------------------------------------------------------------------------------

#[test]
fn a_build_without_the_driver_refuses_each_mongodb_block_and_names_the_missing_driver() {
    let fx = Fx::new();
    let base = open_file(&fx);
    crate::config::test_support::set_mongo_driver(false);
    let result = fx.errors(&base);
    crate::config::test_support::set_mongo_driver(true);
    assert_eq!(
        result,
        [format!(
            "mongodb \"events\": this build has no MongoDB driver (line {})",
            line_of(&base, "mongodb \"events\" {")
        )]
    );
    let second = base.split_once("\nmongodb \"events\" {").unwrap().1;
    let text = format!("{base}\nmongodb \"other\" {{{second}");
    crate::config::test_support::set_mongo_driver(false);
    let result = fx.errors(&text);
    let local = fx.errors(&fx.local());
    crate::config::test_support::set_mongo_driver(true);
    assert_eq!(result.len(), 2, "{result:?}");
    assert!(local.is_empty());
}

#[test]
fn a_build_without_the_driver_loads_the_modes_that_need_no_driver() {
    let fx = Fx::new();
    let file = fx.dir.path().join("hune.hcl");
    let env = CapturedEnvironment::default();
    crate::config::test_support::write_file(&file, open_file(&fx)).unwrap();
    crate::config::test_support::set_mongo_driver(false);
    let all = load_with(&file, &env, ReadMode::All).is_err();
    let nothing = load_with(&file, &env, ReadMode::Nothing).is_err();
    let store = load_with(&file, &env, ReadMode::StoreCommands).is_ok();
    let import = load_with(&file, &env, ReadMode::ImportWrite).is_ok();
    crate::config::test_support::write_file(&file, set(&open_file(&fx), "mongodb.databases", "[\"a.b\"]")).unwrap();
    let mixed = load_with(&file, &env, ReadMode::All);
    crate::config::test_support::set_mongo_driver(true);
    assert!(all && nothing && store && import);
    assert_eq!(mixed.unwrap_err().len(), 2);
}

#[test]
fn the_read_modes_read_the_uri_and_its_files_as_13_18_says() {
    let fx = Fx::new();
    let file = fx.dir.path().join("hune.hcl");
    let env = CapturedEnvironment::default();
    // `uri_file`: only the mode All reads the URI. The others show `<not read>`, and C49 and W16 do not run.
    crate::config::test_support::write_file(&file, open_file(&fx)).unwrap();
    for mode in [ReadMode::Nothing, ReadMode::Files, ReadMode::ImportWrite, ReadMode::StoreCommands] {
        let loaded = load_with(&file, &env, mode).unwrap();
        let entry = loaded.effective.iter().find(|e| e.key == "mongodb \"events\".uri").unwrap();
        assert_eq!(entry.value, "<not read>", "{mode:?}");
        if mode != ReadMode::StoreCommands {
            let m = &loaded.config.mongo_sources[0];
            assert_eq!((m.uri.expose(), m.tls_ca_pem.as_ref()), ("", None), "{mode:?}");
        }
    }
    // A URI in the file whose CA file does not exist: the modes that read CA files refuse it, `check-files` does not
    // read the file (13.18), and the store modes do not check the block.
    let text = with_uri(&fx, "mongodb://hune_ro@db/?tls=true&tlsCAFile=/nonexistent/ca.pem");
    crate::config::test_support::write_file(&file, &text).unwrap();
    assert!(load_with(&file, &env, ReadMode::All).is_err());
    assert!(load_with(&file, &env, ReadMode::Nothing).is_err());
    let files = load_with(&file, &env, ReadMode::Files).unwrap();
    assert_eq!(
        files.config.mongo_sources[0].uri.tls_ca_file.as_deref(),
        Some(std::path::Path::new("/nonexistent/ca.pem"))
    );
    assert_eq!(files.config.mongo_sources[0].tls_ca_pem, None);
    assert!(load_with(&file, &env, ReadMode::StoreCommands).is_ok());
    assert!(load_with(&file, &env, ReadMode::ImportWrite).is_ok());
    // `check-files` still parses a URI in the file: a refused option stops it.
    crate::config::test_support::write_file(&file, with_uri(&fx, "mongodb://hune_ro@db/?appName=x")).unwrap();
    assert!(load_with(&file, &env, ReadMode::Files).is_err());
}

#[test]
fn the_labels_of_the_blocks_are_checked_by_the_import_mode_and_not_by_the_store_modes() {
    let fx = Fx::new();
    let text = replace_once(&open_file(&fx), "mongodb \"events\" {", "mongodb \"Events\" {");
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, &text).unwrap();
    let env = CapturedEnvironment::default();
    let errors = load_with(&file, &env, ReadMode::ImportWrite).unwrap_err();
    assert!(errors.iter().any(|e| e.to_string().starts_with("mongodb \"Events\": expected a label")), "{errors:?}");
    assert!(!load_with(&file, &env, ReadMode::StoreCommands).unwrap().mode.is_complete());
}

// ---------------------------------------------------------------------------------------
// The key table and the generated documents.
// ---------------------------------------------------------------------------------------

#[test]
fn the_reference_files_hold_no_mongodb_block() {
    for profile in [Profile::Local, Profile::Distributed] {
        assert!(!render_reference(ReferenceFormat::Hcl, profile).contains("mongodb"), "{profile:?}");
    }
}

#[test]
fn the_reference_document_has_the_tables_of_13_12b() {
    for needle in [
        "| `mongodb \"<id>\"` | 0 to 64 | always | never |",
        "## Block `mongodb \"<id>\"`",
        "| `mongodb \"<id>\".uri` | a text of 1 to 4096 bytes with no space and no control character | no | V, E, F | always | never | `uri_file = \"/run/secrets/mongodb-events/uri\"` |",
        "| `mongodb \"<id>\".databases` | a list of 1 to 8 texts, each of 1 to 63 bytes with no control character | no | V | always | never | `[\"analytics\"]` |",
        "| `mongodb \"<id>\".read_preference` | \"primary\", \"primaryPreferred\", \"secondary\", \"secondaryPreferred\" or \"nearest\" | no | V | always | never | `\"secondaryPreferred\"` |",
        "| `mongodb \"<id>\".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = \"authzen\"` | `access.mode = \"open\"` | `6` |",
    ] {
        assert!(REFERENCE_DOC.contains(needle.trim_end_matches(" |")), "{needle}");
    }
    for gone in
        ["mongodb \"<id>\".tls", "mongodb \"<id>\".topology", "mongodb \"<id>\".user", "mongodb \"<id>\".password"]
    {
        assert!(!REFERENCE_DOC.contains(&format!("`{gone}`")), "{gone}");
    }
}

#[test]
fn the_block_of_13_12b_is_in_the_key_table_in_the_order_of_the_spec() {
    let paths: Vec<&str> = SCHEMA.keys.iter().filter(|k| k.path.starts_with("mongodb.")).map(|k| k.path).collect();
    assert_eq!(
        paths,
        [
            "mongodb.label",
            "mongodb.uri",
            "mongodb.databases",
            "mongodb.collections",
            "mongodb.read_preference",
            "mongodb.connect_timeout",
            "mongodb.max_execution_time",
            "mongodb.max_result_rows",
            "mongodb.max_result_bytes",
            "mongodb.max_query_size",
            "mongodb.max_concurrent",
            "mongodb.queue_wait",
            "mongodb.max_concurrent_per_subject",
        ]
    );
    // The URI is not a secret key: its content can be one, and 13.13 checks the content.
    assert!(SCHEMA.keys.iter().filter(|k| k.path.starts_with("mongodb.")).all(|k| !k.secret));
    let forms: Vec<&str> = SCHEMA
        .keys
        .iter()
        .filter(|k| k.path.starts_with("mongodb.") && k.forms != hclconf::Forms::V)
        .map(|k| k.path)
        .collect();
    assert_eq!(forms, ["mongodb.uri"]);
    assert_eq!(SCHEMA.key("mongodb.uri").unwrap().forms, hclconf::Forms::Vef);
    for key in SCHEMA.keys.iter().filter(|k| k.path.starts_with("mongodb.")) {
        assert_ne!(key.doc_ref, hclconf::Ref::Absent, "{}", key.path);
        assert_eq!(key.refs, [hclconf::Ref::Absent, hclconf::Ref::Absent], "{}", key.path);
    }
}

// ---------------------------------------------------------------------------------------
// The typed result.
// ---------------------------------------------------------------------------------------

fn source(loaded: &LoadedConfig, index: usize) -> &hune_source::MongoSourceConfig {
    &loaded.config.mongo_sources[index]
}

#[test]
fn the_typed_result_holds_every_field_of_the_example_block() {
    use hune_source::{MongoHost, MongoMechanism};
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    let m = source(&loaded, 0);
    assert_eq!((m.id.as_str(), m.label.as_str()), ("events", "Events"));
    assert_eq!(m.uri.hosts, vec![MongoHost { host: "hune-mongo-ro".to_string(), port: 27017 }]);
    assert_eq!((m.uri.user.as_deref(), m.uri.auth_source.as_str()), (Some("hune_ro"), "admin"));
    assert_eq!((m.uri.mechanism, m.uri.tls, m.uri.tls_insecure), (MongoMechanism::Negotiated, true, None));
    assert_eq!(m.uri.hidden(), fx.substitute(URI_HIDDEN));
    assert_eq!(m.tls_ca_pem.as_deref(), Some(CA_A.as_bytes()));
    assert_eq!(m.tls_certificate_key_pem, None);
    assert_eq!(m.databases, ["analytics"]);
    assert_eq!(m.collections, ["node_load", "node_events"]);
    assert_eq!(m.read_preference, hune_core::mongo::ReadPreference::SecondaryPreferred);
    assert_eq!(m.connect_timeout, Duration::from_secs(5));
    assert_eq!(m.max_execution_time, Duration::from_secs(60));
    assert_eq!((m.max_result_rows, m.max_result_bytes, m.max_query_size), (100_000, 33_554_432, 1_048_576));
    assert_eq!((m.max_concurrent, m.queue_wait, m.max_concurrent_per_subject), (16, Duration::from_secs(5), Some(6)));
}

#[test]
fn the_typed_result_of_the_uri_of_the_operator_and_of_a_replica_set() {
    use hune_source::{MongoHost, MongoMechanism};
    let fx = Fx::new();
    let loaded = fx.load(&with_uri(&fx, X509_URI)).unwrap();
    let u = &source(&loaded, 0).uri;
    assert_eq!((u.mechanism, u.user.as_deref(), u.auth_source.as_str()), (MongoMechanism::X509, None, "$external"));
    assert_eq!((u.direct_connection, u.tls_insecure), (true, Some("tlsInsecure")));
    assert_eq!(u.server_selection_timeout, Some(Duration::from_secs(5)));
    let loaded = fx
        .load(&with_uri(&fx, "mongodb://hune_ro@mongo-0:27017,[2001:db8::1]:27018,10.0.0.7/?replicaSet=rs0&tls=true"))
        .unwrap();
    let u = &source(&loaded, 0).uri;
    let host = |h: &str, port: u16| MongoHost { host: h.to_string(), port };
    assert_eq!(u.hosts, vec![host("mongo-0", 27017), host("2001:db8::1", 27018), host("10.0.0.7", 27017)]);
    assert_eq!((u.replica_set.as_deref(), u.direct_connection), (Some("rs0"), false));
    assert_eq!(source(&loaded, 0).max_concurrent_per_subject, None);
}

#[test]
fn each_read_preference_is_typed_and_the_blocks_keep_the_file_order() {
    use hune_core::mongo::ReadPreference as R;
    let fx = Fx::new();
    for (text, expected) in [
        ("primary", R::Primary),
        ("primaryPreferred", R::PrimaryPreferred),
        ("secondary", R::Secondary),
        ("secondaryPreferred", R::SecondaryPreferred),
        ("nearest", R::Nearest),
    ] {
        let loaded = fx.load(&set(&open_file(&fx), "mongodb.read_preference", &quoted(text))).unwrap();
        assert_eq!(source(&loaded, 0).read_preference, expected, "{text}");
    }
    let base = open_file(&fx);
    let second = base.split_once("\nmongodb \"events\" {").unwrap().1;
    let loaded = fx.load(&format!("{base}\nmongodb \"alpha\" {{{second}")).unwrap();
    let ids: Vec<&str> = loaded.config.mongo_sources.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["events", "alpha"]);
    let loaded = check_table_order(&fx, "mongodb");
    let ids: Vec<String> = loaded.config.mongo_sources.iter().map(|m| m.id.to_string()).collect();
    assert_eq!(ids, ["zeta", "alpha"]);
}

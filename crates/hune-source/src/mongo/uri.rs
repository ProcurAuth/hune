// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a MongoDB connection string: its hidden form, its secret parts and its options (8b.4, 13.13, 13.20).
//!
//! The module names no driver crate. The parser of the driver is in `driver.rs`. These functions split the text as the
//! parser of the driver does, so they find the same parts:
//!
//! - the scheme ends at the first `://`;
//! - the options start at the first `?` after the scheme, and their pairs are `key=value` items with `&` between them;
//! - the user information ends at the last `@` before the options;
//! - the password starts at the first `:` of the user information.
//!
//! The functions never fail and never panic: a text that is not a URI has a hidden form too.

/// The text that stands for a secret part of a URI (13.20).
pub const HIDDEN: &str = "<hidden>";

/// The options whose value is a credential (13.13). The driver of this build refuses the first two, and Hune refuses the
/// third one, but a value in the file of one of them is a secret in clear text first.
pub const SECRET_OPTIONS: [&str; 3] = ["tlsCertificateKeyFilePassword", "proxyPassword", "authMechanismProperties"];

/// The reason of the options of the pool.
const POOL: &str = "the pool of the source follows max_concurrent (8b.9)";
/// The reason of the options of the read preference.
const READ_PREFERENCE: &str = "the key read_preference sets the read preference of each command (8b.5)";
/// The reason of the options of a retry.
const RETRY: &str = "a query never gets a retry (8b.5)";
/// The reason of the options of the write concern.
const WRITE_CONCERN: &str = "Hune sends no write, so a write concern has no effect";
/// The reason of an option that the driver keeps and never uses.
const UNUSED: &str = "the driver keeps the value and never uses it";

/// The options of a URI that Hune refuses (8b.4), with the reason of the error. Each one changes a value that Hune sets
/// itself, or the driver never uses it. The driver accepts each name of the list, so a URI that has one of them passes
/// the parser of the driver first.
pub const REFUSED_OPTIONS: [(&str, &str); 18] = [
    ("appName", "Hune sets the name of the application (8b.11)"),
    ("readPreference", READ_PREFERENCE),
    ("readPreferenceTags", READ_PREFERENCE),
    ("maxStalenessSeconds", READ_PREFERENCE),
    ("readConcernLevel", "each command has the read concern local (8b.5)"),
    ("w", WRITE_CONCERN),
    ("wTimeoutMS", WRITE_CONCERN),
    ("journal", WRITE_CONCERN),
    ("retryReads", RETRY),
    ("retryWrites", RETRY),
    ("maxAdaptiveRetries", RETRY),
    ("enableOverloadRetargeting", RETRY),
    ("maxPoolSize", POOL),
    ("minPoolSize", POOL),
    ("maxIdleTimeMS", POOL),
    ("waitQueueTimeoutMS", "the driver keeps the value and never uses it; the key queue_wait bounds the wait (8b.10)"),
    ("uuidRepresentation", UNUSED),
    ("authMechanismProperties", "no login that Hune accepts uses it (8b.4)"),
];

/// The first option of the URI that Hune refuses, with its name as [`REFUSED_OPTIONS`] writes it and the reason.
pub fn refused_option(text: &str) -> Option<(&'static str, &'static str)> {
    options(text).iter().find_map(|o| REFUSED_OPTIONS.iter().find(|(name, _)| is_option(o.key, name)).copied())
}

/// One option of the URI, as the text has it. The key keeps its case, and the value is not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UriOption<'a> {
    /// The name of the option.
    pub key: &'a str,
    /// The value, with its percent signs. `None` for an item with no `=`.
    pub value: Option<&'a str>,
}

/// The parts of a URI text.
struct Parts<'a> {
    /// The scheme and `://`.
    scheme: &'a str,
    /// The user information before the last `@`, without the `@`.
    user_info: Option<&'a str>,
    /// The hosts and the path of the database, between the user information and the options.
    hosts: &'a str,
    /// The options after the first `?`, without the `?`.
    options: Option<&'a str>,
}

fn split(text: &str) -> Option<Parts<'_>> {
    let at = text.find("://")?;
    let (scheme, after) = text.split_at(at + 3);
    let (before_options, options) = match after.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (after, None),
    };
    let (user_info, hosts) = match before_options.rsplit_once('@') {
        Some((a, b)) => (Some(a), b),
        None => (None, before_options),
    };
    Some(Parts { scheme, user_info, hosts, options })
}

/// The options of a URI, in the order of the text. A text that is not a URI has none.
pub fn options(text: &str) -> Vec<UriOption<'_>> {
    let Some(Parts { options: Some(options), .. }) = split(text) else { return Vec::new() };
    if options.is_empty() {
        return Vec::new();
    }
    options
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => UriOption { key, value: Some(value) },
            None => UriOption { key: pair, value: None },
        })
        .collect()
}

/// True when `key` names the option `name`. The driver reads an option name with no regard to case (8b.4).
pub fn is_option(key: &str, name: &str) -> bool {
    key.eq_ignore_ascii_case(name)
}

fn is_secret_option(key: &str) -> bool {
    SECRET_OPTIONS.iter().any(|name| is_option(key, name))
}

/// The user name of the user information, as the text has it (with its percent signs). `None` when the URI has no
/// user information or an empty user name.
pub fn raw_user(text: &str) -> Option<&str> {
    let user_info = split(text)?.user_info?;
    let user = user_info.split_once(':').map_or(user_info, |(user, _)| user);
    (!user.is_empty()).then_some(user)
}

/// The secret part of a URI, when it has one: a password in the user information, or an option of [`SECRET_OPTIONS`].
/// The result names the part and never holds its value (13.13).
pub fn secret_part(text: &str) -> Option<String> {
    let Some(parts) = split(text) else {
        // A text with no scheme can still hold a password: the driver refuses it, and its hidden form is HIDDEN.
        return text.contains('@').then(|| "a user information in a text with no scheme".to_owned());
    };
    if parts.user_info.is_some_and(|info| info.contains(':')) {
        return Some("a password in the user information".to_owned());
    }
    options(text)
        .iter()
        .find(|o| is_secret_option(o.key))
        .map(|o| format!("the option `{}`", SECRET_OPTIONS.iter().find(|n| is_option(o.key, n)).unwrap_or(&o.key)))
}

/// The hidden form of a URI (13.20): the password of the user information and the value of each option of
/// [`SECRET_OPTIONS`] become [`HIDDEN`]. A text with no `://` becomes [`HIDDEN`] in full. The rest of the text stays.
pub fn hide_secrets(text: &str) -> String {
    let Some(parts) = split(text) else { return HIDDEN.to_owned() };
    let mut out = String::with_capacity(text.len());
    out.push_str(parts.scheme);
    if let Some(info) = parts.user_info {
        match info.split_once(':') {
            Some((user, _)) => {
                out.push_str(user);
                out.push(':');
                out.push_str(HIDDEN);
            }
            None => out.push_str(info),
        }
        out.push('@');
    }
    out.push_str(parts.hosts);
    if let Some(options) = parts.options {
        out.push('?');
        let items: Vec<String> = options
            .split('&')
            .map(|pair| match pair.split_once('=') {
                Some((key, _)) if is_secret_option(key) => format!("{key}={HIDDEN}"),
                _ => pair.to_owned(),
            })
            .collect();
        out.push_str(&items.join("&"));
    }
    out
}

/// Replaces each secret value of `text` in `message` with [`HIDDEN`]: the password and the values of the secret options,
/// as the text has them and percent-decoded. A message of the driver can quote a value, and this function makes sure that
/// it never quotes a secret.
pub fn scrub(message: &str, text: &str) -> String {
    let mut secrets: Vec<String> = Vec::new();
    if let Some(parts) = split(text) {
        if let Some((_, password)) = parts.user_info.and_then(|info| info.split_once(':')) {
            secrets.push(password.to_owned());
            secrets.push(percent_decode(password));
        }
        for option in options(text) {
            if let (true, Some(value)) = (is_secret_option(option.key), option.value) {
                secrets.push(value.to_owned());
                secrets.push(percent_decode(value));
            }
        }
    } else {
        secrets.push(text.to_owned());
    }
    secrets.retain(|s| !s.is_empty());
    // The longest value first, so a value that holds another one goes in full.
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = message.to_owned();
    for secret in secrets {
        out = out.replace(&secret, HIDDEN);
    }
    out
}

/// Decodes the `%XX` sequences of a text, as the driver does. A sequence that is not valid stays as it is, and the
/// bytes that are not UTF-8 become U+FFFD.
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex(h), hex(l))
        {
            // Two hex digits give a value below 256.
            out.push(u8::try_from(h * 16 + l).unwrap_or(b'?'));
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPERATOR: &str = "mongodb://db-1.example:27017/analytics?authMechanism=MONGODB-X509&authSource=%24external&tls=true&tlsCAFile=/run/ca.pem&tlsCertificateKeyFile=/run/client.pem&tlsInsecure=true&directConnection=true&serverSelectionTimeoutMS=5000";

    #[test]
    fn a_password_is_hidden_and_the_rest_stays() {
        let text = "mongodb://hune_ro:s3cr%40t@a.example:27017,b.example:27018/?authSource=admin&tls=true";
        assert_eq!(
            hide_secrets(text),
            "mongodb://hune_ro:<hidden>@a.example:27017,b.example:27018/?authSource=admin&tls=true"
        );
        assert_eq!(secret_part(text).as_deref(), Some("a password in the user information"));
        assert_eq!(raw_user(text), Some("hune_ro"));
    }

    #[test]
    fn the_last_at_sign_ends_the_user_information() {
        // The driver splits at the last `@` before the options: a password can hold an `@` in clear.
        let text = "mongodb://u:p@ss@word@h/?tls=true";
        assert_eq!(hide_secrets(text), "mongodb://u:<hidden>@h/?tls=true");
        assert!(!hide_secrets(text).contains("ss"));
        // An `@` in the options is not the end of the user information.
        let text = "mongodb://h/?appName=a@b";
        assert_eq!(hide_secrets(text), text);
        assert_eq!(secret_part(text), None);
    }

    #[test]
    fn an_empty_password_is_a_password() {
        assert_eq!(secret_part("mongodb://u:@h/").as_deref(), Some("a password in the user information"));
        assert_eq!(hide_secrets("mongodb://u:@h/"), "mongodb://u:<hidden>@h/");
    }

    #[test]
    fn a_user_with_no_password_is_not_a_secret() {
        let text = "mongodb://CN%3Dhune@h:27017/?authMechanism=MONGODB-X509";
        assert_eq!(secret_part(text), None);
        assert_eq!(hide_secrets(text), text);
        assert_eq!(raw_user(text), Some("CN%3Dhune"));
    }

    #[test]
    fn the_secret_options_are_hidden_with_no_regard_to_case() {
        let text = "mongodb://h/?TLSCERTIFICATEKEYFILEPASSWORD=pw1&proxyPassword=pw2&authMechanismProperties=AWS_SESSION_TOKEN:tok&tls=true";
        let hidden = hide_secrets(text);
        assert_eq!(
            hidden,
            "mongodb://h/?TLSCERTIFICATEKEYFILEPASSWORD=<hidden>&proxyPassword=<hidden>&authMechanismProperties=<hidden>&tls=true"
        );
        for secret in ["pw1", "pw2", "tok"] {
            assert!(!hidden.contains(secret), "{secret}");
        }
        assert_eq!(secret_part(text).as_deref(), Some("the option `tlsCertificateKeyFilePassword`"));
        assert_eq!(secret_part("mongodb://h/?proxypassword=x").as_deref(), Some("the option `proxyPassword`"));
    }

    #[test]
    fn a_text_with_no_scheme_is_hidden_in_full() {
        assert_eq!(hide_secrets("hune:pw@host"), HIDDEN);
        assert_eq!(hide_secrets(""), HIDDEN);
        assert!(secret_part("hune:pw@host").is_some());
        assert_eq!(secret_part("host:27017"), None);
    }

    #[test]
    fn the_uri_of_the_operator_has_no_secret() {
        assert_eq!(secret_part(OPERATOR), None);
        assert_eq!(hide_secrets(OPERATOR), OPERATOR);
        let keys: Vec<&str> = options(OPERATOR).iter().map(|o| o.key).collect();
        assert_eq!(
            keys,
            [
                "authMechanism",
                "authSource",
                "tls",
                "tlsCAFile",
                "tlsCertificateKeyFile",
                "tlsInsecure",
                "directConnection",
                "serverSelectionTimeoutMS"
            ]
        );
        assert_eq!(options(OPERATOR)[1].value, Some("%24external"));
        assert!(is_option("TLSINSECURE", "tlsInsecure"));
    }

    #[test]
    fn options_without_a_value_and_empty_options() {
        assert_eq!(options("mongodb://h/?"), vec![]);
        assert_eq!(options("mongodb://h/"), vec![]);
        assert_eq!(options("mongodb://h/?tls"), vec![UriOption { key: "tls", value: None }]);
        assert_eq!(hide_secrets("mongodb://h/?proxyPassword"), "mongodb://h/?proxyPassword");
    }

    #[test]
    fn scrub_removes_each_form_of_a_secret_from_a_message() {
        let text = "mongodb://u:p%2Fw@h/?proxyPassword=zz%21";
        let message = "bad password p/w, bad value p%2Fw, proxy zz! and zz%21";
        let clean = scrub(message, text);
        assert_eq!(clean, "bad password <hidden>, bad value <hidden>, proxy <hidden> and <hidden>");
        assert_eq!(scrub("no secret here", "mongodb://h/"), "no secret here");
        assert_eq!(scrub("x hune:pw@h y", "hune:pw@h"), "x <hidden> y");
    }

    #[test]
    fn each_refused_option_is_found_with_no_regard_to_case() {
        for (name, reason) in REFUSED_OPTIONS {
            let text = format!("mongodb://h/?tls=true&{}=1", name.to_ascii_uppercase());
            assert_eq!(refused_option(&text), Some((name, reason)), "{name}");
        }
        assert_eq!(refused_option(OPERATOR), None);
        assert_eq!(refused_option("mongodb://h/?appname=x&readPreference=primary").map(|r| r.0), Some("appName"));
        // A name that only starts like a refused one is not refused here: the driver refuses an unknown name.
        assert_eq!(refused_option("mongodb://h/?wx=1&journalx=1"), None);
    }

    #[test]
    fn percent_decoding_follows_the_driver() {
        assert_eq!(percent_decode("%24external"), "$external");
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("%zz%41"), "%zzA");
        assert_eq!(percent_decode("%"), "%");
    }

    #[test]
    fn no_text_makes_a_function_panic() {
        for text in ["://", "mongodb://", "mongodb://@", "mongodb://:@?&=&", "a://b@c?d=%", "mongodb://h/?=x&y="] {
            let _ = (hide_secrets(text), secret_part(text), options(text), raw_user(text), scrub(text, text));
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! Check the private key of a ClickHouse client certificate (13.13) and its match with the certificate (C48).
//!
//! The key is a secret. No message of this module holds a byte of the key: a message names a PEM label, a type, a
//! count or a line number only.

use std::sync::Arc;

use rustls::sign::{CertifiedKey, SigningKey};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

const BEGIN: &str = "-----BEGIN PRIVATE KEY-----";
const END: &str = "-----END PRIVATE KEY-----";

/// The rule of the form of the key (13.13).
const FORM_RULE: &str = "expected one PEM block \"PRIVATE KEY\" (PKCS #8)";

/// The rule of the type of the key (13.13): the types that the provider `ring` of `rustls` signs with.
const TYPE_RULE: &str = "expected an ECDSA P-256 or P-384 key, an Ed25519 key or an RSA key of 2048 to 4096 bits";

/// The label of a PEM boundary line, when it is a short label of capital letters and spaces. Another text gives
/// `None`, so a message never quotes a line that could be a part of the key.
fn label_of(line: &str) -> Option<&str> {
    let label = line.strip_prefix("-----BEGIN ")?.strip_suffix("-----")?;
    (!label.is_empty() && label.len() <= 40 && label.bytes().all(|b| b.is_ascii_uppercase() || b == b' '))
        .then_some(label)
}

/// Check the structure of the PEM text: exactly one block `PRIVATE KEY`, and no other text.
fn scan(text: &str) -> Result<(), String> {
    let mut blocks = 0usize;
    let mut inside = false;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if inside {
            if line == END {
                inside = false;
            } else if line.starts_with("-----") {
                return Err(format!(
                    "{FORM_RULE}, found a PEM boundary that is not {END} at line {number} (value hidden)"
                ));
            }
        } else if line == BEGIN {
            inside = true;
            blocks += 1;
        } else if line.starts_with("-----BEGIN ") {
            return Err(match label_of(line) {
                Some(label) => {
                    format!("{FORM_RULE}, found the block {} (value hidden)", hclconf::value::json_string(label))
                }
                None => format!("{FORM_RULE}, found another PEM block at line {number} (value hidden)"),
            });
        } else if !line.is_empty() {
            return Err(format!("{FORM_RULE}, found text outside the PEM block at line {number} (value hidden)"));
        }
    }
    if inside {
        return Err(format!("{FORM_RULE}, found a PEM block with no end (value hidden)"));
    }
    match blocks {
        0 => Err(format!("{FORM_RULE}, found no PEM block (value hidden)")),
        1 => Ok(()),
        n => Err(format!("{FORM_RULE}, found {n} PEM blocks (value hidden)")),
    }
}

/// Check the effective value of `clickhouse "<id>".client_key` (13.13): one PEM block `PRIVATE KEY` (PKCS #8) of a
/// type that the provider signs with. Give the signing key, or the message of the error.
pub fn check_client_key(text: &str) -> Result<Arc<dyn SigningKey>, String> {
    scan(text)?;
    // The error of the PEM decoder can quote a line of the key, so the message never shows it.
    let der = PrivatePkcs8KeyDer::from_pem_slice(text.as_bytes())
        .map_err(|_| format!("{FORM_RULE}, found a block that is not valid base64 (value hidden)"))?;
    rustls::crypto::ring::sign::any_supported_type(&PrivateKeyDer::Pkcs8(der))
        .map_err(|_| format!("{TYPE_RULE}, found another key (value hidden)"))
}

/// Why a key does not match its certificate (C48).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyMismatch {
    /// The public key of the key differs from the public key of the first certificate.
    OtherKey,
    /// Hune cannot compare the two keys. The text gives the reason. It holds no byte of the key.
    NoCompare(&'static str),
}

/// C48: the key is the private key of the first certificate of the PEM bytes of `client_cert_file`. The comparison
/// uses the public key of each one (SubjectPublicKeyInfo).
pub fn key_matches_certificate(cert_pem: &[u8], key: Arc<dyn SigningKey>) -> Result<(), KeyMismatch> {
    let first = CertificateDer::pem_slice_iter(cert_pem)
        .next()
        .and_then(Result::ok)
        .ok_or(KeyMismatch::NoCompare("the certificate file holds no certificate"))?;
    match CertifiedKey::new(vec![first], key).keys_match() {
        Ok(()) => Ok(()),
        Err(rustls::Error::InconsistentKeys(rustls::InconsistentKeys::KeyMismatch)) => Err(KeyMismatch::OtherKey),
        Err(rustls::Error::InconsistentKeys(_)) => {
            Err(KeyMismatch::NoCompare("the type of the key gives no public key to compare"))
        }
        Err(_) => Err(KeyMismatch::NoCompare("the first certificate is not a valid end-entity certificate")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CERT: &str = include_str!("../../../../tests/fixtures/config/client.pem");
    const KEY: &str = include_str!("../../../../tests/fixtures/config/client.key");
    const OTHER_KEY: &str = include_str!("../../../../tests/fixtures/config/client-other.key");
    const SEC1_KEY: &str = include_str!("../../../../tests/fixtures/config/client-sec1.key");
    const P521_KEY: &str = include_str!("../../../../tests/fixtures/config/client-p521.key");
    const RSA_CERT: &str = include_str!("../../../../tests/fixtures/config/client-rsa.pem");
    const RSA_KEY: &str = include_str!("../../../../tests/fixtures/config/client-rsa.key");

    /// The base64 lines of a key: no message may hold one of them.
    fn body_lines(key: &str) -> Vec<&str> {
        key.lines().filter(|l| !l.starts_with("-----") && l.len() > 8).collect()
    }

    fn assert_hidden(message: &str, key: &str) {
        assert!(message.ends_with("(value hidden)"), "{message}");
        for line in body_lines(key) {
            assert!(!message.contains(line), "{message}");
        }
    }

    #[test]
    fn an_ecdsa_key_and_an_rsa_key_in_pkcs8_pass_and_match_their_certificate() {
        let key = check_client_key(KEY.trim_end()).unwrap();
        key_matches_certificate(CERT.as_bytes(), key).unwrap();
        let key = check_client_key(RSA_KEY.trim_end()).unwrap();
        key_matches_certificate(RSA_CERT.as_bytes(), key).unwrap();
    }

    #[test]
    fn the_key_of_another_certificate_does_not_match() {
        let key = check_client_key(OTHER_KEY.trim_end()).unwrap();
        assert_eq!(key_matches_certificate(CERT.as_bytes(), key).unwrap_err(), KeyMismatch::OtherKey);
        let key = check_client_key(RSA_KEY.trim_end()).unwrap();
        assert_eq!(key_matches_certificate(CERT.as_bytes(), key).unwrap_err(), KeyMismatch::OtherKey);
        let key = check_client_key(KEY.trim_end()).unwrap();
        assert_eq!(
            key_matches_certificate(b"", key).unwrap_err(),
            KeyMismatch::NoCompare("the certificate file holds no certificate")
        );
    }

    #[test]
    fn a_key_in_another_form_gives_its_label_and_never_its_bytes() {
        let e = check_client_key(SEC1_KEY.trim_end()).unwrap_err();
        assert_eq!(
            e,
            "expected one PEM block \"PRIVATE KEY\" (PKCS #8), found the block \"EC PRIVATE KEY\" (value hidden)"
        );
        assert_hidden(&e, SEC1_KEY);
        for label in ["RSA PRIVATE KEY", "ENCRYPTED PRIVATE KEY", "CERTIFICATE"] {
            let text = KEY
                .replace("BEGIN PRIVATE KEY", &format!("BEGIN {label}"))
                .replace("END PRIVATE KEY", &format!("END {label}"));
            let e = check_client_key(&text).unwrap_err();
            assert!(e.contains(&format!("found the block \"{label}\"")), "{e}");
            assert_hidden(&e, KEY);
        }
    }

    #[test]
    fn a_key_of_another_type_is_refused() {
        let e = check_client_key(P521_KEY.trim_end()).unwrap_err();
        assert_eq!(
            e,
            "expected an ECDSA P-256 or P-384 key, an Ed25519 key or an RSA key of 2048 to 4096 bits, found another key (value hidden)"
        );
        assert_hidden(&e, P521_KEY);
    }

    #[test]
    fn the_structure_of_the_text_is_closed() {
        let cases = [
            (String::new(), "found no PEM block"),
            ("note\n".to_string() + KEY, "found text outside the PEM block at line 1"),
            (KEY.to_string() + "trailer", "found text outside the PEM block"),
            (KEY.to_string() + KEY, "found 2 PEM blocks"),
            (KEY.replace(END, ""), "found a PEM block with no end"),
            (KEY.replace(END, "-----END EC PRIVATE KEY-----"), "a PEM boundary that is not"),
            (KEY.replace("BEGIN PRIVATE KEY", "BEGIN private key"), "found another PEM block at line 1"),
        ];
        for (text, want) in cases {
            let e = check_client_key(&text).unwrap_err();
            assert!(e.contains(want), "{want}: {e}");
            assert_hidden(&e, KEY);
        }
        // A body that is not base64 never shows in the message.
        let bad = format!("{BEGIN}\nnot*base64*text*here\n{END}");
        let e = check_client_key(&bad).unwrap_err();
        assert!(e.contains("not valid base64") && !e.contains("not*base64"), "{e}");
        // A body that is base64 but not a key.
        let bad = format!("{BEGIN}\nAAAA\n{END}");
        assert!(check_client_key(&bad).unwrap_err().starts_with("expected an ECDSA"));
    }
}

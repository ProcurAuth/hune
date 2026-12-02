// SPDX-License-Identifier: MIT OR Apache-2.0
//! Check a CA file (13.13). It is a regular file of 1 MiB at most. It has 1 to 64 PEM blocks
//! `CERTIFICATE` and no other text outside the blocks. Each block is an X.509 certificate.
//!
//! Check the file of the option `tlsCertificateKeyFile` of a MongoDB URI (13.13) too: the certificates and one private
//! key with no password, which `rustls` accepts as a client identity.

use std::path::Path;

use hclconf::fsio::{ReadError, read_regular_file};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};

/// The largest CA file (13.25).
pub const MAX_CA_BYTES: u64 = 1_048_576;
/// The most certificates in a CA file (13.25).
pub const MAX_CA_CERTIFICATES: usize = 64;

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// Check the structure of the PEM text: the blocks and the text outside them. Give the
/// number of blocks.
fn scan_blocks(text: &str) -> Result<usize, String> {
    let mut blocks = 0;
    let mut inside = false;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if inside {
            if line == END {
                inside = false;
            } else if line.starts_with("-----") {
                return Err(format!("a PEM boundary that is not {END} at line {number}"));
            }
        } else if line == BEGIN {
            inside = true;
            blocks += 1;
        } else if line.starts_with("-----BEGIN ") {
            return Err(format!("a PEM block that is not CERTIFICATE at line {number}"));
        } else if !line.is_empty() {
            return Err(format!("text outside the PEM blocks at line {number}"));
        }
    }
    if inside {
        return Err("a PEM block with no end".to_string());
    }
    Ok(blocks)
}

/// Check PEM bytes and give the certificates. The error is the detail for the message.
pub fn check_ca_pem(bytes: &[u8]) -> Result<Vec<CertificateDer<'static>>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the content is not UTF-8".to_string())?;
    let blocks = scan_blocks(text)?;
    if blocks == 0 {
        return Err(format!("no PEM block CERTIFICATE; expected 1 to {MAX_CA_CERTIFICATES}"));
    }
    if blocks > MAX_CA_CERTIFICATES {
        return Err(format!("{blocks} certificates; the maximum is {MAX_CA_CERTIFICATES}"));
    }
    let mut certificates = Vec::new();
    for (index, item) in CertificateDer::pem_slice_iter(bytes).enumerate() {
        let der = item.map_err(|e| format!("block {} is not valid PEM: {e}", index + 1))?;
        certificates.push(der);
    }
    if certificates.len() != blocks {
        return Err(format!("{blocks} PEM blocks but {} certificates", certificates.len()));
    }
    let mut store = rustls::RootCertStore::empty();
    for (index, der) in certificates.iter().enumerate() {
        store.add(der.clone()).map_err(|_| format!("block {} is not an X.509 certificate", index + 1))?;
    }
    Ok(certificates)
}

/// Read a CA file and check it. Give the bytes of the file, or the text of the error
/// without its key path, in the form `cannot read the file <path>: <reason>` or
/// `the CA file <path> is not valid: <detail>`.
pub fn read_ca_file(path: &str) -> Result<Vec<u8>, String> {
    read_certificate_file(path, "CA file")
}

/// Read the file of `clickhouse "<id>".client_cert_file` (13.13). It has the checks of a CA file: the first block is
/// the client certificate, and the other blocks are its chain. The error has the form of [`read_ca_file`] with the
/// words `the certificate file`.
pub fn read_client_cert_file(path: &str) -> Result<Vec<u8>, String> {
    read_certificate_file(path, "certificate file")
}

fn read_certificate_file(path: &str, what: &str) -> Result<Vec<u8>, String> {
    let bytes = match read_regular_file(Path::new(path), MAX_CA_BYTES) {
        Ok(b) => b,
        Err(ReadError::TooLarge(_)) => {
            return Err(format!("cannot read the file {path}: the file has more than {MAX_CA_BYTES} bytes"));
        }
        Err(e) => return Err(format!("cannot read the file {path}: {e}")),
    };
    match check_ca_pem(&bytes) {
        Ok(_) => Ok(bytes),
        Err(detail) => Err(format!("the {what} {path} is not valid: {detail}")),
    }
}

/// The labels of a private key with no password that the key file of a client can hold (13.13).
const KEY_LABELS: [&str; 3] = ["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"];

/// Check the structure of the PEM text of a key file: the blocks of certificates and of one key, and no text outside
/// them. Give the number of certificate blocks and of key blocks.
fn scan_key_blocks(text: &str) -> Result<(usize, usize), String> {
    let (mut certificates, mut keys) = (0, 0);
    let mut inside: Option<String> = None;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if let Some(label) = &inside {
            if line == format!("-----END {label}-----") {
                inside = None;
            } else if line.starts_with("-----") {
                return Err(format!("a PEM boundary that is not the end of {label} at line {number}"));
            }
            continue;
        }
        if let Some(label) = line.strip_prefix("-----BEGIN ").and_then(|l| l.strip_suffix("-----")) {
            if label == "CERTIFICATE" {
                certificates += 1;
            } else if KEY_LABELS.contains(&label) {
                keys += 1;
            } else {
                return Err(format!(
                    "a PEM block that is not a certificate or a private key with no password at line {number}"
                ));
            }
            inside = Some(label.to_owned());
        } else if !line.is_empty() {
            return Err(format!("text outside the PEM blocks at line {number}"));
        }
    }
    if inside.is_some() {
        return Err("a PEM block with no end".to_owned());
    }
    Ok((certificates, keys))
}

/// Check the PEM bytes of the key file of a client (13.13). The detail of an error holds no byte of the key.
pub fn check_key_pem(bytes: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the content is not UTF-8".to_owned())?;
    let (blocks, keys) = scan_key_blocks(text)?;
    if blocks == 0 || blocks > MAX_CA_CERTIFICATES {
        return Err(format!("{blocks} certificates; expected 1 to {MAX_CA_CERTIFICATES}"));
    }
    if keys != 1 {
        return Err(format!("{keys} private keys; expected exactly 1"));
    }
    let mut certificates = Vec::new();
    for (index, item) in CertificateDer::pem_slice_iter(bytes).enumerate() {
        certificates.push(item.map_err(|_| format!("certificate {} is not valid PEM", index + 1))?);
    }
    let mut store = rustls::RootCertStore::empty();
    for (index, der) in certificates.iter().enumerate() {
        store.add(der.clone()).map_err(|_| format!("certificate {} is not an X.509 certificate", index + 1))?;
    }
    let key = PrivateKeyDer::from_pem_slice(bytes).map_err(|_| "the private key is not valid PEM".to_owned())?;
    // The same call as the driver: `rustls` accepts the chain and the key as one client identity.
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("the TLS provider has no protocol version: {e}"))?
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_client_auth_cert(certificates, key)
        .map_err(|e| format!("rustls refuses the certificate and the key as a client identity: {e}"))?;
    Ok(())
}

/// Read the key file of a client and check it. Give the bytes of the file, or the text of the error without its key
/// path, in the form `cannot read the file <path>: <reason>` or `the key file <path> is not valid: <detail>`.
pub fn read_key_file(path: &str) -> Result<Vec<u8>, String> {
    let bytes = match read_regular_file(Path::new(path), MAX_CA_BYTES) {
        Ok(b) => b,
        Err(ReadError::TooLarge(_)) => {
            return Err(format!("cannot read the file {path}: the file has more than {MAX_CA_BYTES} bytes"));
        }
        Err(e) => return Err(format!("cannot read the file {path}: {e}")),
    };
    match check_key_pem(&bytes) {
        Ok(()) => Ok(bytes),
        Err(detail) => Err(format!("the key file {path} is not valid: {detail}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway self-signed certificate, made with `openssl req -x509` for these tests.
    const CERT: &str = include_str!("../../../../tests/fixtures/config/ca-a.pem");
    const CERT_B: &str = include_str!("../../../../tests/fixtures/config/ca-b.pem");

    #[test]
    fn one_certificate_passes() {
        assert_eq!(check_ca_pem(CERT.as_bytes()).unwrap().len(), 1);
    }

    #[test]
    fn two_certificates_and_empty_lines_pass() {
        let text = format!("\n{CERT}\n\n{CERT_B}\n");
        assert_eq!(check_ca_pem(text.as_bytes()).unwrap().len(), 2);
    }

    #[test]
    fn sixty_four_pass_and_sixty_five_fail() {
        let text = CERT.repeat(64);
        assert_eq!(check_ca_pem(text.as_bytes()).unwrap().len(), 64);
        let text = CERT.repeat(65);
        assert_eq!(check_ca_pem(text.as_bytes()).unwrap_err(), "65 certificates; the maximum is 64");
    }

    #[test]
    fn no_block_fails() {
        assert!(check_ca_pem(b"").unwrap_err().starts_with("no PEM block CERTIFICATE"));
        assert!(check_ca_pem(b"\n\n").unwrap_err().starts_with("no PEM block CERTIFICATE"));
    }

    #[test]
    fn text_outside_the_blocks_fails() {
        let text = format!("note\n{CERT}");
        assert_eq!(check_ca_pem(text.as_bytes()).unwrap_err(), "text outside the PEM blocks at line 1");
        let text = format!("{CERT}trailer\n");
        assert!(check_ca_pem(text.as_bytes()).unwrap_err().starts_with("text outside the PEM blocks"));
    }

    #[test]
    fn other_block_types_fail() {
        let key = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
        assert_eq!(check_ca_pem(key.as_bytes()).unwrap_err(), "a PEM block that is not CERTIFICATE at line 1");
        let text = format!("{CERT}{key}");
        assert!(check_ca_pem(text.as_bytes()).is_err());
    }

    #[test]
    fn a_block_with_no_end_fails() {
        let text = CERT.replace(END, "");
        assert!(check_ca_pem(text.as_bytes()).is_err());
    }

    #[test]
    fn bad_certificate_content_fails() {
        let text = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
        assert_eq!(check_ca_pem(text.as_bytes()).unwrap_err(), "block 1 is not an X.509 certificate");
        let text = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
        assert!(check_ca_pem(text.as_bytes()).unwrap_err().contains("not valid PEM"));
    }

    #[test]
    fn not_utf8_fails() {
        assert_eq!(check_ca_pem(&[0xff, 0xfe]).unwrap_err(), "the content is not UTF-8");
    }

    /// A client certificate and its key (PKCS #8, P-256), made with `openssl req -x509` for these tests.
    const CLIENT: &str = include_str!("../../../../tests/fixtures/config/client-cert-key.pem");
    /// Another key, which does not match the certificate of `CLIENT`.
    const OTHER_KEY: &str = include_str!("../../../../tests/fixtures/config/client-other-key.pem");
    /// The key of `CLIENT` with a password (`ENCRYPTED PRIVATE KEY`).
    const ENCRYPTED_KEY: &str = include_str!("../../../../tests/fixtures/config/client-encrypted-key.pem");

    #[test]
    fn a_certificate_with_its_key_is_a_client_identity() {
        check_key_pem(CLIENT.as_bytes()).unwrap();
        // The key can come first, and empty lines are permitted.
        let (cert, key) = CLIENT.split_at(CLIENT.find("-----BEGIN PRIVATE KEY-----").unwrap());
        check_key_pem(format!("{key}\n\n{cert}").as_bytes()).unwrap();
        // A chain: the certificate and a CA certificate.
        check_key_pem(format!("{cert}{CERT}{key}").as_bytes()).unwrap();
    }

    #[test]
    fn a_key_file_needs_one_key_and_a_certificate() {
        let (cert, key) = CLIENT.split_at(CLIENT.find("-----BEGIN PRIVATE KEY-----").unwrap());
        assert_eq!(check_key_pem(cert.as_bytes()).unwrap_err(), "0 private keys; expected exactly 1");
        assert_eq!(check_key_pem(key.as_bytes()).unwrap_err(), "0 certificates; expected 1 to 64");
        assert_eq!(
            check_key_pem(format!("{CLIENT}{OTHER_KEY}").as_bytes()).unwrap_err(),
            "2 private keys; expected exactly 1"
        );
        assert_eq!(check_key_pem(b"").unwrap_err(), "0 certificates; expected 1 to 64");
    }

    #[test]
    fn a_key_with_a_password_or_another_block_is_refused() {
        let (cert, _) = CLIENT.split_at(CLIENT.find("-----BEGIN PRIVATE KEY-----").unwrap());
        let e = check_key_pem(format!("{cert}{ENCRYPTED_KEY}").as_bytes()).unwrap_err();
        assert!(
            e.starts_with("a PEM block that is not a certificate or a private key with no password at line "),
            "{e}"
        );
        let e = check_key_pem(format!("note\n{CLIENT}").as_bytes()).unwrap_err();
        assert_eq!(e, "text outside the PEM blocks at line 1");
        let e = check_key_pem(CLIENT.replace("-----END PRIVATE KEY-----", "").as_bytes()).unwrap_err();
        assert_eq!(e, "a PEM block with no end");
    }

    #[test]
    fn a_key_that_does_not_match_the_certificate_is_refused() {
        let (cert, _) = CLIENT.split_at(CLIENT.find("-----BEGIN PRIVATE KEY-----").unwrap());
        let e = check_key_pem(format!("{cert}{OTHER_KEY}").as_bytes()).unwrap_err();
        assert!(e.starts_with("rustls refuses the certificate and the key as a client identity"), "{e}");
        // A bad body gives an error that holds no byte of the file.
        let bad = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n-----BEGIN PRIVATE KEY-----\nSECRETBYTES\n-----END PRIVATE KEY-----\n";
        let e = check_key_pem(bad.as_bytes()).unwrap_err();
        assert!(!e.contains("SECRETBYTES"), "{e}");
    }

    #[test]
    fn read_key_file_cases() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("client.pem");
        crate::config::test_support::write_file(&good, CLIENT).unwrap();
        assert_eq!(read_key_file(&good.display().to_string()).unwrap(), CLIENT.as_bytes());
        let e = read_key_file(&dir.path().join("none").display().to_string()).unwrap_err();
        assert!(e.starts_with("cannot read the file ") && e.ends_with("No such file or directory"), "{e}");
        let bad = dir.path().join("bad.pem");
        crate::config::test_support::write_file(&bad, CERT).unwrap();
        let e = read_key_file(&bad.display().to_string()).unwrap_err();
        assert!(e.contains("is not valid: 0 private keys"), "{e}");
    }

    #[test]
    fn read_ca_file_cases() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("ca.pem");
        crate::config::test_support::write_file(&good, CERT).unwrap();
        let path = good.display().to_string();
        assert_eq!(read_ca_file(&path).unwrap(), CERT.as_bytes());

        let e = read_ca_file(&dir.path().join("none").display().to_string()).unwrap_err();
        assert!(e.starts_with("cannot read the file ") && e.ends_with("No such file or directory"), "{e}");

        let big = dir.path().join("big.pem");
        crate::config::test_support::write_file(&big, vec![b' '; 1_048_577]).unwrap();
        let e = read_ca_file(&big.display().to_string()).unwrap_err();
        assert!(e.ends_with("the file has more than 1048576 bytes"), "{e}");

        let empty = dir.path().join("empty.pem");
        crate::config::test_support::write_file(&empty, "").unwrap();
        let e = read_ca_file(&empty.display().to_string()).unwrap_err();
        assert!(e.contains("is not valid: no PEM block CERTIFICATE"), "{e}");

        let link = dir.path().join("link.pem");
        std::os::unix::fs::symlink(&good, &link).unwrap();
        let e = read_ca_file(&link.display().to_string()).unwrap_err();
        assert!(e.ends_with("the path is a symbolic link"), "{e}");

        let e = read_ca_file(&dir.path().display().to_string()).unwrap_err();
        assert!(e.ends_with("the path is not a regular file"), "{e}");
    }
}

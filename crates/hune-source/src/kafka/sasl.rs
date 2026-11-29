// SPDX-License-Identifier: MIT OR Apache-2.0
//! The login messages of the Kafka source (8c.4): PLAIN, SCRAM-SHA-256 and SCRAM-SHA-512.
//!
//! PLAIN follows RFC 4616 with an empty authorization identity. SCRAM follows RFC 5802 and RFC 7677,
//! with the GS2 header `n,,` and no channel binding. The client nonce has 24 random bytes. The client
//! checks the server signature of the last message, so a broker that does not know the password fails
//! the login. The count of iterations of the server is bounded: 4,096 to 65,536. Kafka and Redpanda use
//! 4,096 by default. Another count stops the login.
//!
//! Kafka applies no SASLprep to the password. This code does the same: it uses the bytes of the
//! password. The functions do no I/O. [`ScramClient::client_final`] is heavy for a large count of
//! iterations: the caller runs it on a worker thread for heavy work.

use std::fmt;

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256, Sha512};

/// The lowest count of iterations that the client accepts.
pub const MIN_ITERATIONS: u32 = 4096;

/// The highest count of iterations that the client accepts.
pub const MAX_ITERATIONS: u32 = 65_536;

/// The number of random bytes of the client nonce.
pub const NONCE_BYTES: usize = 24;

/// The fault of a login message. The text is fixed and holds no secret and no text of the broker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaslError {
    /// The system gave no random bytes.
    Random,
    /// A message of the server breaks RFC 5802. The text names the part.
    Protocol(&'static str),
    /// The count of iterations is outside 4,096 to 65,536.
    Iterations,
    /// The server sent the attribute `e=`: it refused the login.
    Refused,
    /// The server signature does not match: the server does not know the password.
    BadServerSignature,
}

impl fmt::Display for SaslError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaslError::Random => f.write_str("no random bytes for the nonce"),
            SaslError::Protocol(what) => write!(f, "a SCRAM message is not valid: {what}"),
            SaslError::Iterations => f.write_str("the SCRAM iteration count is outside the accepted range"),
            SaslError::Refused => f.write_str("the server refused the SCRAM login"),
            SaslError::BadServerSignature => f.write_str("the SCRAM server signature does not match"),
        }
    }
}

impl std::error::Error for SaslError {}

/// The initial message of PLAIN: the empty authorization identity, the user and the password,
/// separated by a NUL byte (RFC 4616).
pub fn plain_message(user: &str, password: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(user.len() + password.len() + 2);
    out.push(0);
    out.extend_from_slice(user.as_bytes());
    out.push(0);
    out.extend_from_slice(password.as_bytes());
    out
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes bytes in base64 with padding (RFC 4648).
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(B64[((n >> (18 - 6 * i)) & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decodes base64 with padding. It refuses other characters, a wrong padding and a wrong length.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = (index + 1) * 4 == bytes.len();
        let pad = chunk.iter().rev().take_while(|b| **b == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut n = 0u32;
        for (i, b) in chunk.iter().enumerate() {
            let v = if i >= 4 - pad { 0 } else { u32::try_from(B64.iter().position(|c| c == b)?).ok()? };
            n |= v << (18 - 6 * i);
        }
        let all = n.to_be_bytes();
        out.extend_from_slice(&all[1..4 - pad]);
        // The unused bits of the last symbol are zero in a canonical text.
        if pad > 0 && n & ((1 << (8 * pad)) - 1) != 0 {
            return None;
        }
    }
    Some(out)
}

/// The hash of a SCRAM mechanism.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScramHash {
    /// SCRAM-SHA-256 (RFC 7677).
    Sha256,
    /// SCRAM-SHA-512.
    Sha512,
}

/// The PBKDF2 function (RFC 8018) with HMAC, for an output of the size of the HMAC. SCRAM asks for one
/// block: the output has the size of the hash.
fn pbkdf2_block<M: Mac + KeyInit + Clone>(password: &[u8], salt: &[u8], iterations: u32) -> Vec<u8> {
    let keyed = <M as KeyInit>::new_from_slice(password).expect("HMAC takes a key of any length");
    let mut first = keyed.clone();
    first.update(salt);
    first.update(&1u32.to_be_bytes());
    let mut u = first.finalize().into_bytes().to_vec();
    let mut t = u.clone();
    for _ in 1..iterations {
        let mut m = keyed.clone();
        m.update(&u);
        u = m.finalize().into_bytes().to_vec();
        for (a, b) in t.iter_mut().zip(&u) {
            *a ^= b;
        }
    }
    t
}

fn hmac_bytes<M: Mac + KeyInit>(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut m = <M as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

impl ScramHash {
    /// Gives the name of the mechanism.
    pub fn mechanism(self) -> &'static str {
        match self {
            ScramHash::Sha256 => "SCRAM-SHA-256",
            ScramHash::Sha512 => "SCRAM-SHA-512",
        }
    }

    fn salted_password(self, password: &[u8], salt: &[u8], iterations: u32) -> Vec<u8> {
        match self {
            ScramHash::Sha256 => pbkdf2_block::<Hmac<Sha256>>(password, salt, iterations),
            ScramHash::Sha512 => pbkdf2_block::<Hmac<Sha512>>(password, salt, iterations),
        }
    }

    fn hmac(self, key: &[u8], data: &[u8]) -> Vec<u8> {
        match self {
            ScramHash::Sha256 => hmac_bytes::<Hmac<Sha256>>(key, data),
            ScramHash::Sha512 => hmac_bytes::<Hmac<Sha512>>(key, data),
        }
    }

    fn hash(self, data: &[u8]) -> Vec<u8> {
        match self {
            ScramHash::Sha256 => Sha256::digest(data).to_vec(),
            ScramHash::Sha512 => Sha512::digest(data).to_vec(),
        }
    }

    /// Checks a signature in constant time.
    fn verify(self, key: &[u8], data: &[u8], signature: &[u8]) -> bool {
        match self {
            ScramHash::Sha256 => {
                let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
                m.update(data);
                m.verify_slice(signature).is_ok()
            }
            ScramHash::Sha512 => {
                let mut m = <Hmac<Sha512> as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
                m.update(data);
                m.verify_slice(signature).is_ok()
            }
        }
    }
}

/// Escapes a user name for the attribute `n=`: `=` becomes `=3D` and `,` becomes `=2C` (RFC 5802).
fn escape_user(user: &str) -> String {
    user.replace('=', "=3D").replace(',', "=2C")
}

/// A SCRAM exchange of the client. It never shows the password in a debug text.
pub struct ScramClient {
    hash: ScramHash,
    password: Vec<u8>,
    nonce: String,
    first_bare: String,
    /// The server key and the auth message, after `client_final`.
    expected: Option<(Vec<u8>, Vec<u8>)>,
}

impl fmt::Debug for ScramClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScramClient").field("hash", &self.hash).finish_non_exhaustive()
    }
}

impl ScramClient {
    /// Starts an exchange with a nonce of 24 random bytes from the system. Gives the client and the
    /// first message (`n,,n=<user>,r=<nonce>`).
    ///
    /// # Errors
    ///
    /// [`SaslError::Random`] when the system gives no random bytes.
    pub fn new(hash: ScramHash, user: &str, password: &str) -> Result<(ScramClient, Vec<u8>), SaslError> {
        let mut raw = [0u8; NONCE_BYTES];
        getrandom::fill(&mut raw).map_err(|_| SaslError::Random)?;
        Ok(ScramClient::with_nonce(hash, user, password, base64_encode(&raw)))
    }

    /// Starts an exchange with a given nonce. The tests use it with the vectors of the RFC.
    pub fn with_nonce(hash: ScramHash, user: &str, password: &str, nonce: String) -> (ScramClient, Vec<u8>) {
        let first_bare = format!("n={},r={nonce}", escape_user(user));
        let first = format!("n,,{first_bare}").into_bytes();
        (ScramClient { hash, password: password.as_bytes().to_vec(), nonce, first_bare, expected: None }, first)
    }

    /// Reads the first message of the server and gives the final message of the client.
    ///
    /// # Errors
    ///
    /// [`SaslError::Refused`] for an `e=` attribute, [`SaslError::Iterations`] for a count outside the
    /// range, [`SaslError::Protocol`] for any other fault of the message.
    pub fn client_final(&mut self, server_first: &[u8]) -> Result<Vec<u8>, SaslError> {
        let text =
            std::str::from_utf8(server_first).map_err(|_| SaslError::Protocol("the server message is not UTF-8"))?;
        let mut parts = text.split(',');
        let first = parts.next().unwrap_or("");
        if first.starts_with("e=") {
            return Err(SaslError::Refused);
        }
        if first.starts_with("m=") {
            return Err(SaslError::Protocol("a mandatory extension"));
        }
        let nonce = first.strip_prefix("r=").ok_or(SaslError::Protocol("the nonce is missing"))?;
        let salt = parts.next().and_then(|p| p.strip_prefix("s=")).ok_or(SaslError::Protocol("the salt is missing"))?;
        let iterations = parts
            .next()
            .and_then(|p| p.strip_prefix("i="))
            .ok_or(SaslError::Protocol("the iteration count is missing"))?;
        if !nonce.starts_with(&self.nonce) || nonce.len() == self.nonce.len() {
            return Err(SaslError::Protocol("the nonce of the server does not extend the client nonce"));
        }
        if !nonce.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
            return Err(SaslError::Protocol("the nonce has a character that is not printable"));
        }
        let salt =
            base64_decode(salt).filter(|s| !s.is_empty()).ok_or(SaslError::Protocol("the salt is not base64"))?;
        if iterations.is_empty() || iterations.len() > 9 || !iterations.bytes().all(|b| b.is_ascii_digit()) {
            return Err(SaslError::Protocol("the iteration count is not a number"));
        }
        let iterations: u32 =
            iterations.parse().map_err(|_| SaslError::Protocol("the iteration count is not a number"))?;
        if !(MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
            return Err(SaslError::Iterations);
        }

        let without_proof = format!("c=biws,r={nonce}");
        let auth_message = format!("{},{text},{without_proof}", self.first_bare).into_bytes();
        let hash = self.hash;
        let salted = hash.salted_password(&self.password, &salt, iterations);
        let client_key = hash.hmac(&salted, b"Client Key");
        let stored_key = hash.hash(&client_key);
        let signature = hash.hmac(&stored_key, &auth_message);
        let proof: Vec<u8> = client_key.iter().zip(&signature).map(|(a, b)| a ^ b).collect();
        let server_key = hash.hmac(&salted, b"Server Key");
        self.expected = Some((server_key, auth_message));
        Ok(format!("{without_proof},p={}", base64_encode(&proof)).into_bytes())
    }

    /// Checks the final message of the server: the attribute `v=` holds the server signature.
    ///
    /// # Errors
    ///
    /// [`SaslError::Refused`] for an `e=` attribute, [`SaslError::BadServerSignature`] when the
    /// signature differs, [`SaslError::Protocol`] for any other fault.
    pub fn verify_server_final(&self, server_final: &[u8]) -> Result<(), SaslError> {
        let (server_key, auth_message) =
            self.expected.as_ref().ok_or(SaslError::Protocol("the final message came before the first"))?;
        let text =
            std::str::from_utf8(server_final).map_err(|_| SaslError::Protocol("the server message is not UTF-8"))?;
        let first = text.split(',').next().unwrap_or("");
        if first.starts_with("e=") {
            return Err(SaslError::Refused);
        }
        let v = first.strip_prefix("v=").ok_or(SaslError::Protocol("the server signature is missing"))?;
        let signature = base64_decode(v).ok_or(SaslError::Protocol("the server signature is not base64"))?;
        if self.hash.verify(server_key, auth_message, &signature) { Ok(()) } else { Err(SaslError::BadServerSignature) }
    }
}

/// The salted password of SCRAM-SHA-256, for the test server of the client tests.
#[cfg(test)]
pub(crate) fn pbkdf2_sha256_for_tests(password: &[u8], salt: &[u8], iterations: u32) -> Vec<u8> {
    ScramHash::Sha256.salted_password(password, salt, iterations)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_has_an_empty_authorization_identity() {
        assert_eq!(plain_message("user", "pencil"), b"\0user\0pencil");
        assert_eq!(plain_message("", ""), b"\0\0");
    }

    #[test]
    fn base64_round_trips_and_refuses_bad_text() {
        for (raw, text) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(raw), text);
            assert_eq!(base64_decode(text).as_deref(), Some(raw));
        }
        for bad in ["Zg=", "Zg", "Z===", "Zm9v=", "Zm=v", "Zm9!", "Zh==", "Zm9=", "Zg==Zg=="] {
            assert_eq!(base64_decode(bad), None, "{bad}");
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode(&base64_encode(&all)), Some(all));
    }

    /// PBKDF2-HMAC vectors, made with the Python module `hashlib` (two iterations, one block).
    #[test]
    fn pbkdf2_gives_the_known_blocks() {
        let t = pbkdf2_block::<Hmac<Sha256>>(b"password", b"salt", 2);
        assert_eq!(hex(&t), "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43");
        let t = pbkdf2_block::<Hmac<Sha512>>(b"password", b"salt", 2);
        assert_eq!(
            hex(&t),
            "e1d9c16aa681708a45f5c7c4e215ceb66e011a2e9f0040713f18aefdb866d53cf76cab2868a39b9f7840edce4fef5a82be67335c77a6068e04112754f27ccf4e"
        );
        // The count 1 gives the first HMAC itself: the RFC 6070 style vector for SHA-256.
        let t = pbkdf2_block::<Hmac<Sha256>>(b"password", b"salt", 1);
        assert_eq!(hex(&t), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    const SERVER_FIRST_256: &str =
        "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096";

    /// The exchange of RFC 7677, section 3.
    #[test]
    fn kf09_scram_sha_256_follows_rfc_7677() {
        let (mut c, first) =
            ScramClient::with_nonce(ScramHash::Sha256, "user", "pencil", "rOprNGfwEbeRWgbNEkqO".to_owned());
        assert_eq!(first, b"n,,n=user,r=rOprNGfwEbeRWgbNEkqO");
        let fin = c.client_final(SERVER_FIRST_256.as_bytes()).unwrap();
        assert_eq!(
            String::from_utf8(fin).unwrap(),
            "c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,p=dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="
        );
        c.verify_server_final(b"v=6rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4=").unwrap();
        // A signature of another password, a changed byte and a refusal fail.
        assert_eq!(
            c.verify_server_final(b"v=7rriTRBi23WpRR/wtup+mMhUZUn/dB5nLTJRsjl95G4="),
            Err(SaslError::BadServerSignature)
        );
        assert_eq!(c.verify_server_final(b"v=AAAA"), Err(SaslError::BadServerSignature));
        assert_eq!(c.verify_server_final(b"e=invalid-proof"), Err(SaslError::Refused));
        assert!(matches!(c.verify_server_final(b"x=1"), Err(SaslError::Protocol(_))));
        assert!(matches!(c.verify_server_final(b"v=!!"), Err(SaslError::Protocol(_))));
    }

    /// A fixed vector for SHA-512, made with the Python modules `hashlib` and `hmac`.
    #[test]
    fn kf09_scram_sha_512_fixed_vector() {
        let (mut c, first) =
            ScramClient::with_nonce(ScramHash::Sha512, "hune_ro", "s3cret-pass", "fyko+d2lbbFgONRv9qkxdawL".to_owned());
        assert_eq!(first, b"n,,n=hune_ro,r=fyko+d2lbbFgONRv9qkxdawL");
        let fin = c.client_final(b"r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j,s=QSXCR+Q6sek8bf92,i=4096").unwrap();
        assert_eq!(
            String::from_utf8(fin).unwrap(),
            "c=biws,r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j,p=7GoMu2fLr2ci5+YyUD1gBUpqNpufCZxWEquJqnZTs+Ku2rhSdeNg6fohp8rZylKJboTAw3wRw9gnNVzFKOg2Og=="
        );
        c.verify_server_final(
            b"v=PUw2Tc0paB9GDaqnJVZtqv0tcld8fLLrTZ7fMtgnPGa2JKZxnOJ0W9IsqHMtz5IXGMVp+W0HYNjk0OA3q0lSng==",
        )
        .unwrap();
    }

    #[test]
    fn the_user_name_is_escaped() {
        let (mut c, first) = ScramClient::with_nonce(ScramHash::Sha256, "a=b,c", "p", "nonce".to_owned());
        assert_eq!(first, b"n,,n=a=3Db=2Cc,r=nonce");
        let fin = c.client_final(b"r=nonceXYZ,s=c2FsdHNhbHQ=,i=5000").unwrap();
        assert_eq!(String::from_utf8(fin).unwrap(), "c=biws,r=nonceXYZ,p=Lv3JEY03xQVzH7V5U1UYLc4nncZq3E0kt/kayOUg2ME=");
    }

    #[test]
    fn the_server_first_message_is_checked() {
        let new = || ScramClient::with_nonce(ScramHash::Sha256, "u", "p", "abc".to_owned()).0;
        let salt = "c2FsdA==";
        let ok = format!("r=abcDEF,s={salt},i=4096");
        assert!(new().client_final(ok.as_bytes()).is_ok());
        // The nonce must extend the client nonce, and must be longer.
        for bad in [
            format!("r=abc,s={salt},i=4096"),
            format!("r=xyzDEF,s={salt},i=4096"),
            format!("r=ab,s={salt},i=4096"),
            format!("r=abcD EF,s={salt},i=4096"),
            "r=abcDEF,i=4096".to_owned(),
            format!("r=abcDEF,s={salt}"),
            format!("s={salt},r=abcDEF,i=4096"),
            "r=abcDEF,s=!!!!,i=4096".to_owned(),
            "r=abcDEF,s=,i=4096".to_owned(),
            format!("r=abcDEF,s={salt},i=abc"),
            format!("r=abcDEF,s={salt},i=-4096"),
            format!("r=abcDEF,s={salt},i="),
            format!("r=abcDEF,s={salt},i=99999999999"),
            format!("m=ext,r=abcDEF,s={salt},i=4096"),
            String::new(),
        ] {
            assert!(matches!(new().client_final(bad.as_bytes()), Err(SaslError::Protocol(_))), "{bad}");
        }
        for count in ["4095", "65537", "1000000", "1000001", "0", "1"] {
            let m = format!("r=abcDEF,s={salt},i={count}");
            assert_eq!(new().client_final(m.as_bytes()), Err(SaslError::Iterations), "{count}");
        }
        for count in ["4096", "5000", "65536"] {
            let m = format!("r=abcDEF,s={salt},i={count}");
            assert!(new().client_final(m.as_bytes()).is_ok(), "{count}");
        }
        assert_eq!(new().client_final(b"e=unknown-user"), Err(SaslError::Refused));
        assert!(matches!(new().client_final(&[0xff, 0xfe]), Err(SaslError::Protocol(_))));
        // An extension after the iteration count is accepted and ignored.
        assert!(new().client_final(format!("r=abcDEF,s={salt},i=4096,x=1").as_bytes()).is_ok());
        // The final message cannot come before the first.
        assert!(matches!(new().verify_server_final(b"v=AAAA"), Err(SaslError::Protocol(_))));
    }

    #[test]
    fn the_random_nonce_has_24_bytes_and_differs_at_each_start() {
        let (a, fa) = ScramClient::new(ScramHash::Sha512, "u", "p").unwrap();
        let (b, fb) = ScramClient::new(ScramHash::Sha512, "u", "p").unwrap();
        assert_ne!(a.nonce, b.nonce);
        assert_eq!(base64_decode(&a.nonce).unwrap().len(), NONCE_BYTES);
        assert!(fa.starts_with(b"n,,n=u,r=") && fb.starts_with(b"n,,n=u,r="));
        assert_eq!(ScramHash::Sha512.mechanism(), "SCRAM-SHA-512");
        assert_eq!(ScramHash::Sha256.mechanism(), "SCRAM-SHA-256");
    }

    #[test]
    fn the_debug_text_hides_the_password() {
        let (c, _) = ScramClient::with_nonce(ScramHash::Sha256, "u", "hunter2-secret", "abc".to_owned());
        assert!(!format!("{c:?}").contains("hunter2"));
    }
}

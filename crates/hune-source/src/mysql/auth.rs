// SPDX-License-Identifier: MIT OR Apache-2.0
//! The login plugins (8e.4): the two scrambles and the state machine of the login.
//!
//! The client speaks two plugins and uses the one that the key `auth_plugin` names. The state machine
//! is a pure value: the connection gives it each login packet and sends the bytes that it asks for.
//!
//! - `mysql_native_password`: `SHA1(password) XOR SHA1(nonce + SHA1(SHA1(password)))`.
//! - `caching_sha2_password`: `SHA256(password) XOR SHA256(SHA256(SHA256(password)) + nonce)`. When the
//!   server asks for the full login (the byte 4), the client sends the password and a NUL byte, and only
//!   inside TLS. The client never asks for the RSA key of the server.
//!
//! An `AuthSwitchRequest` to the plugin of the key gets the answer of that plugin. A switch to another
//! plugin stops the login (`mysql_clear_password`, `sha256_password`, `dialog`, `client_ed25519`, `parsec`
//! and the others). SHA-1 comes from `ring` (`SHA1_FOR_LEGACY_USE_ONLY`). SHA-256 comes from `sha2`.

use crate::config::MySqlAuthPlugin;
use crate::mysql::wire::{self, AuthReply, ServerError, WireError};

/// The two plugins that the client speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Plugin {
    /// `mysql_native_password`.
    Native,
    /// `caching_sha2_password`.
    CachingSha2,
}

impl From<MySqlAuthPlugin> for Plugin {
    fn from(p: MySqlAuthPlugin) -> Plugin {
        match p {
            MySqlAuthPlugin::MysqlNativePassword => Plugin::Native,
            MySqlAuthPlugin::CachingSha2Password => Plugin::CachingSha2,
        }
    }
}

impl Plugin {
    /// Gives the name of the plugin, as the protocol writes it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Plugin::Native => "mysql_native_password",
            Plugin::CachingSha2 => "caching_sha2_password",
        }
    }

    /// Finds a plugin by its name. The name MUST match exactly.
    pub(crate) fn from_name(n: &[u8]) -> Option<Plugin> {
        match n {
            b"mysql_native_password" => Some(Plugin::Native),
            b"caching_sha2_password" => Some(Plugin::CachingSha2),
            _ => None,
        }
    }

    /// Computes the scramble answer. An empty password gives an empty answer. Only the first 20 bytes of
    /// the nonce count: the server sends a final NUL byte after them.
    pub(crate) fn scramble(self, password: &[u8], nonce: &[u8]) -> Vec<u8> {
        if password.is_empty() {
            return Vec::new();
        }
        let nonce = &nonce[..nonce.len().min(20)];
        match self {
            Plugin::Native => scramble_native(password, nonce),
            Plugin::CachingSha2 => scramble_sha2(password, nonce),
        }
    }
}

fn sha1(parts: &[&[u8]]) -> Vec<u8> {
    let mut c = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    for p in parts {
        c.update(p);
    }
    c.finish().as_ref().to_vec()
}

fn sha256(parts: &[&[u8]]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().to_vec()
}

fn xor(a: Vec<u8>, b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| x ^ y).collect()
}

/// `SHA1(password) XOR SHA1(nonce + SHA1(SHA1(password)))`.
pub(crate) fn scramble_native(password: &[u8], nonce: &[u8]) -> Vec<u8> {
    let h1 = sha1(&[password]);
    let h2 = sha1(&[&h1]);
    xor(h1, &sha1(&[nonce, &h2]))
}

/// `SHA256(password) XOR SHA256(SHA256(SHA256(password)) + nonce)`.
pub(crate) fn scramble_sha2(password: &[u8], nonce: &[u8]) -> Vec<u8> {
    let h1 = sha256(&[password]);
    let h2 = sha256(&[&h1]);
    xor(h1, &sha256(&[&h2, nonce]))
}

/// The most login packets that the client reads after its first answer.
const MAX_STEPS: u8 = 4;

/// Why the login stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AuthError {
    /// The server sent an ERR packet (1045 for a wrong password).
    Server(ServerError),
    /// The client refuses what the server asks. The text is fixed and holds no data of the server.
    Refused(&'static str),
    /// The server sent a login packet that the protocol does not permit.
    Bad(&'static str),
}

impl From<WireError> for AuthError {
    fn from(e: WireError) -> AuthError {
        match e {
            WireError::Short(w) | WireError::Bad(w) => AuthError::Bad(w),
            _ => AuthError::Bad("a login packet is not valid"),
        }
    }
}

/// What the connection does after one login packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Send these bytes as the next packet.
    Send(Vec<u8>),
    /// Send nothing, and read the next packet.
    Wait,
    /// The login succeeded.
    Done,
}

/// The state of one login.
#[derive(Debug)]
pub(crate) struct Auth<'a> {
    plugin: Plugin,
    password: &'a [u8],
    tls: bool,
    steps: u8,
}

impl<'a> Auth<'a> {
    /// Starts a login. `tls` tells if the link is inside TLS: only then the client sends a password.
    pub(crate) fn new(plugin: Plugin, password: &'a [u8], tls: bool) -> Auth<'a> {
        Auth { plugin, password, tls, steps: 0 }
    }

    /// Gives the plugin of the login.
    pub(crate) fn plugin(&self) -> Plugin {
        self.plugin
    }

    /// Gives the answer of the first packet: the scramble of the nonce of the handshake.
    pub(crate) fn first_answer(&self, nonce: &[u8]) -> Vec<u8> {
        self.plugin.scramble(self.password, nonce)
    }

    /// Reads one login packet of the server and gives the next step.
    ///
    /// # Errors
    ///
    /// An ERR packet, a switch to another plugin, a full login outside TLS, or a packet that the plugin
    /// does not know.
    pub(crate) fn on_packet(&mut self, packet: &[u8]) -> Result<Step, AuthError> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(AuthError::Refused("the login has too many steps"));
        }
        match wire::parse_auth_reply(packet)? {
            AuthReply::Ok(_) => Ok(Step::Done),
            AuthReply::Err(e) => Err(AuthError::Server(e)),
            AuthReply::Switch { plugin, data } => {
                if Plugin::from_name(plugin) != Some(self.plugin) {
                    return Err(AuthError::Refused(
                        "the server asks for another login plugin than the key auth_plugin",
                    ));
                }
                Ok(Step::Send(self.plugin.scramble(self.password, data)))
            }
            AuthReply::More(data) => match (self.plugin, data) {
                // The fast path: the server has the hash in its cache and sends the OK packet next.
                (Plugin::CachingSha2, [3]) => Ok(Step::Wait),
                (Plugin::CachingSha2, [4]) => {
                    if !self.tls {
                        return Err(AuthError::Refused(
                            "the full login needs TLS: the client sends no password in clear text",
                        ));
                    }
                    let mut pw = self.password.to_vec();
                    pw.push(0);
                    Ok(Step::Send(pw))
                }
                _ => Err(AuthError::Bad("the server sent a login message that the plugin does not know")),
            },
        }
    }
}

/// Cuts a plugin name of the server to a short text of safe characters. For a log detail only.
pub(crate) fn clean_plugin_name(name: &[u8]) -> String {
    name.iter().take(40).map(|&b| if b.is_ascii_alphanumeric() || b == b'_' { char::from(b) } else { '?' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
    }

    fn nonce() -> Vec<u8> {
        (1u8..=20).collect()
    }

    #[test]
    fn the_native_scramble_has_the_known_vectors() {
        // The vectors come from `hashlib` of Python for the formula of the protocol.
        assert_eq!(scramble_native(b"secret", &nonce()), unhex("b32bb3a583e1340c0a1108d58b1be49781ad8c2f"));
        assert_eq!(
            scramble_native(b"password", b"abcdefghijklmnopqrst"),
            unhex("bfdd49584b917d42c758edd2a7a541f721843041")
        );
    }

    #[test]
    fn the_sha2_scramble_has_the_known_vector() {
        assert_eq!(
            scramble_sha2(b"secret", &nonce()),
            unhex("746ebe205d56a0707acb3e796e834e0dd7b1d61743b26bd5202c7a623230c7c9")
        );
        assert_eq!(Plugin::CachingSha2.scramble(b"secret", &nonce()).len(), 32);
        assert_eq!(Plugin::Native.scramble(b"secret", &nonce()).len(), 20);
    }

    #[test]
    fn the_final_nul_of_the_nonce_and_an_empty_password() {
        let mut with_nul = nonce();
        with_nul.push(0);
        assert_eq!(Plugin::Native.scramble(b"secret", &with_nul), Plugin::Native.scramble(b"secret", &nonce()));
        assert!(Plugin::Native.scramble(b"", &nonce()).is_empty());
        assert!(Plugin::CachingSha2.scramble(b"", &nonce()).is_empty());
    }

    #[test]
    fn the_names_map_exactly() {
        assert_eq!(Plugin::from_name(b"mysql_native_password"), Some(Plugin::Native));
        assert_eq!(Plugin::from_name(b"caching_sha2_password"), Some(Plugin::CachingSha2));
        for refused in [
            "mysql_clear_password",
            "sha256_password",
            "dialog",
            "client_ed25519",
            "parsec",
            "authentication_ldap_sasl_client",
            "",
            "MYSQL_NATIVE_PASSWORD",
        ] {
            assert_eq!(Plugin::from_name(refused.as_bytes()), None, "{refused}");
        }
        assert_eq!(Plugin::Native.name(), "mysql_native_password");
        assert_eq!(Plugin::from(MySqlAuthPlugin::CachingSha2Password), Plugin::CachingSha2);
    }

    fn switch(plugin: &str, data: &[u8]) -> Vec<u8> {
        [&[0xFEu8][..], plugin.as_bytes(), &[0], data].concat()
    }

    #[test]
    fn a_switch_to_another_plugin_is_refused() {
        for plugin in ["mysql_clear_password", "sha256_password", "dialog", "client_ed25519", "parsec"] {
            for key in [Plugin::Native, Plugin::CachingSha2] {
                let mut a = Auth::new(key, b"pw", true);
                assert!(matches!(a.on_packet(&switch(plugin, &[7; 21])), Err(AuthError::Refused(_))), "{plugin}");
            }
        }
        // The plugin that the key names is not "another" plugin.
        let mut a = Auth::new(Plugin::Native, b"secret", false);
        let mut data = nonce();
        data.push(0);
        assert_eq!(
            a.on_packet(&switch("mysql_native_password", &data)),
            Ok(Step::Send(scramble_native(b"secret", &nonce())))
        );
        // The switch to the other of the two plugins is refused too.
        let mut a = Auth::new(Plugin::CachingSha2, b"secret", true);
        assert!(a.on_packet(&switch("mysql_native_password", &data)).is_err());
    }

    #[test]
    fn the_sha2_login_has_a_fast_path_and_a_full_path_that_needs_tls() {
        let mut a = Auth::new(Plugin::CachingSha2, b"secret", true);
        assert_eq!(a.on_packet(&[1, 3]), Ok(Step::Wait));
        assert_eq!(a.on_packet(&[0, 0, 0, 2, 0, 0, 0]), Ok(Step::Done));
        let mut a = Auth::new(Plugin::CachingSha2, b"secret", true);
        assert_eq!(a.on_packet(&[1, 4]), Ok(Step::Send(b"secret\0".to_vec())));
        let mut plain = Auth::new(Plugin::CachingSha2, b"secret", false);
        assert!(matches!(plain.on_packet(&[1, 4]), Err(AuthError::Refused(_))));
        // The fast path needs no TLS.
        let mut plain = Auth::new(Plugin::CachingSha2, b"secret", false);
        assert_eq!(plain.on_packet(&[1, 3]), Ok(Step::Wait));
        // The native plugin knows no such message, and the RSA key packet (a PEM text) is no message either.
        let mut n = Auth::new(Plugin::Native, b"secret", true);
        assert!(matches!(n.on_packet(&[1, 4]), Err(AuthError::Bad(_))));
        let mut s = Auth::new(Plugin::CachingSha2, b"secret", true);
        assert!(matches!(s.on_packet(&[1, b'-', b'-']), Err(AuthError::Bad(_))));
    }

    #[test]
    fn an_err_packet_and_too_many_steps_stop_the_login() {
        let err = [&[0xFFu8, 0x15, 0x04][..], b"#28000", b"Access denied"].concat();
        let mut a = Auth::new(Plugin::Native, b"pw", true);
        assert!(matches!(a.on_packet(&err), Err(AuthError::Server(e)) if e.code == 1045));
        let mut a = Auth::new(Plugin::CachingSha2, b"pw", true);
        for _ in 0..MAX_STEPS {
            assert_eq!(a.on_packet(&[1, 3]), Ok(Step::Wait));
        }
        assert!(matches!(a.on_packet(&[1, 3]), Err(AuthError::Refused(_))));
        assert!(Auth::new(Plugin::Native, b"pw", true).on_packet(&[]).is_err());
    }

    #[test]
    fn a_plugin_name_of_the_server_is_cleaned_for_the_log() {
        assert_eq!(clean_plugin_name(b"client_ed25519"), "client_ed25519");
        assert_eq!(clean_plugin_name(b"a b\n\"c"), "a?b??c");
        assert_eq!(clean_plugin_name(&[b'x'; 100]).len(), 40);
    }
}

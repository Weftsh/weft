//! Secrets and signatures: `XChaChaSealer` seals values, `HmacSha256` checks webhook signatures,
//! `Ed25519Signer` signs preview grants and `Ed25519Check` checks them, and `IdentityKey` is a server's own key, which
//! signs who opened an app (decision 0059), and `RouterKey` the one its router proves itself with to the team's other
//! routers (decision 0167), and `CallKey` the one its agent signs every call to the control plane with (decision
//! 0181); `sha256_hex` checks a release's archive against its signed sums (decision 0069). `StandardWebhooks` signs
//! an outbound delivery the Standard Webhooks way (decision 0209). `Argon2id` makes and checks the digest of a password
//! (decision 2432).
//!
//! Sealing with XChaCha20-Poly1305: authenticated encryption with a random 192-bit nonce per seal (safe to
//! draw at random for any number of values under one key), and the context as associated data, so a
//! sealed value opens only for the project and name it was sealed for.
//!
//! Sealed bytes are `version (1) || nonce (24) || ciphertext and tag`. The version byte leaves room to
//! rotate keys or algorithms without guessing what old values are.

mod call_key;
mod digest;
mod ed25519;
mod hmac;
mod identity;
mod openssl_file;
mod passwords;
mod router_key;
mod secret_key;
mod ssh;
mod tokens;
mod webhooks;

pub use crate::call_key::CallKey;
pub use crate::digest::{csp_hash, pkce_challenge, sha256_hex, sha256_of};
pub use crate::ed25519::{Ed25519Check, Ed25519Signer};
pub use crate::hmac::HmacSha256;
pub use crate::identity::IdentityKey;
pub use crate::openssl_file::{
    PBKDF2_ITERS, decode_blob_base64, decrypt_aes256_cbc_pbkdf2, decrypt_command, encode_blob_base64,
    encrypt_aes256_cbc_pbkdf2, one_time_passphrase,
};
pub use crate::passwords::Argon2id;
pub use crate::router_key::{ChannelCertificate, RouterKey, ed25519_spki};
pub use crate::secret_key::{KeyError, SecretKey};
pub use crate::ssh::{Ed25519SshKeys, ssh_fingerprint};
pub use crate::tokens::RandomTokens;
pub use crate::webhooks::StandardWebhooks;

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use weft_ports::{OpenError, Sealer};

const VERSION: u8 = 1;
const NONCE_LEN: usize = 24;

pub struct XChaChaSealer {
    cipher: XChaCha20Poly1305,
}

impl std::fmt::Debug for XChaChaSealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XChaChaSealer { key: <hidden> }")
    }
}

impl XChaChaSealer {
    pub fn under(key: &SecretKey) -> Self {
        Self { cipher: XChaCha20Poly1305::new(Key::from_slice(key.bytes())) }
    }

    /// A sealer under a fresh random key, for a control plane that keeps nothing past its own life.
    pub fn ephemeral() -> Self {
        Self { cipher: XChaCha20Poly1305::new(&XChaCha20Poly1305::generate_key(&mut OsRng)) }
    }
}

impl Sealer for XChaChaSealer {
    fn seal(&self, value: &str, context: &str) -> Vec<u8> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let payload = Payload { msg: value.as_bytes(), aad: context.as_bytes() };
        // Encryption fails only for messages beyond 256 GiB; values are at most 64 KB.
        let ciphertext = self.cipher.encrypt(&nonce, payload).unwrap_or_default();
        [&[VERSION], nonce.as_slice(), &ciphertext].concat()
    }

    fn open(&self, sealed: &[u8], context: &str) -> Result<String, OpenError> {
        let (&version, rest) = sealed.split_first().ok_or(OpenError)?;
        if version != VERSION || rest.len() < NONCE_LEN {
            return Err(OpenError);
        }
        let (nonce, ciphertext) = rest.split_at(NONCE_LEN);
        let payload = Payload { msg: ciphertext, aad: context.as_bytes() };
        let value = self.cipher.decrypt(XNonce::from_slice(nonce), payload).map_err(|_| OpenError)?;
        String::from_utf8(value).map_err(|_| OpenError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn sealer(key: &str) -> XChaChaSealer {
        XChaChaSealer::under(&SecretKey::parse(key).unwrap())
    }

    weft_testkit::sealer_contract!(sealer(KEY));

    #[test]
    fn opens_only_under_the_key_it_sealed_with() {
        let sealed = sealer(KEY).seal("secret", "prj_1/KEY");
        assert_eq!(sealer(&"ff".repeat(32)).open(&sealed, "prj_1/KEY"), Err(OpenError));
        assert_eq!(sealer(KEY).open(&sealed, "prj_1/KEY").unwrap(), "secret");
    }

    #[test]
    fn never_shows_its_key() {
        assert!(!format!("{:?}", sealer(KEY)).contains("0102"));
    }
}

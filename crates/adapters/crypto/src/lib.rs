//! Secrets and signatures: `XChaChaSealer` seals values, `HmacSha256` checks webhook signatures,
//! `Ed25519Signer` signs preview grants and `Ed25519Check` checks them, and `IdentityKey` is a server's own key, which
//! signs who opened an app (decision 0059), and `RouterKey` the one its router proves itself with to the team's other
//! routers (decision 0167), and `CallKey` the one its agent signs every call to the control plane with (decision
//! 0181); `sha256_hex` checks a release's archive against its signed sums (decision 0069). `StandardWebhooks` signs
//! an outbound delivery the Standard Webhooks way (decision 0209).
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
mod router_key;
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
pub use crate::router_key::{ChannelCertificate, RouterKey, ed25519_spki};
pub use crate::ssh::Ed25519SshKeys;
pub use crate::tokens::RandomTokens;
pub use crate::webhooks::StandardWebhooks;

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use weft_ports::{KeyId, OpenError, Sealer};

const VERSION: u8 = 1;
const NONCE_LEN: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error(
        "WEFT_SECRET_KEY must be 64 hexadecimal characters (32 bytes): make one with `openssl rand -hex 32`"
    )]
    Malformed,
}

/// What a key id is made for, so it is never the same bytes as anything the key derives.
const ID_PURPOSE: &[u8] = b"weft secret key id v1";

/// The id of a secret key (64 hexadecimal characters): the first four bytes of a SHA-256 of it, in hexadecimal.
/// Four bytes say which of two or three keys made something, and a hash of a 256-bit key gives nothing towards it.
pub fn key_id(secret_key: &str) -> Result<KeyId, KeyError> {
    let secret: [u8; 32] = ed25519::unhex(secret_key.trim()).ok_or(KeyError::Malformed)?;
    let digest = Sha256::new().chain_update(ID_PURPOSE).chain_update(secret).finalize();
    KeyId::parse(&ed25519::hex(digest.get(..4).unwrap_or_default())).ok_or(KeyError::Malformed)
}

pub struct XChaChaSealer {
    cipher: XChaCha20Poly1305,
}

impl std::fmt::Debug for XChaChaSealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XChaChaSealer { key: <hidden> }")
    }
}

impl XChaChaSealer {
    /// A sealer under the key written as 64 hexadecimal characters.
    pub fn from_hex(key: &str) -> Result<Self, KeyError> {
        let key = key.trim();
        if key.len() != 64 {
            return Err(KeyError::Malformed);
        }
        let mut bytes = [0u8; 32];
        for (byte, pair) in bytes.iter_mut().zip(key.as_bytes().chunks(2)) {
            let pair = std::str::from_utf8(pair).map_err(|_| KeyError::Malformed)?;
            *byte = u8::from_str_radix(pair, 16).map_err(|_| KeyError::Malformed)?;
        }
        Ok(Self { cipher: XChaCha20Poly1305::new(Key::from_slice(&bytes)) })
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

    weft_testkit::sealer_contract!(XChaChaSealer::from_hex(KEY).unwrap());

    #[test]
    fn opens_only_under_the_key_it_sealed_with() {
        let sealed = XChaChaSealer::from_hex(KEY).unwrap().seal("secret", "prj_1/KEY");
        let other = XChaChaSealer::from_hex(&"ff".repeat(32)).unwrap();
        assert_eq!(other.open(&sealed, "prj_1/KEY"), Err(OpenError));
        assert_eq!(XChaChaSealer::from_hex(KEY).unwrap().open(&sealed, "prj_1/KEY").unwrap(), "secret");
    }

    #[test]
    fn refuses_a_key_that_is_not_32_bytes_of_hex() {
        for key in ["", "abcd", &"zz".repeat(32), &"00".repeat(31), &"00".repeat(33)] {
            assert!(XChaChaSealer::from_hex(key).is_err(), "{key}");
        }
    }

    #[test]
    fn never_shows_its_key() {
        assert!(!format!("{:?}", XChaChaSealer::from_hex(KEY).unwrap()).contains("0102"));
    }

    #[test]
    fn names_each_key_by_an_id_that_holds_nothing_of_it() {
        let id = key_id(KEY).unwrap();
        assert_eq!(id, key_id(&format!(" {KEY}\n")).unwrap(), "the same key, the same id");
        assert_eq!(id.as_str().len(), 8);
        assert_ne!(id, key_id(&"ff".repeat(32)).unwrap());
        assert!(!KEY.contains(id.as_str()), "{id}");
        assert_eq!(key_id("abcd"), Err(KeyError::Malformed));
    }
}

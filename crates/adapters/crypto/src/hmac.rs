//! HMAC-SHA256: how GitHub signs webhook deliveries (`X-Hub-Signature-256`), and how the control plane signs
//! each server's key (decision 0041).

use chacha20poly1305::aead::OsRng;
use chacha20poly1305::aead::rand_core::RngCore;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use weft_ports::MessageAuth;

use crate::SecretKey;

pub struct HmacSha256 {
    key: Vec<u8>,
    /// A key it still takes signatures under, and signs nothing with.
    before: Option<Vec<u8>>,
}

impl std::fmt::Debug for HmacSha256 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HmacSha256 { key: <hidden> }")
    }
}

impl HmacSha256 {
    pub fn new(secret: &str) -> Self {
        Self { key: secret.as_bytes().to_vec(), before: None }
    }

    /// A key for one purpose, derived from the control plane's secret key, so the bytes that seal secrets or
    /// sign preview grants never sign anything else. What a key written in capitals signed when it was hashed as
    /// written is still taken, while it stays written so.
    pub fn of(secret_key: &SecretKey, purpose: &str) -> Self {
        let before = secret_key.written().map(|written| hashed(written, purpose));
        Self { before, ..Self::derived_from(&secret_key.text(), purpose) }
    }

    /// A key for one purpose, derived from the text of another: a local key a server's router and agent share. Never
    /// the control plane's own, which is read once and has one spelling ([`Self::of`]).
    pub fn derived_from(text: &str, purpose: &str) -> Self {
        Self { key: hashed(text.trim(), purpose), before: None }
    }

    /// A fresh random key, for a control plane that keeps nothing past its own life.
    pub fn ephemeral() -> Self {
        let mut key = vec![0u8; 32];
        OsRng.fill_bytes(&mut key);
        Self { key, before: None }
    }
}

fn hashed(text: &str, purpose: &str) -> Vec<u8> {
    Sha256::new().chain_update(purpose).chain_update(text).finalize().to_vec()
}

/// HMAC takes a key of any length, so this never fails; `None` keeps that promise out of a panic.
fn mac(key: &[u8]) -> Option<Hmac<Sha256>> {
    Hmac::<Sha256>::new_from_slice(key).ok()
}

impl MessageAuth for HmacSha256 {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        mac(&self.key).map_or_else(Vec::new, |mut mac| {
            mac.update(message);
            mac.finalize().into_bytes().to_vec()
        })
    }

    fn verify(&self, message: &[u8], tag: &[u8]) -> bool {
        let signed = |key: &Vec<u8>| {
            mac(key).is_some_and(|mut mac| {
                mac.update(message);
                // Constant time, whatever the tag.
                mac.verify_slice(tag).is_ok()
            })
        };
        signed(&self.key) || self.before.as_ref().is_some_and(signed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::message_auth_contract!(HmacSha256::new);

    /// The example GitHub documents for X-Hub-Signature-256.
    #[test]
    fn signs_as_github_documents() {
        let tag = HmacSha256::new("It's a Secret to Everybody").sign(b"Hello, World!");
        let hex: String = tag.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17");
    }

    #[test]
    fn derives_a_key_of_its_own_for_each_purpose() {
        let message = b"weft server key v1";
        let keys = HmacSha256::derived_from("00ff", "server keys");
        assert_eq!(keys.sign(message), HmacSha256::derived_from("00ff", "server keys").sign(message));
        assert_ne!(keys.sign(message), HmacSha256::derived_from("00ff", "something else").sign(message));
        assert_ne!(keys.sign(message), HmacSha256::derived_from("00fe", "server keys").sign(message));
        assert_ne!(keys.sign(message), HmacSha256::new("00ff").sign(message));
        assert_ne!(HmacSha256::ephemeral().sign(message), HmacSha256::ephemeral().sign(message));
    }

    #[test]
    fn never_shows_its_key() {
        assert!(!format!("{:?}", HmacSha256::new("hunter2")).contains("hunter2"));
    }
}

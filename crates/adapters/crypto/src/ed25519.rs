//! Preview grants signed with Ed25519 (decision 0014). The key is derived from the control plane's secret
//! key, so grants survive a restart; routers get only the public key.

use chacha20poly1305::aead::OsRng;
use chacha20poly1305::aead::rand_core::RngCore;
use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use weft_ports::{SignatureCheck, Signer};

use crate::KeyError;

/// What the derivation is for, so the same secret key never signs and seals with the same bytes.
const PURPOSE: &[u8] = b"weft preview grants v1";

#[derive(Clone)]
pub struct Ed25519Signer {
    key: SigningKey,
}

impl std::fmt::Debug for Ed25519Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ed25519Signer").field("public_key", &self.public_key()).finish_non_exhaustive()
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    if text.len() != N * 2 {
        return None;
    }
    for (byte, pair) in bytes.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(bytes)
}

impl Ed25519Signer {
    /// The signer derived from the control plane's secret key (64 hexadecimal characters).
    pub fn derived_from(secret_key: &str) -> Result<Self, KeyError> {
        Self::derived_for(secret_key, PURPOSE)
    }

    /// The signer derived from a secret key (64 hexadecimal characters) for one purpose alone.
    pub(crate) fn derived_for(secret_key: &str, purpose: &[u8]) -> Result<Self, KeyError> {
        let secret: [u8; 32] = unhex(secret_key.trim()).ok_or(KeyError::Malformed)?;
        let seed: [u8; 32] = Sha256::new().chain_update(purpose).chain_update(secret).finalize().into();
        Ok(Self { key: SigningKey::from_bytes(&seed) })
    }

    /// The public key's 32 bytes.
    pub(crate) fn public_bytes(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    /// The private key's 32 bytes, its seed.
    pub(crate) fn seed_bytes(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    /// A signer under a fresh random key, for a control plane that keeps nothing past its own life.
    pub fn ephemeral() -> Self {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        Self { key: SigningKey::from_bytes(&seed) }
    }
}

impl Signer for Ed25519Signer {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        ed25519_dalek::Signer::sign(&self.key, message).to_bytes().to_vec()
    }

    fn public_key(&self) -> String {
        format!("ed25519:{}", hex(self.key.verifying_key().as_bytes()))
    }
}

/// Checks Ed25519 signatures, strictly (no malleable signatures, no weak keys).
#[derive(Debug, Clone, Copy, Default)]
pub struct Ed25519Check;

impl SignatureCheck for Ed25519Check {
    fn verify(&self, public_key: &str, message: &[u8], signature: &[u8]) -> bool {
        let Some(key) = public_key.strip_prefix("ed25519:").and_then(unhex::<32>) else { return false };
        let Ok(key) = VerifyingKey::from_bytes(&key) else { return false };
        let Ok(signature) = Signature::from_slice(signature) else { return false };
        key.verify_strict(message, &signature).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::signatures_contract!(Ed25519Signer::ephemeral(), Ed25519Check);

    const SECRET: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    #[test]
    fn derives_the_same_key_from_the_same_secret() {
        let first = Ed25519Signer::derived_from(SECRET).unwrap();
        let again = Ed25519Signer::derived_from(SECRET).unwrap();
        assert_eq!(first.public_key(), again.public_key());
        let signature = first.sign(b"grant");
        assert!(Ed25519Check.verify(&again.public_key(), b"grant", &signature));
        assert!(Ed25519Signer::derived_from("abc").is_err());
    }

    #[test]
    fn never_shows_its_private_key() {
        let signer = Ed25519Signer::derived_from(SECRET).unwrap();
        let shown = format!("{signer:?}");
        assert!(!shown.contains(&hex(signer.key.as_bytes())));
    }
}

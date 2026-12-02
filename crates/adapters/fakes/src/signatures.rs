//! Signatures for tests: a keyed checksum, not a real signature (anyone who knows the public key could make
//! one), but it behaves as the contract says, so the code around it is tested as it will run.

use std::sync::atomic::{AtomicU64, Ordering};

use weft_ports::{SignatureCheck, Signer};

use crate::sealer::checksum;

const PREFIX: &str = "test-key:";

/// A signer with a key of its own: each `default()` is a different one.
#[derive(Debug, Clone)]
pub struct TestSigner {
    key: String,
}

impl Default for TestSigner {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { key: format!("signer-{}", NEXT.fetch_add(1, Ordering::Relaxed)) }
    }
}

fn signature(key: &str, message: &[u8]) -> Vec<u8> {
    checksum(&[key.as_bytes(), message]).to_le_bytes().to_vec()
}

impl Signer for TestSigner {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        signature(&self.key, message)
    }

    fn public_key(&self) -> String {
        format!("{PREFIX}{}", self.key)
    }
}

/// Checks what a `TestSigner` signed.
#[derive(Debug, Clone, Copy, Default)]
pub struct TestSignatureCheck;

impl SignatureCheck for TestSignatureCheck {
    fn verify(&self, public_key: &str, message: &[u8], signature_given: &[u8]) -> bool {
        public_key.strip_prefix(PREFIX).is_some_and(|key| signature(key, message) == signature_given)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::signatures_contract!(TestSigner::default(), TestSignatureCheck);
}

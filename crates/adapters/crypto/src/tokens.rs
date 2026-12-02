//! Bearer tokens: 256 bits from the OS, kept as their SHA-256.

use chacha20poly1305::aead::OsRng;
use chacha20poly1305::aead::rand_core::RngCore;
use sha2::{Digest, Sha256};
use weft_ports::Tokens;

#[derive(Debug, Clone, Copy, Default)]
pub struct RandomTokens;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Tokens for RandomTokens {
    /// `wbt_` and 64 hexadecimal characters.
    fn issue(&self) -> String {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        format!("wbt_{}", hex(&bytes))
    }

    fn digest(&self, token: &str) -> String {
        format!("sha256:{}", hex(&Sha256::digest(token.as_bytes())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tokens_contract!(RandomTokens);

    #[test]
    fn issues_256_bits_and_digests_with_sha256() {
        assert_eq!(RandomTokens.issue().len(), 4 + 64);
        assert_eq!(
            RandomTokens.digest("abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

//! SSH key pairs for connecting servers (decision 0016): Ed25519, the public half in OpenSSH's one-line form,
//! the private half as the 32-byte seed in hex, which the SSH adapter turns back into the key.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use chacha20poly1305::aead::OsRng;
use chacha20poly1305::aead::rand_core::RngCore;
use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};
use weft_ports::{SshKeyPair, SshKeys};

#[derive(Debug, Clone, Copy, Default)]
pub struct Ed25519SshKeys;

/// Standard base64 with padding, as OpenSSH writes keys (and a Content-Security-Policy names a hash).
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let index = usize::try_from((n >> shift) & 63).unwrap_or(0);
            out.push(if i <= chunk.len() {
                char::from(ALPHABET.get(index).copied().unwrap_or(b'A'))
            } else {
                '='
            });
        }
    }
    out
}

/// `ssh-ed25519 <base64 of string "ssh-ed25519", string key> <comment>`.
pub(crate) fn openssh_public(key: &[u8; 32], comment: &str) -> String {
    let kind = b"ssh-ed25519";
    let mut blob = Vec::with_capacity(4 + kind.len() + 4 + key.len());
    blob.extend_from_slice(&u32::try_from(kind.len()).unwrap_or(0).to_be_bytes());
    blob.extend_from_slice(kind);
    blob.extend_from_slice(&u32::try_from(key.len()).unwrap_or(0).to_be_bytes());
    blob.extend_from_slice(key);
    format!("ssh-ed25519 {} {comment}", base64(&blob))
}

/// The fingerprint of a public key, given as the kind and the base64 of its line: `SHA256:` and 43 letters, as sshd logs
/// it. `None` where the key is not of this kind, which it says itself first: sshd takes no such line.
#[must_use]
pub fn ssh_fingerprint(kind: &str, key: &str) -> Option<String> {
    let key = STANDARD.decode(key).ok()?;
    let (length, said) = key.split_first_chunk::<4>()?;
    let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
    said.get(..length).filter(|said| *said == kind.as_bytes())?;
    Some(format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(key))))
}

impl SshKeys for Ed25519SshKeys {
    fn generate(&self, comment: &str) -> SshKeyPair {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let public = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let private = seed.iter().map(|b| format!("{b:02x}")).collect();
        SshKeyPair { public: openssh_public(&public, comment), private }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::ssh_keys_contract!(Ed25519SshKeys);

    #[test]
    fn writes_base64_as_openssh_does() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn makes_a_fingerprint_as_ssh_keygen_does() {
        use weft_testkit::ssh_server::{OWNERS_KEY, OWNERS_PRINT};
        let (kind, key) = OWNERS_KEY.split_once(' ').unwrap();
        assert_eq!(ssh_fingerprint(kind, key).as_deref(), Some(OWNERS_PRINT));
        assert_eq!(ssh_fingerprint("ssh-rsa", key), None);
        assert_eq!(ssh_fingerprint("ssh-ed25519", "not base64!"), None);
        assert_eq!(ssh_fingerprint("ssh-ed25519", "AAAA"), None);
    }

    #[test]
    fn writes_the_rfc_8032_test_key_as_ssh_keygen_would() {
        // RFC 8032, test 1: this seed's public key is d75a9801….
        let seed: Vec<u8> = (0..32)
            .map(|i| {
                u8::from_str_radix(
                    &"9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"[i * 2..i * 2 + 2],
                    16,
                )
                .unwrap()
            })
            .collect();
        let public = SigningKey::from_bytes(&seed.try_into().unwrap()).verifying_key().to_bytes();
        assert_eq!(
            openssh_public(&public, "test"),
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAINdamAGCsQq31Uv+08lkBzoO4XLz2qYjJa8CGmj3B1Ea test"
        );
    }
}

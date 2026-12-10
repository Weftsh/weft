//! SSH key pairs for tests: well formed, different every time, and no use to anyone.

use std::sync::atomic::{AtomicU64, Ordering};

use weft_ports::{SshKeyPair, SshKeys};

#[derive(Debug, Default)]
pub struct TestSshKeys {
    next: AtomicU64,
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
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

/// The base64 blob of the public half of the `n`th key: `n` at its start and its end, so two keys differ where a
/// person tells them apart, by the end the activity log shows.
fn public_blob(n: u64) -> String {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&n.to_be_bytes());
    key[24..].copy_from_slice(&n.to_be_bytes());
    let mut blob = Vec::new();
    blob.extend_from_slice(&11u32.to_be_bytes());
    blob.extend_from_slice(b"ssh-ed25519");
    blob.extend_from_slice(&32u32.to_be_bytes());
    blob.extend_from_slice(&key);
    base64(&blob)
}

/// The base64 blob of the public half that goes with a private key `TestSshKeys` made, as a server holding
/// that public half in `authorized_keys` would match it.
pub(crate) fn public_of(private: &str) -> Option<String> {
    private.strip_prefix("test-private-key-")?.parse().ok().map(public_blob)
}

impl SshKeys for TestSshKeys {
    fn generate(&self, comment: &str) -> SshKeyPair {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        SshKeyPair {
            public: format!("ssh-ed25519 {} {comment}", public_blob(n)),
            private: format!("test-private-key-{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::ssh_keys_contract!(TestSshKeys::default());
}

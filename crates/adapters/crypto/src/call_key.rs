//! A server's call key (decision 0181): made once in its data directory by its agent, never shown to an app or kept
//! anywhere else, it signs every call the agent makes to the control plane, which binds its public half to the server
//! and admits the server's calls only when they are signed with it.

use std::path::Path;

use weft_ports::Signer;

use crate::ed25519::Ed25519Signer;
use crate::identity::kept_signer;

/// What the key is derived for, so the same bytes never sign an app's identity header or a router's certificate.
const PURPOSE: &[u8] = b"weft agent call v1";

pub struct CallKey {
    signer: Ed25519Signer,
}

impl std::fmt::Debug for CallKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallKey").field("public_key", &self.signer.public_key()).finish_non_exhaustive()
    }
}

impl CallKey {
    /// The key kept at `path`, made there first if there is none, as the identity key is.
    pub fn kept_at(path: &Path) -> std::io::Result<Self> {
        Ok(Self { signer: kept_signer(path, PURPOSE)? })
    }
}

impl Signer for CallKey {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.signer.sign(message)
    }

    /// The public half, as a call carries it and the control plane binds it: `ed25519:<hex>`.
    fn public_key(&self) -> String {
        self.signer.public_key()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use weft_domain::call_key::Call;
    use weft_ports::SignatureCheck as _;

    use super::*;
    use crate::{Ed25519Check, IdentityKey, RouterKey};

    fn call(path: &str) -> Vec<u8> {
        let body_sha256 = crate::sha256_hex(b"{}");
        let authorization = "Bearer wsa1.server";
        Call { method: "POST", path, at_ms: 1_700_000_000_000, body_sha256: &body_sha256, authorization }
            .message()
    }

    #[test]
    fn is_made_once_for_its_owner_alone_and_kept() {
        let dir = weft_testkit::TempDir::new("call-key");
        let path = dir.path().join("data").join("call-key");
        let first = CallKey::kept_at(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "nobody but its owner reads it");
        assert_eq!(
            first.public_key(),
            CallKey::kept_at(&path).unwrap().public_key(),
            "the same after a restart"
        );
        assert!(first.public_key().starts_with("ed25519:") && first.public_key().len() == 8 + 64);
    }

    #[test]
    fn signs_a_call_only_its_own_public_half_checks() {
        let dir = weft_testkit::TempDir::new("call-key-signs");
        let key = CallKey::kept_at(&dir.path().join("a")).unwrap();
        let other = CallKey::kept_at(&dir.path().join("b")).unwrap();
        let signature = key.sign(&call("/v1/agent/claim"));
        assert!(Ed25519Check.verify(&key.public_key(), &call("/v1/agent/claim"), &signature));
        assert!(!Ed25519Check.verify(&key.public_key(), &call("/v1/agent/logs"), &signature), "another call");
        assert!(
            !Ed25519Check.verify(&other.public_key(), &call("/v1/agent/claim"), &signature),
            "another key"
        );
    }

    #[test]
    fn is_neither_the_identity_nor_the_router_key_from_the_same_file() {
        let dir = weft_testkit::TempDir::new("call-key-purpose");
        let path = dir.path().join("key");
        let key = CallKey::kept_at(&path).unwrap().public_key();
        assert_ne!(key, IdentityKey::kept_at(&path).unwrap().public_key());
        assert_ne!(key, RouterKey::kept_at(&path).unwrap().public_key());
    }

    #[test]
    fn refuses_a_file_that_holds_no_key() {
        let dir = weft_testkit::TempDir::new("call-key-bad");
        let path = dir.path().join("call-key");
        std::fs::write(&path, "not a key").unwrap();
        let error = CallKey::kept_at(&path).unwrap_err();
        assert!(error.to_string().contains("does not hold a key"), "{error}");
    }
}

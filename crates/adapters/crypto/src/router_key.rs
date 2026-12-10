//! A server's router key (decision 0167): made once in its data directory, beside its identity key and never shown to
//! an app, by whichever of the agent and the router needs it first. Its router proves itself with it to the team's
//! other routers, and knows them by theirs, in a TLS connection whose certificates both ends pin to those keys: the
//! certificate is self-signed for the name the channel is asked for, and only the key in it counts.

use std::path::Path;

use weft_ports::Signer as _;

use crate::ed25519::{Ed25519Signer, unhex};
use crate::identity::kept_signer;

/// What the key is derived for, so the same bytes never sign an app's identity header.
const PURPOSE: &[u8] = b"weft router channel v1";

/// An Ed25519 private key in PKCS #8 (RFC 8410), the seed following this prefix.
const PKCS8_PREFIX: [u8; 16] =
    [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];

/// An Ed25519 public key as X.509's SubjectPublicKeyInfo (RFC 8410), the key following this prefix.
const SPKI_PREFIX: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];

#[derive(Clone)]
pub struct RouterKey {
    signer: Ed25519Signer,
}

impl std::fmt::Debug for RouterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterKey").field("public_key", &self.public_key()).finish_non_exhaustive()
    }
}

/// What a router presents in the channel: a certificate it signed itself, and its private key, each DER-encoded.
pub struct ChannelCertificate {
    pub certificate: Vec<u8>,
    pub private_key: Vec<u8>,
}

impl std::fmt::Debug for ChannelCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelCertificate")
            .field("certificate", &self.certificate.len())
            .finish_non_exhaustive()
    }
}

impl RouterKey {
    /// The key kept at `path`, made there first if there is none, as the identity key is.
    pub fn kept_at(path: &Path) -> std::io::Result<Self> {
        Ok(Self { signer: kept_signer(path, PURPOSE)? })
    }

    /// The public half, as the agent reports it and routing tables name it: `ed25519:<hex>`.
    #[must_use]
    pub fn public_key(&self) -> String {
        self.signer.public_key()
    }

    /// `message` signed with this key, which `RouterKey::signed` checks against its public half: what a router says
    /// to another outside the channel, such as the visitor a PROXY header names.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.signer.sign(message)
    }

    /// Whether `signature` is `message` signed with the router key whose public half is `public_key` (`ed25519:<hex>`).
    #[must_use]
    pub fn signed(public_key: &str, message: &[u8], signature: &[u8]) -> bool {
        weft_ports::SignatureCheck::verify(&crate::Ed25519Check, public_key, message, signature)
    }

    /// A certificate for `name` holding this key, signed with it.
    pub fn certificate(&self, name: &str) -> Result<ChannelCertificate, String> {
        let private_key = [PKCS8_PREFIX.as_slice(), &self.signer.seed_bytes()].concat();
        let pair = rcgen::KeyPair::try_from(private_key.as_slice()).map_err(|e| e.to_string())?;
        let params = rcgen::CertificateParams::new(vec![name.to_owned()]).map_err(|e| e.to_string())?;
        let certificate = params.self_signed(&pair).map_err(|e| e.to_string())?;
        Ok(ChannelCertificate { certificate: certificate.der().to_vec(), private_key })
    }
}

/// The SubjectPublicKeyInfo a certificate holding `public_key` (`ed25519:<hex>`) carries, which a router pins another
/// to; none for a key written any other way.
#[must_use]
pub fn ed25519_spki(public_key: &str) -> Option<Vec<u8>> {
    let key: [u8; 32] = unhex(public_key.strip_prefix("ed25519:")?)?;
    Some([SPKI_PREFIX.as_slice(), &key].concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IdentityKey;

    #[test]
    fn is_kept_and_signs_a_certificate_holding_its_own_public_half() {
        let dir = weft_testkit::TempDir::new("router-key");
        let path = dir.path().join("router-key");
        let key = RouterKey::kept_at(&path).unwrap();
        assert_eq!(key.public_key(), RouterKey::kept_at(&path).unwrap().public_key());
        let made = key.certificate("hop.weft.internal").unwrap();
        let spki = ed25519_spki(&key.public_key()).unwrap();
        assert!(made.certificate.windows(spki.len()).any(|w| w == spki), "the certificate holds the key");
        assert!(made.certificate.windows(17).any(|w| w == b"hop.weft.internal"), "and the name");
        assert_eq!(made.private_key.len(), 48);
    }

    #[test]
    fn signs_what_only_its_own_public_half_checks() {
        let dir = weft_testkit::TempDir::new("router-key-signs");
        let key = RouterKey::kept_at(&dir.path().join("a")).unwrap();
        let other = RouterKey::kept_at(&dir.path().join("b")).unwrap();
        let signature = key.sign(b"visitor 198.51.100.7");
        assert!(RouterKey::signed(&key.public_key(), b"visitor 198.51.100.7", &signature));
        assert!(
            !RouterKey::signed(&key.public_key(), b"visitor 198.51.100.8", &signature),
            "another message"
        );
        assert!(!RouterKey::signed(&other.public_key(), b"visitor 198.51.100.7", &signature), "another key");
        assert!(!RouterKey::signed("ed25519:abcd", b"visitor 198.51.100.7", &signature), "no key at all");
    }

    #[test]
    fn is_not_the_identity_key_from_the_same_file() {
        let dir = weft_testkit::TempDir::new("router-key-purpose");
        let path = dir.path().join("key");
        let identity = weft_ports::Signer::public_key(&IdentityKey::kept_at(&path).unwrap());
        assert_ne!(RouterKey::kept_at(&path).unwrap().public_key(), identity);
    }

    #[test]
    fn pins_only_a_key_written_as_routing_tables_write_it() {
        assert_eq!(ed25519_spki(&format!("ed25519:{}", "ab".repeat(32))).map(|spki| spki.len()), Some(44));
        assert_eq!(ed25519_spki(&"ab".repeat(32)), None);
        assert_eq!(ed25519_spki("ed25519:abcd"), None);
        assert_eq!(ed25519_spki(&format!("ed25519:{}", "zz".repeat(32))), None);
    }
}

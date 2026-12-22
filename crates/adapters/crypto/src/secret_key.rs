//! The control plane's secret key, read once from its 64 hexadecimal characters into the 32 bytes they write. Every key
//! made from it is made from this, never from the text: `FF` and `ff` are one key to what decodes them and two to what
//! hashes them, so a key put back in capitals opened every value while it refused every server and app.

use sha2::{Digest, Sha256};
use weft_ports::KeyId;

use crate::ed25519::{hex, unhex};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error(
        "WEFT_SECRET_KEY must be 64 hexadecimal characters (32 bytes): make one with `openssl rand -hex 32`"
    )]
    Malformed,
}

/// What a key id is made for, so it is never the same bytes as anything the key derives.
const ID_PURPOSE: &[u8] = b"weft secret key id v1";

#[derive(Clone)]
pub struct SecretKey {
    bytes: [u8; 32],
    id: KeyId,
    /// The key as its operator wrote it, when that is not in lower case, as `openssl rand -hex 32` writes it.
    written: Option<String>,
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SecretKey {{ id: {}, key: <hidden> }}", self.id)
    }
}

impl SecretKey {
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        let text = text.trim();
        let bytes: [u8; 32] = unhex(text).ok_or(KeyError::Malformed)?;
        let digest = Sha256::new().chain_update(ID_PURPOSE).chain_update(bytes).finalize();
        let id = KeyId::parse(&hex(digest.get(..4).unwrap_or_default())).ok_or(KeyError::Malformed)?;
        let written = (hex(&bytes) != text).then(|| text.to_owned());
        Ok(Self { bytes, id, written })
    }

    /// The key's id: the first four bytes of a SHA-256 of it, in hexadecimal. Four bytes say which of two or three keys
    /// made something, and a hash of a 256-bit key gives nothing towards it.
    pub fn id(&self) -> &KeyId {
        &self.id
    }

    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// The key in lower-case hexadecimal, which the keys that sign servers' and apps' keys have always been hashed from.
    pub(crate) fn text(&self) -> String {
        hex(&self.bytes)
    }

    /// The key as written, when that is another text: keys were once hashed from it.
    pub(crate) fn written(&self) -> Option<&str> {
        self.written.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use weft_ports::{MessageAuth, Sealer, Signer};

    use super::*;
    use crate::{Ed25519Signer, HmacSha256, XChaChaSealer};

    const KEY: &str = "00ab02030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1eff";

    #[test]
    fn names_each_key_by_an_id_that_holds_nothing_of_it() {
        let key = SecretKey::parse(KEY).unwrap();
        assert_eq!(
            key.id(),
            SecretKey::parse(&format!(" {KEY}\n")).unwrap().id(),
            "the same key, the same id"
        );
        assert_eq!(key.id().as_str().len(), 8);
        assert_ne!(key.id(), SecretKey::parse(&"ff".repeat(32)).unwrap().id());
        assert!(!KEY.contains(key.id().as_str()), "{}", key.id());
        assert!(!format!("{key:?}").contains(&KEY[..8]), "{key:?}");
    }

    #[test]
    fn refuses_a_key_that_is_not_32_bytes_of_hex() {
        for key in ["", "abcd", &"zz".repeat(32), &"00".repeat(31), &"00".repeat(33)] {
            assert_eq!(SecretKey::parse(key).unwrap_err(), KeyError::Malformed, "{key}");
        }
    }

    /// A server installed while the key was configured in capitals holds a key hashed from them: it is still taken
    /// while the key stays written so, and nothing is signed that way again.
    #[test]
    fn still_takes_what_a_key_written_in_capitals_signed_before() {
        let capitals = KEY.to_uppercase();
        let before = HmacSha256::derived_from(&capitals, "servers").sign(b"srv_1");
        let key = SecretKey::parse(&capitals).unwrap();
        let now = HmacSha256::of(&key, "servers");
        assert!(now.verify(b"srv_1", &before));
        assert!(!now.verify(b"srv_2", &before));
        assert_ne!(now.sign(b"srv_1"), before);
        let lower = HmacSha256::of(&SecretKey::parse(KEY).unwrap(), "servers");
        assert!(!lower.verify(b"srv_1", &before), "nobody wrote it in capitals here");
    }

    /// However its letters are cased, one key is one key to everything made from it, and the one it always was.
    #[test]
    fn is_one_key_however_its_letters_are_cased() {
        let key = SecretKey::parse(KEY).unwrap();
        let servers = HmacSha256::derived_from(KEY, "servers").sign(b"srv_1");
        let sealed = XChaChaSealer::under(&key).seal("value", "here");
        let mixed: String = KEY
            .chars()
            .enumerate()
            .map(|(n, c)| if n % 3 == 0 { c.to_ascii_uppercase() } else { c })
            .collect();
        for cased in [KEY.to_owned(), KEY.to_uppercase(), mixed] {
            let cased = SecretKey::parse(&cased).unwrap();
            assert_eq!(cased.id(), key.id());
            assert_eq!(HmacSha256::of(&cased, "servers").sign(b"srv_1"), servers);
            assert_eq!(XChaChaSealer::under(&cased).open(&sealed, "here").unwrap(), "value");
            let (signer, same) = (Ed25519Signer::derived_from(&key), Ed25519Signer::derived_from(&cased));
            assert_eq!(signer.public_key(), same.public_key());
        }
    }
}

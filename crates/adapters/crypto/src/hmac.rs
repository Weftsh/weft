//! HMAC-SHA256: how GitHub signs webhook deliveries (`X-Hub-Signature-256`).

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use weft_ports::MessageAuth;

pub struct HmacSha256 {
    key: Vec<u8>,
}

impl std::fmt::Debug for HmacSha256 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HmacSha256 { key: <hidden> }")
    }
}

impl HmacSha256 {
    pub fn new(secret: &str) -> Self {
        Self { key: secret.as_bytes().to_vec() }
    }

    /// HMAC takes a key of any length, so this never fails; `None` keeps that promise out of a panic.
    fn mac(&self) -> Option<Hmac<Sha256>> {
        Hmac::<Sha256>::new_from_slice(&self.key).ok()
    }
}

impl MessageAuth for HmacSha256 {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.mac().map_or_else(Vec::new, |mut mac| {
            mac.update(message);
            mac.finalize().into_bytes().to_vec()
        })
    }

    fn verify(&self, message: &[u8], tag: &[u8]) -> bool {
        self.mac().is_some_and(|mut mac| {
            mac.update(message);
            // Constant time, whatever the tag.
            mac.verify_slice(tag).is_ok()
        })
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
    fn never_shows_its_key() {
        assert!(!format!("{:?}", HmacSha256::new("hunter2")).contains("hunter2"));
    }
}

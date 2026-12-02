//! A message authenticator for tests: an FNV-1a checksum over secret and message. It passes the
//! `MessageAuth` contract and is NOT secure; it does not even take constant time.

use weft_ports::MessageAuth;

use crate::sealer::checksum;

#[derive(Debug, Clone)]
pub struct TestMessageAuth {
    secret: String,
}

impl TestMessageAuth {
    pub fn new(secret: &str) -> Self {
        Self { secret: secret.to_owned() }
    }
}

impl MessageAuth for TestMessageAuth {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        checksum(&[self.secret.as_bytes(), message]).to_le_bytes().to_vec()
    }

    fn verify(&self, message: &[u8], tag: &[u8]) -> bool {
        self.sign(message) == tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::message_auth_contract!(TestMessageAuth::new);
}

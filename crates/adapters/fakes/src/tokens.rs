//! Tokens for tests: predictable, and NOT secret. The digest is an FNV-1a checksum.

use std::sync::atomic::{AtomicU64, Ordering};

use weft_ports::Tokens;

use crate::sealer::checksum;

#[derive(Debug, Default)]
pub struct TestTokens {
    next: AtomicU64,
}

impl Tokens for TestTokens {
    fn issue(&self) -> String {
        format!("wbt_test_token_{:06}", self.next.fetch_add(1, Ordering::Relaxed))
    }

    fn digest(&self, token: &str) -> String {
        format!("fnv:{:016x}", checksum(&[token.as_bytes()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tokens_contract!(TestTokens::default());
}

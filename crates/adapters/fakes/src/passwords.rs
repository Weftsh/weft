//! Passwords for tests: digests made at once, and NOT secret. The digest is an FNV-1a checksum beside its salt.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use weft_ports::{NoDigest, NotADigest, PasswordDigest, Passwords};

use crate::sealer::checksum;

const MADE_HERE: &str = "test-digest$";

/// Counts the checks it is asked for.
#[derive(Debug, Default)]
pub struct TestPasswords {
    next: AtomicU64,
    checks: AtomicUsize,
}

impl TestPasswords {
    /// How often a password was checked against a digest.
    pub fn checks(&self) -> usize {
        self.checks.load(Ordering::Relaxed)
    }
}

fn written(salt: &str, password: &str) -> String {
    format!("{MADE_HERE}{salt}${:016x}", checksum(&[salt.as_bytes(), password.as_bytes()]))
}

impl Passwords for TestPasswords {
    fn digest(&self, password: &str) -> Result<PasswordDigest, NoDigest> {
        let salt = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        Ok(PasswordDigest::read_by_its_adapter(written(&salt, password)))
    }

    fn read(&self, text: &str) -> Result<PasswordDigest, NotADigest> {
        text.strip_prefix(MADE_HERE).and_then(|rest| rest.split_once('$')).ok_or(NotADigest)?;
        Ok(PasswordDigest::read_by_its_adapter(text.to_owned()))
    }

    fn is(&self, password: &str, digest: &PasswordDigest) -> bool {
        self.checks.fetch_add(1, Ordering::Relaxed);
        let salt = digest.as_str().strip_prefix(MADE_HERE).and_then(|rest| rest.split_once('$'));
        salt.is_some_and(|(salt, _)| written(salt, password) == digest.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::passwords_contract!(TestPasswords::default());
}

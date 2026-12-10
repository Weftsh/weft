//! A sealer for tests: it passes the `Sealer` contract without cryptography, so it is NOT secure. The value
//! is masked (never stored in the clear), each seal carries a counter (so two seals differ), and an FNV-1a
//! checksum over counter, context and masked bytes catches any change of a byte, or another context. One made
//! `under` a key mixes the key into the checksum, so it opens only what a sealer under the same key sealed.

use std::sync::atomic::{AtomicU64, Ordering};

use weft_ports::{OpenError, Sealer};

#[derive(Debug, Default)]
pub struct TestSealer {
    counter: AtomicU64,
    key: String,
}

impl TestSealer {
    /// A sealer under `key`: what it seals opens under no other key, as one under another `WEFT_SECRET_KEY`.
    pub fn under(key: &str) -> Self {
        Self { counter: AtomicU64::new(0), key: key.to_owned() }
    }
}

fn mask(bytes: &[u8], counter: u64) -> Vec<u8> {
    bytes
        .iter()
        .enumerate()
        .map(|(i, byte)| byte ^ 0xA5 ^ (counter as u8) ^ (i as u8).wrapping_mul(31))
        .collect()
}

/// FNV-1a: changing any one byte of its input changes the result, since every step is a bijection.
pub(crate) fn checksum(parts: &[&[u8]]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.iter().chain(&(part.len() as u64).to_le_bytes()) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

impl Sealer for TestSealer {
    fn seal(&self, value: &str, context: &str) -> Vec<u8> {
        let counter = self.counter.fetch_add(1, Ordering::Relaxed);
        let masked = mask(value.as_bytes(), counter);
        let sum = checksum(&[self.key.as_bytes(), &counter.to_le_bytes(), context.as_bytes(), &masked]);
        [counter.to_le_bytes().as_slice(), &masked, &sum.to_le_bytes()].concat()
    }

    fn open(&self, sealed: &[u8], context: &str) -> Result<String, OpenError> {
        let (counter, rest) = sealed.split_first_chunk::<8>().ok_or(OpenError)?;
        let (masked, sum) = rest.split_last_chunk::<8>().ok_or(OpenError)?;
        if checksum(&[self.key.as_bytes(), counter, context.as_bytes(), masked]) != u64::from_le_bytes(*sum) {
            return Err(OpenError);
        }
        String::from_utf8(mask(masked, u64::from_le_bytes(*counter))).map_err(|_| OpenError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::sealer_contract!(TestSealer::default());

    #[test]
    fn opens_only_what_was_sealed_under_its_key() {
        let sealed = TestSealer::under("one").seal("secret", "prj_1/KEY");
        assert_eq!(TestSealer::under("two").open(&sealed, "prj_1/KEY"), Err(OpenError));
        assert_eq!(TestSealer::under("one").open(&sealed, "prj_1/KEY").unwrap(), "secret");
    }
}

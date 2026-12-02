//! The ports that only the operating system can answer.

use std::time::{SystemTime, UNIX_EPOCH};

use weft_domain::Timestamp;
use weft_ports::{Clock, Ids};

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        Timestamp::from_millis(u64::try_from(millis).unwrap_or(u64::MAX))
    }
}

/// Ids with 80 random bits in lowercase base32: `prj_k3vq9x2m7d4ha8nf`. Unguessable, so an id in a URL
/// reveals nothing about how many others exist.
#[derive(Debug, Clone, Copy, Default)]
pub struct RandomIds;

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

impl Ids for RandomIds {
    fn next(&self, prefix: &str) -> String {
        let mut bytes = [0u8; 10];
        // The OS random source failing is unrecoverable; fall back to the clock rather than panic, and still
        // differ per call through the time's low bits.
        if getrandom::fill(&mut bytes).is_err() {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            bytes.copy_from_slice(&nanos.to_le_bytes()[..10]);
        }
        let mut bits: u128 = 0;
        for byte in bytes {
            bits = (bits << 8) | u128::from(byte);
        }
        let suffix: String = (0..16)
            .map(|i| {
                let index = usize::try_from((bits >> (i * 5)) & 31).unwrap_or(0);
                char::from(ALPHABET.get(index).copied().unwrap_or(b'0'))
            })
            .collect();
        format!("{prefix}_{suffix}")
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::ProjectId;

    use super::*;

    #[test]
    fn makes_valid_ids_that_do_not_repeat() {
        let ids: Vec<String> = (0..100).map(|_| RandomIds.next("prj")).collect();
        assert!(ids.iter().all(|id| ProjectId::parse(id).is_ok() && id.len() == 20), "{ids:?}");
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
    }

    #[test]
    fn reads_a_plausible_wall_clock() {
        assert!(SystemClock.now().as_millis() > 1_700_000_000_000);
    }
}

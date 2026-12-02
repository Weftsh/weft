//! Idempotency keys on writes (decision 0031): what a key may look like, and how long an answer is kept for
//! a retry. How two requests with one key are kept from both running is `specs/tla/Idempotency.tla`.

use std::time::Duration;

/// How long a key's answer is kept: a retry within this replays it, one after runs as a new request.
pub const KEY_KEPT_FOR: Duration = Duration::from_secs(24 * 3600);

/// Why a key was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an idempotency key: 1 to 255 visible ASCII characters, such as a UUID")]
pub struct IdempotencyKeyError(pub String);

/// Whether `key` may be an idempotency key: 1 to 255 visible ASCII characters.
pub fn check_idempotency_key(key: &str) -> Result<(), IdempotencyKeyError> {
    if (1..=255).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()) {
        Ok(())
    } else {
        Err(IdempotencyKeyError(key.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_uuid_and_refuses_what_a_header_could_not_carry_whole() {
        assert_eq!(check_idempotency_key("6f1c2b0e-8d3a-4c55-9a77-0b2f8e1d4c3a"), Ok(()));
        assert_eq!(check_idempotency_key("deploy-42"), Ok(()));
        for bad in ["", "two words", "tab\there", "é", &"k".repeat(256)] {
            assert!(check_idempotency_key(bad).is_err(), "{bad:?}");
        }
    }
}

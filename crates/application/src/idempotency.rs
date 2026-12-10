//! Writes sent with an idempotency key happen once (decision 0031, `specs/tla/Idempotency.tla`): the first
//! request with a key runs and its answer is kept, sealed, for a day; a retry with the same request gets that
//! answer back; one still in flight, or with another request under the same key, is refused.

use weft_domain::{IdempotencyKeyError, KEY_KEPT_FOR, check_idempotency_key};
use weft_ports::{Clock, IdempotencyStore, IdempotencyStoreError, Sealer, Taken};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdempotencyError {
    #[error("{0}")]
    Key(#[from] IdempotencyKeyError),
    #[error("the answer kept under this idempotency key does not open: was WEFT_SECRET_KEY changed?")]
    Unreadable,
    #[error("{0}")]
    Store(#[from] IdempotencyStoreError),
}

/// What a request with a key does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Begun {
    /// It has the key: run it, then `finish`.
    Run,
    /// The same request was answered under this key: give that answer again.
    Replay { status: u16, body: String },
    /// Another request has the key and has not answered.
    Busy,
    /// The key was used for another request.
    Mismatch,
}

#[derive(Debug)]
pub struct Idempotency<'a, S, X: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub clock: &'a C,
}

/// What a kept answer is sealed to: opening it for another key or caller fails.
pub(crate) fn context(scope: &str, key: &str) -> String {
    format!("idempotency/{scope}/{key}")
}

impl<S: IdempotencyStore, X: Sealer + ?Sized, C: Clock + ?Sized> Idempotency<'_, S, X, C> {
    /// Takes `key` for the caller `scope` for a request whose fingerprint is `fingerprint`.
    pub async fn begin(&self, scope: &str, key: &str, fingerprint: &str) -> Result<Begun, IdempotencyError> {
        check_idempotency_key(key)?;
        let now = self.clock.now();
        let expired_before = now.minus(KEY_KEPT_FOR);
        Ok(match self.store.take(scope, key, fingerprint, now, expired_before).await? {
            Taken::Fresh => Begun::Run,
            Taken::InFlight => Begun::Busy,
            Taken::Answered { fingerprint: first, .. } if first != fingerprint => Begun::Mismatch,
            Taken::Answered { status, sealed_body, .. } => {
                let body = self
                    .sealer
                    .open(&sealed_body, &context(scope, key))
                    .map_err(|_| IdempotencyError::Unreadable)?;
                Begun::Replay { status, body }
            }
        })
    }

    /// Records what the request that has `key` answered. An answer of the control plane's own failure (5xx)
    /// gives the key back instead, so a retry runs: such a request changed nothing.
    pub async fn finish(
        &self,
        scope: &str,
        key: &str,
        status: u16,
        body: &str,
    ) -> Result<(), IdempotencyError> {
        if status >= 500 {
            self.store.give_back(scope, key).await?;
        } else {
            self.store.answer(scope, key, status, self.sealer.seal(body, &context(scope, key))).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "idempotency_tests.rs"]
mod tests;

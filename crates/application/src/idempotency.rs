//! Writes sent with an idempotency key happen once (decision 0031, `specs/tla/Idempotency.tla`): the first
//! request with a key runs and its answer is kept, sealed, for a day; a retry with the same request gets that
//! answer back; one still in flight, or with another request under the same key, is refused. One that was refused and
//! changed nothing leaves the key free, so what stood in its way can be put right. What a request asked is
//! kept as a fingerprint only the control plane can make: a request may hold a secret short enough to guess, and a
//! plain digest of it in a stolen copy of the store would say when a guess is right.

use weft_domain::{IdempotencyKeyError, IdempotencyScope, KEY_KEPT_FOR, base64url, check_idempotency_key};
use weft_ports::{Clock, IdempotencyStore, IdempotencyStoreError, MessageAuth, Sealer, Taken};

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

/// How far a request got with the write that must not be done twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Wrote {
    /// It never began one.
    Nothing,
    /// It began one, which has not said that it is done: refused, or failed, perhaps after it changed something.
    Begun,
    Done,
}

#[derive(Debug)]
pub struct Idempotency<'a, S, X: ?Sized, C: ?Sized, A: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub clock: &'a C,
    /// Makes and checks the fingerprints, under a key derived from the secret key.
    pub fingerprints: &'a A,
}

/// What a kept answer is sealed to: opening it for another key or caller fails.
pub(crate) fn context(scope: &str, key: &str) -> String {
    format!("idempotency/{scope}/{key}")
}

impl<S, X, C, A> Idempotency<'_, S, X, C, A>
where
    S: IdempotencyStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    A: MessageAuth + ?Sized,
{
    /// Takes `key` for the caller `scope`, for the request `asked` says in full.
    pub async fn begin(
        &self,
        scope: &IdempotencyScope,
        key: &str,
        asked: &[u8],
    ) -> Result<Begun, IdempotencyError> {
        let scope = scope.as_str();
        let fingerprint = base64url::encode(&self.fingerprints.sign(asked));
        check_idempotency_key(key)?;
        let now = self.clock.now();
        let expired_before = now.minus(KEY_KEPT_FOR);
        Ok(match self.store.take(scope, key, &fingerprint, now, expired_before).await? {
            Taken::Fresh => Begun::Run,
            Taken::InFlight => Begun::Busy,
            // Checked rather than compared: while the secret key changes, either key may have made it (decision 0176).
            // One that no key held made is another request's as far as anyone can tell, and never runs.
            Taken::Answered { fingerprint: first, .. }
                if !base64url::decode(&first)
                    .is_some_and(|first| self.fingerprints.verify(asked, &first)) =>
            {
                Begun::Mismatch
            }
            Taken::Answered { status, sealed_body, .. } => {
                let body = self
                    .sealer
                    .open(&sealed_body, &context(scope, key))
                    .map_err(|_| IdempotencyError::Unreadable)?;
                Begun::Replay { status, body }
            }
        })
    }

    /// Records what the request that has `key` answered, for a retry to be given, or gives the key back, for a retry to
    /// run. A refusal (4xx) changed nothing, unless its write was `Done`: it is given back, since what it was refused
    /// for (no card, a name with a typo) may be put right in a minute, where a kept refusal would last the day. So is
    /// one the control plane failed (5xx) before its write. One that failed once it had begun may have changed
    /// something, whatever it said of itself: its key stays in flight, as a request's does that was cut off, and a
    /// retry is told to look first.
    pub async fn finish(
        &self,
        scope: &IdempotencyScope,
        key: &str,
        status: u16,
        body: &str,
        wrote: Wrote,
    ) -> Result<(), IdempotencyError> {
        let scope = scope.as_str();
        match (status, wrote) {
            (500.., Wrote::Begun | Wrote::Done) => {}
            (500.., Wrote::Nothing) | (400..500, Wrote::Nothing | Wrote::Begun) => {
                self.store.give_back(scope, key).await?;
            }
            _ => self.store.answer(scope, key, status, self.sealer.seal(body, &context(scope, key))).await?,
        }
        Ok(())
    }

    /// Forgets every key past its day, whoever's: a caller that never comes back would otherwise leave its answers,
    /// some with a token shown once, for good. How many went.
    pub async fn forget_expired(&self) -> Result<u64, IdempotencyError> {
        Ok(self.store.forget_before(self.clock.now().minus(KEY_KEPT_FOR)).await?)
    }
}

#[cfg(test)]
#[path = "idempotency_tests.rs"]
mod tests;

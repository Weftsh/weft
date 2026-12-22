//! A change of `WEFT_SECRET_KEY` (decision 0176, `specs/tla/SecretKey.tla`): which key each sealed value is under,
//! and, once a control plane has switched, every value under the key before sealed again under the new one, where it
//! is kept, by a compare-and-set on the bytes read, so a value a person changed meanwhile keeps their change.

use weft_domain::WebhookEndpointId;
use weft_ports::{KeyId, SealedAt, SealedKind, SealedStoreError, SealedValue, SealedValues, Sealer};

use crate::key_ring::{KeyPhase, KeyRing};

/// How many values a pass reads at once.
const PAGE: usize = 100;

/// What a sealed value is bound to, as the use case that keeps it seals it: where it is sealed now, and where a
/// value from before may still be sealed (a cloud token from before accounts were a team's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub now: String,
    pub before: Option<String>,
}

impl Bound {
    pub fn of(at: &SealedAt) -> Self {
        let now = |now| Self { now, before: None };
        match at {
            SealedAt::Variable { project, name, .. } => now(crate::env_vars::context(project, name)),
            SealedAt::SshKey { server } => now(crate::connect::ssh_key_context(server)),
            SealedAt::CloudToken { team, kind } => Self {
                now: crate::clouds::token_context(team, *kind),
                before: crate::clouds::first_teams_old_context(team, *kind),
            },
            SealedAt::BucketSecret { team, place, access_key } => {
                now(crate::storage::secret_context(team, place, access_key))
            }
            SealedAt::ServicePassword { service, .. } => now(crate::marketplace::password_context(service)),
            SealedAt::BackupSecret { service, team, place, access_key } => {
                now(crate::marketplace::backup_secret_context(service, team, place, access_key))
            }
            SealedAt::Answer { scope, key } => now(crate::idempotency::context(scope, key)),
            SealedAt::WebhookSecret { team, endpoint } => match WebhookEndpointId::parse(endpoint) {
                Ok(id) => now(crate::webhooks::secret_context(team, &id)),
                // A corrupt id was never sealed: bind it where no secret opens.
                Err(_) => now(format!("team/{team}/webhook/{endpoint}")),
            },
        }
    }
}

/// How the values of one kind stand.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Under a key that stays.
    pub kept: usize,
    /// Under the key the change moves away from: its own while it accepts the next, the one before once switched.
    pub leaving: usize,
    /// Under no key it holds.
    pub unopenable: usize,
}

/// What one pass over a kind did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    /// Sealed again under the key it uses.
    pub resealed: usize,
    /// Changed or removed after the pass read it: left as it is, for the next pass.
    pub changed: usize,
    /// Under no key this control plane holds.
    pub unopenable: usize,
}

/// The sealed values of the kinds `values` keeps, and the keys to open and seal them under.
pub struct Rekey<'a, S: ?Sized, K: ?Sized> {
    pub values: &'a S,
    pub ring: &'a KeyRing<K>,
}

impl<S: ?Sized, K: ?Sized> std::fmt::Debug for Rekey<'_, S, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rekey").field("ring", self.ring).finish_non_exhaustive()
    }
}

impl<S: SealedValues + ?Sized, K: Sealer + ?Sized> Rekey<'_, S, K> {
    /// How the values of `kind` stand, read a page at a time.
    pub async fn tally(&self, kind: SealedKind) -> Result<Tally, SealedStoreError> {
        let mut tally = Tally::default();
        let mut after = None;
        loop {
            let page = self.values.sealed(kind, after.as_ref(), PAGE).await?;
            for value in &page {
                match self.open(value) {
                    Some((_, id, _)) if Some(id) == self.ring.leaving() => tally.leaving += 1,
                    Some(_) => tally.kept += 1,
                    None => tally.unopenable += 1,
                }
            }
            match page.last() {
                Some(last) if page.len() == PAGE => after = Some(last.at.clone()),
                _ => return Ok(tally),
            }
        }
    }

    /// Seals again every value of `kind` that is under the key before, or bound where it was sealed before. Only a
    /// switched control plane does: one still accepting would move values back under the key that is going.
    pub async fn pass(&self, kind: SealedKind) -> Result<Pass, SealedStoreError> {
        let mut pass = Pass::default();
        if self.ring.phase() != KeyPhase::Switched {
            return Ok(pass);
        }
        let mut after = None;
        loop {
            let page = self.values.sealed(kind, after.as_ref(), PAGE).await?;
            for value in &page {
                let Some((opened, id, bound_now)) = self.open(value) else {
                    pass.unopenable += 1;
                    continue;
                };
                if id == self.ring.using() && bound_now {
                    continue;
                }
                let again = self.ring.seal(&opened, &Bound::of(&value.at).now);
                if self.values.reseal(value, &again).await? {
                    pass.resealed += 1;
                } else {
                    pass.changed += 1;
                }
            }
            match page.last() {
                Some(last) if page.len() == PAGE => after = Some(last.at.clone()),
                _ => return Ok(pass),
            }
        }
    }

    /// The value, the key it is under, and whether it is bound where values are sealed now.
    fn open(&self, value: &SealedValue) -> Option<(String, &KeyId, bool)> {
        let bound = Bound::of(&value.at);
        if let Ok((opened, id)) = self.ring.open_keyed(&value.sealed, &bound.now) {
            return Some((opened, id, true));
        }
        let before = bound.before?;
        self.ring.open_keyed(&value.sealed, &before).ok().map(|(opened, id)| (opened, id, false))
    }
}

#[cfg(test)]
#[path = "rekey_tests.rs"]
mod tests;

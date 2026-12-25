//! Referral codes and attributions in memory (decision 0198).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::Duration;

use weft_domain::{GitHubLogin, Referral, ReferralCode, ReferralStanding, TeamId, Timestamp};
use weft_ports::{ReferralStore, ReferralStoreError};

use crate::lock;

#[derive(Debug, Default)]
struct Held {
    codes: BTreeMap<GitHubLogin, ReferralCode>,
    by_code: BTreeMap<String, GitHubLogin>,
    referrals: BTreeMap<String, Referral>,
    by_team: BTreeMap<TeamId, String>,
    /// The referrals whose credit is settled.
    settled: BTreeSet<String>,
    /// When each was last taken to be asked about.
    taken: BTreeMap<String, Timestamp>,
    takes_fail: bool,
}

/// Referral codes and attributed signups kept in memory.
#[derive(Debug, Default)]
pub struct MemoryReferrals(Mutex<Held>);

impl MemoryReferrals {
    /// Whether taking the waiting referrals fails from now on, as with the database away.
    pub fn takes_fail(&self, failing: bool) {
        lock(&self.0).takes_fail = failing;
    }
}

impl ReferralStore for MemoryReferrals {
    async fn code_for(&self, login: &GitHubLogin) -> Result<Option<ReferralCode>, ReferralStoreError> {
        Ok(lock(&self.0).codes.get(login).cloned())
    }

    async fn ensure_code(&self, code: &ReferralCode) -> Result<ReferralCode, ReferralStoreError> {
        let mut held = lock(&self.0);
        if let Some(existing) = held.codes.get(&code.login) {
            return Ok(existing.clone());
        }
        if held.by_code.contains_key(&code.code) {
            return Err(ReferralStoreError::Unavailable(format!(
                "referral code {} is already taken",
                code.code
            )));
        }
        held.by_code.insert(code.code.clone(), code.login.clone());
        held.codes.insert(code.login.clone(), code.clone());
        Ok(code.clone())
    }

    async fn by_code(&self, code: &str) -> Result<Option<ReferralCode>, ReferralStoreError> {
        let held = lock(&self.0);
        Ok(held.by_code.get(code).and_then(|login| held.codes.get(login).cloned()))
    }

    async fn attribute(&self, referral: Referral) -> Result<Referral, ReferralStoreError> {
        let mut held = lock(&self.0);
        if let Some(id) = held.by_team.get(&referral.referred_team) {
            return held.referrals.get(id).cloned().ok_or_else(|| {
                ReferralStoreError::Unavailable("by_team points at a missing referral".into())
            });
        }
        held.by_team.insert(referral.referred_team.clone(), referral.id.clone());
        held.referrals.insert(referral.id.clone(), referral.clone());
        Ok(referral)
    }

    async fn referral_for_team(&self, team: &TeamId) -> Result<Option<Referral>, ReferralStoreError> {
        let held = lock(&self.0);
        Ok(held.by_team.get(team).and_then(|id| held.referrals.get(id).cloned()))
    }

    async fn referrals_of(&self, referrer: &GitHubLogin) -> Result<Vec<Referral>, ReferralStoreError> {
        let mut listed: Vec<_> =
            lock(&self.0).referrals.values().filter(|r| &r.referrer == referrer).cloned().collect();
        listed.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(listed)
    }

    async fn take_waiting(
        &self,
        now: Timestamp,
        again_after: Duration,
        limit: usize,
    ) -> Result<Vec<Referral>, ReferralStoreError> {
        let mut held = lock(&self.0);
        if held.takes_fail {
            return Err(ReferralStoreError::Unavailable("a test has it fail".to_owned()));
        }
        let mut due: Vec<_> = held
            .referrals
            .values()
            .filter(|r| r.standing == ReferralStanding::Pending)
            .map(|r| (held.taken.get(&r.id).copied(), r.clone()))
            .filter(|(taken, _)| taken.is_none_or(|at| at.plus(again_after) <= now))
            .collect();
        // `None`, never taken, is the least.
        due.sort_by(|(a, x), (b, y)| (a, x.created_at, &x.id).cmp(&(b, y.created_at, &y.id)));
        due.truncate(limit);
        held.taken.extend(due.iter().map(|(_, r)| (r.id.clone(), now)));
        Ok(due.into_iter().map(|(_, referral)| referral).collect())
    }

    async fn settle_award(
        &self,
        id: &str,
        customer: &str,
        cents: u64,
        _at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        let mut held = lock(&self.0);
        let Held { referrals, settled, .. } = &mut *held;
        let Some(referral) = referrals.get_mut(id) else { return Ok(None) };
        if referral.standing == ReferralStanding::Pending && settled.insert(id.to_owned()) {
            referral.amount_cents = cents;
            referral.award_customer = Some(customer.to_owned());
        }
        Ok(Some(referral.clone()))
    }

    async fn move_award(
        &self,
        id: &str,
        from: &str,
        to: &str,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        let mut held = lock(&self.0);
        let Some(referral) = held.referrals.get_mut(id) else { return Ok(None) };
        if referral.standing == ReferralStanding::Pending && referral.credit_customer() == Some(from) {
            referral.award_moved_to = Some(to.to_owned());
        }
        Ok(Some(referral.clone()))
    }

    async fn mark_credited(
        &self,
        id: &str,
        stripe_balance_tx: &str,
        at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        let mut held = lock(&self.0);
        let Some(referral) = held.referrals.get_mut(id) else { return Ok(None) };
        if referral.standing != ReferralStanding::Pending {
            return Ok(None);
        }
        referral.standing = ReferralStanding::Credited;
        referral.stripe_balance_tx = Some(stripe_balance_tx.to_owned());
        referral.credited_at = Some(at);
        Ok(Some(referral.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::referral_store_contract!((MemoryReferrals::default(), ()));
}

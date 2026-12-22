//! Referral codes and attributions in memory (decision 0198).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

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
    /// The customer each referral's credit is asked for.
    asked: BTreeMap<String, String>,
    /// Whether the next credit is not marked (`fail_next_mark`).
    fails: bool,
}

/// Referral codes and attributed signups kept in memory.
#[derive(Debug, Default)]
pub struct MemoryReferrals(Mutex<Held>);

impl MemoryReferrals {
    /// The next credit is not marked, as when Postgres goes away between Stripe's answer and the write of it.
    pub fn fail_next_mark(&self) {
        lock(&self.0).fails = true;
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

    async fn settle_award(
        &self,
        id: &str,
        cents: u64,
        _at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        let mut held = lock(&self.0);
        let Held { referrals, settled, .. } = &mut *held;
        let Some(referral) = referrals.get_mut(id) else { return Ok(None) };
        if referral.standing == ReferralStanding::Pending && settled.insert(id.to_owned()) {
            referral.amount_cents = cents;
        }
        Ok(Some(referral.clone()))
    }

    async fn credit_to(
        &self,
        id: &str,
        customer: &str,
        gone: Option<&str>,
    ) -> Result<Option<String>, ReferralStoreError> {
        let mut held = lock(&self.0);
        let Held { referrals, asked, .. } = &mut *held;
        if referrals.get(id).is_none_or(|referral| referral.standing != ReferralStanding::Pending) {
            return Ok(None);
        }
        let kept = asked.entry(id.to_owned()).or_insert_with(|| customer.to_owned());
        if Some(kept.as_str()) == gone {
            customer.clone_into(kept);
        }
        Ok(Some(kept.clone()))
    }

    async fn mark_credited(
        &self,
        id: &str,
        stripe_balance_tx: &str,
        at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        let mut held = lock(&self.0);
        if std::mem::take(&mut held.fails) {
            return Err(ReferralStoreError::Unavailable("the credit could not be marked".to_owned()));
        }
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

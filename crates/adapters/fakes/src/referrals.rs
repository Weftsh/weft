//! Referral codes and attributions in memory (decision 0197).

use std::collections::BTreeMap;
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
}

/// Referral codes and attributed signups kept in memory.
#[derive(Debug, Default)]
pub struct MemoryReferrals(Mutex<Held>);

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
    use weft_domain::{GitHubLogin, Referral, ReferralCode, ReferralStanding, TeamId, Timestamp, mint_code};

    use super::*;

    fn login(s: &str) -> GitHubLogin {
        GitHubLogin::parse(s).unwrap()
    }

    #[test]
    fn attributes_once_per_team_and_credits_once() {
        let store = MemoryReferrals::default();
        let referrer = login("octocat");
        let referred = login("hubot");
        let code = ReferralCode {
            login: referrer.clone(),
            code: mint_code(b"wbt_test_token_000001xx"),
            created_at: Timestamp::from_millis(1),
        };
        weft_testkit::block_on(store.ensure_code(&code)).unwrap();
        let team = TeamId::own(&referred);
        let row = Referral {
            id: "rfr_1".into(),
            referrer: referrer.clone(),
            referred_team: team,
            referred_login: referred,
            code: code.code,
            standing: ReferralStanding::Pending,
            amount_cents: 500,
            stripe_balance_tx: None,
            created_at: Timestamp::from_millis(2),
            credited_at: None,
        };
        let first = weft_testkit::block_on(store.attribute(row.clone())).unwrap();
        let again = weft_testkit::block_on(store.attribute(Referral { id: "rfr_2".into(), ..row })).unwrap();
        assert_eq!(first.id, again.id);
        let credited =
            weft_testkit::block_on(store.mark_credited("rfr_1", "cbt_1", Timestamp::from_millis(3)))
                .unwrap()
                .unwrap();
        assert_eq!(credited.standing, ReferralStanding::Credited);
        assert!(
            weft_testkit::block_on(store.mark_credited("rfr_1", "cbt_2", Timestamp::from_millis(4)))
                .unwrap()
                .is_none()
        );
        assert_eq!(weft_testkit::block_on(store.referrals_of(&referrer)).unwrap().len(), 1);
    }
}

//! The referrals whose `invoice.paid` never arrived (decision 0198, `specs/tla/ReferralReward.tla`): every half minute a
//! few of those that still wait are asked about at Stripe, the oldest first, each once in about a day. A loop of its own,
//! as one referral may take as long as an event of Stripe's: the plans' quantities do not wait for it. Where it stands is
//! kept here, in memory: a control plane that starts again begins at the oldest. Several that run ask each on their own,
//! and beside the event's handling: the model has them give one credit.

use weft_application::{NotHandled, ReferralRound};
use weft_domain::billing::STRIPE_EVENT_WITHIN;

use crate::autoscaler::EVERY;
use crate::state::{AppState, Stores};
use crate::stripe_events::capture_credit;

/// Runs a pass every `EVERY` until the process stops.
pub async fn run<S: Stores>(state: AppState<S>) {
    let mut round = ReferralRound::default();
    loop {
        tokio::time::sleep(EVERY).await;
        pass(&state, &mut round).await;
    }
}

/// Asks about the referrals that are next in `round`, one after another, and says in the log what it could not do, in one
/// line for each reason. Nobody is asked about on a control plane that does not bill.
pub async fn pass<S: Stores>(state: &AppState<S>, round: &mut ReferralRound) {
    let Some(rewards) = state.referral_rewards() else { return };
    let waiting = match rewards.next_waiting(round).await {
        Ok(waiting) => waiting,
        Err(error) => {
            tracing::error!(%error, "the referrals that wait for their credit were not read");
            return;
        }
    };
    let mut failed: Vec<(NotHandled, usize)> = Vec::new();
    for referral in waiting {
        let looked = tokio::time::timeout(STRIPE_EVENT_WITHIN, rewards.look(&referral)).await;
        match looked.unwrap_or(Err(NotHandled::TookTooLong)) {
            Ok(Some(awarded)) => capture_credit(state, &awarded),
            Ok(None) => {}
            Err(why) => count(&mut failed, why),
        }
    }
    for (why, referrals) in failed {
        tracing::warn!(error = %said(why, referrals), "some referrals still wait for their credit");
    }
}

/// One more referral that failed for `why`.
fn count(failed: &mut Vec<(NotHandled, usize)>, why: NotHandled) {
    match failed.iter_mut().find(|(known, _)| *known == why) {
        Some((_, referrals)) => *referrals += 1,
        None => failed.push((why, 1)),
    }
}

/// What became of `referrals` of a pass, in Weft's words alone.
fn said(why: NotHandled, referrals: usize) -> String {
    let needs = match why {
        NotHandled::Refused => {
            ". If the key in WEFT_STRIPE_SECRET_KEY is a restricted one, see in Stripe's Dashboard that it has Read on \
             Invoices and on Customers, which covers their balance"
        }
        NotHandled::Busy | NotHandled::Unreachable | NotHandled::Unavailable | NotHandled::TookTooLong => "",
    };
    format!(
        "could not see to {referrals} of the referrals that wait, and asks about them again in a day: {why}{needs}"
    )
}

#[cfg(test)]
#[path = "referral_pass_tests.rs"]
mod tests;

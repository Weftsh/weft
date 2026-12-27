//! Stripe's events, handled after its webhook was answered (decision 0087, `specs/tla/PlanStanding.tla`): a few at once,
//! so that one Stripe is slow to answer for, or whose team's billing is locked, holds up no other. The webhook wakes this
//! control plane's loop. What another one kept and did not live to handle, and what is due to be tried again, is found by
//! looking.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::sync::Notify;
use weft_application::{Awarded, Handled, NotHandled};
use weft_domain::billing::{STRIPE_EVENT_WITHIN, stripe_retry_after};
use weft_domain::{Outside, Property};
use weft_ports::TakenEvent;

use crate::state::{AppState, Stores};

/// How often each hand that has nothing to do looks for an event when nothing wakes it.
const EVERY: Duration = Duration::from_secs(10);

/// Handles each event as it is kept or due, until the process stops. Four hands: each may hold a team's lock, and so one
/// of the database's connections, while Stripe answers, and four are no more than the default leaves to locks (decision
/// 0244).
pub async fn run<S: Stores>(state: AppState<S>) {
    let Some(kept) = state.stripe.as_ref().map(|billed| &*billed.kept) else { return };
    tokio::join!(hand(&state, kept), hand(&state, kept), hand(&state, kept), hand(&state, kept));
}

/// Takes one event after another, and waits for the next when there is none.
async fn hand<S: Stores>(state: &AppState<S>, kept: &Notify) {
    loop {
        handle_due(state).await;
        let _ = tokio::time::timeout(EVERY, kept.notified()).await;
    }
}

/// Handles every event that is due now, one after another.
pub async fn handle_due<S: Stores>(state: &AppState<S>) {
    while let Some(taken) = take(state).await {
        handle(state, &taken).await;
    }
}

async fn take<S: Stores>(state: &AppState<S>) -> Option<TakenEvent> {
    state.plan()?.take().await.unwrap_or_else(|error| {
        tracing::error!(%error, "Stripe's next event was not taken");
        None
    })
}

/// Does what `taken` was sent for, and notes that, or puts it off and says why, naming the event and no customer.
async fn handle<S: Stores>(state: &AppState<S>, taken: &TakenEvent) {
    let (Some(plan), Some(rewards)) = (state.plan(), state.referral_rewards()) else { return };
    let event = &taken.event;
    let handled = tokio::time::timeout(STRIPE_EVENT_WITHIN, plan.handle(event, &rewards)).await;
    let handled = handled.unwrap_or(Err(NotHandled::TookTooLong));
    match &handled {
        Ok(Handled::Plan(kept)) => state.capture_plan(&kept.billing.team, kept.moved),
        Ok(Handled::Credited(awarded)) => capture_credit(state, awarded),
        Ok(Handled::Nothing) => {}
        Err(error) => tracing::warn!(
            kind = event.kind, id = event.id, seconds = stripe_retry_after(taken.tries).as_secs(), %error,
            "an event of Stripe's was not handled and is tried again"
        ),
    }
    if let Err(error) = plan.end(taken, handled.is_ok()).await {
        tracing::warn!(
            kind = event.kind, id = event.id, %error,
            "an event of Stripe's is handled again once its lease is over"
        );
    }
}

/// Tells analytics of a credit, whichever found the payment: the event, or the pass that asks without one
/// (`crate::referral_pass`).
pub(crate) fn capture_credit<S: Stores>(state: &AppState<S>, awarded: &Awarded) {
    let payment = Property::outside(Outside::StripePayment, &awarded.stripe_balance_tx);
    let about = BTreeMap::from([
        ("referred_team".to_owned(), state.analytics_id(&awarded.referred_team).into()),
        ("amount_cents".to_owned(), awarded.amount_cents.into()),
        ("stripe_balance_tx".to_owned(), payment),
    ]);
    state.capture(&awarded.referrer_team, "referral_credit_awarded", about);
}

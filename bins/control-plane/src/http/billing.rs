//! `billing.show`, `billing.checkout` and `billing.portal` (decision 0087), and Stripe's webhook
//! (`weft_contracts::WEBHOOK_ROUTES`).
//!
//! A delivery's only credential is its signature: `Stripe-Signature` carries `t=<seconds>` and one or more
//! `v1=<hex>`, each HMAC-SHA256 of `<t>.<body>` under the webhook secret, checked in constant time before the body is
//! even parsed, and refused unless `t` is within five minutes. The event is then a prompt only: the plan is read
//! from Stripe as it is now, under the team's billing lock, and stored before the answer (`specs/tla/PlanStanding.tla`).

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use weft_application::{Checkout, PaidInvoice, PlanError, PlanShown, Prompt, plan_words_discounted};
use weft_contracts::{BillingView, CheckoutLink, ErrorCode, PortalLink};
use weft_domain::billing::quantity;
use weft_domain::{NeedsPlan, PlanStanding, Timestamp};
use weft_ports::MessageAuth;

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// How far a delivery's `t` may be from now: Stripe's own libraries allow five minutes.
const TOLERANCE_SECONDS: u64 = 300;

const OFF: &str = "this control plane does not bill";

impl From<PlanError> for Failure {
    fn from(error: PlanError) -> Self {
        let code = match &error {
            PlanError::Busy => return Self::busy(error.to_string()),
            PlanError::NeedsPlan(_) => ErrorCode::BillingRequired,
            PlanError::AlreadyOn | PlanError::NoPlan => ErrorCode::Conflict,
            PlanError::Refused(_) => ErrorCode::InvalidInput,
            PlanError::Unreachable(_) | PlanError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

/// What `weft billing` says of a plan, in a line: what Stripe charges for, at least one server's worth.
fn says(shown: &PlanShown) -> String {
    let billing = &shown.billing;
    match billing.standing {
        PlanStanding::None if shown.may_deploy.is_ok() => {
            "no plan yet: free until your first app is live".to_owned()
        }
        PlanStanding::None => {
            "no plan yet: your first app is live, so new deploys wait for a card (weft billing checkout)"
                .to_owned()
        }
        PlanStanding::Incomplete => "checking out: the first payment has not gone through yet".to_owned(),
        PlanStanding::Active if billing.ends_at_period_end => {
            format!(
                "on until the period ends, then off: {}",
                plan_words_discounted(quantity(shown.servers), &shown.discounts)
            )
        }
        PlanStanding::Active => {
            format!("on: {}", plan_words_discounted(quantity(shown.servers), &shown.discounts))
        }
        PlanStanding::PastDue => "on, but the last payment failed: Stripe is trying again".to_owned(),
        PlanStanding::Lapsed => {
            "lapsed: new deploys and servers wait for a card (weft billing checkout)".to_owned()
        }
    }
}

fn view(shown: &PlanShown) -> BillingView {
    BillingView {
        bills: true,
        says: says(shown),
        standing: Some(shown.billing.standing.as_str().to_owned()),
        servers: shown.servers,
        monthly_cents: Some(shown.monthly.cents),
        currency: Some(shown.monthly.currency.clone()),
        // When it renews or ends: nothing renews once it lapsed.
        period_end: shown
            .billing
            .period_end
            .filter(|_| shown.billing.standing.is_on())
            .map(Timestamp::as_millis),
        ends_at_period_end: shown.billing.ends_at_period_end,
        may_deploy: shown.may_deploy.is_ok(),
        why_not: shown.may_deploy.err().as_ref().map(NeedsPlan::to_string),
    }
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<BillingView>, Failure> {
    let Some(plan) = state.plan() else {
        return Ok(Json(BillingView {
            bills: false,
            says: OFF.to_owned(),
            standing: None,
            servers: 0,
            monthly_cents: None,
            currency: None,
            period_end: None,
            ends_at_period_end: false,
            may_deploy: true,
            why_not: None,
        }));
    };
    let shown = plan.show(&team).await?;
    state.capture_plan(&team, shown.moved);
    Ok(Json(view(&shown)))
}

fn off() -> Failure {
    Failure::new(ErrorCode::NotFound, format!("{OFF}: there is no plan to pay for"))
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutRequest {
    #[serde(default)]
    promo_code: Option<String>,
}

pub(super) async fn checkout<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Bytes,
) -> Result<Json<CheckoutLink>, Failure> {
    let request: CheckoutRequest = if body.is_empty() {
        CheckoutRequest::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| Failure::new(ErrorCode::InvalidInput, format!("invalid checkout request: {e}")))?
    };
    let plan = state.plan().ok_or_else(off)?;
    let link = match plan.checkout(&team, request.promo_code.as_deref()).await? {
        Checkout::Pay(url) => CheckoutLink { url: Some(url), on: false },
        Checkout::On => {
            state.capture_plan(&team, Some(weft_application::PlanMoved::Started));
            CheckoutLink { url: None, on: true }
        }
    };
    Ok(Json(link))
}

pub(super) async fn portal<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<PortalLink>, Failure> {
    let plan = state.plan().ok_or_else(off)?;
    Ok(Json(PortalLink { url: plan.portal(&team).await? }))
}

/// The part of an event Weft reads: what its object is, and its id. Never its standing.
#[derive(Debug, Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    data: EventData,
}

#[derive(Debug, Deserialize)]
struct EventData {
    object: EventObject,
}

#[derive(Debug, Deserialize)]
struct EventObject {
    id: String,
    object: String,
    /// On an invoice: the Stripe customer who was charged (decision 0198).
    #[serde(default)]
    customer: Option<String>,
    /// On an invoice: what it was made from, a subscription or a quote.
    #[serde(default)]
    parent: Value,
    /// On an invoice of an endpoint whose version is older than 2025-03-31: the subscription it is for.
    #[serde(default)]
    subscription: Value,
    /// On an invoice: cents collected; `$0` never awards a referral (decision 0197).
    #[serde(default)]
    amount_paid: Option<i64>,
}

impl EventObject {
    /// What an invoice says of who paid it. Stripe writes an event in the version its endpoint was made with, not the
    /// one Weft's own calls name, so the subscription is looked for in both places it has been.
    fn paid(self) -> PaidInvoice {
        let subscription =
            [self.parent.pointer("/subscription_details/subscription"), Some(&self.subscription)]
                .into_iter()
                .flatten()
                .find_map(Value::as_str);
        PaidInvoice {
            subscription: subscription.map(str::to_owned),
            customer: self.customer.filter(|customer| !customer.is_empty()),
            amount_paid: self.amount_paid.unwrap_or(0),
        }
    }
}

pub(super) async fn deliver<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), Failure> {
    let (Some(billed), Some(plan)) = (state.stripe.as_ref(), state.plan()) else {
        return Err(Failure::new(ErrorCode::NotFound, format!("{OFF}: Stripe's webhook is not on here")));
    };
    let header = headers.get("stripe-signature").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if !signed(&*billed.webhook, header, &body, state.clock.now()) {
        return Err(Failure::new(
            ErrorCode::InvalidInput,
            "the delivery is not signed with this webhook's secret, or was signed more than five minutes ago",
        ));
    }
    let event: Event = serde_json::from_slice(&body)
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, format!("not an event Stripe sends: {e}")))?;
    let named = event.data.object;
    // Only a paid invoice may credit a referrer; other invoice events are acknowledged and ignored.
    if named.object == "invoice" {
        if event.kind != "invoice.paid" {
            return Ok((StatusCode::OK, Json(json!({ "ignored": event.kind }))));
        }
        return award_referral(&state, &named.paid(), &event.kind).await;
    }
    let prompt = match named.object.as_str() {
        "checkout.session" => Prompt::Session(named.id),
        "subscription" => Prompt::Subscription(named.id),
        _ => return Ok((StatusCode::OK, Json(json!({ "ignored": event.kind })))),
    };
    // Stripe sends it again on anything but a 2xx, so a failure here is never the delivery's.
    let kept = plan.prompt(&prompt).await.map_err(|e| {
        // Said here as well: what is wrong may be Stripe's answer, which only the operator can look into.
        eprintln!("Stripe's {} was not taken, and what was stored of the plan stands: {e}", event.kind);
        Failure::new(ErrorCode::Unavailable, e.to_string())
    })?;
    let Some(kept) = kept else {
        return Ok((StatusCode::OK, Json(json!({ "ignored": event.kind }))));
    };
    state.capture_plan(&kept.billing.team, kept.moved);
    Ok((StatusCode::OK, Json(json!({ "standing": kept.billing.standing.as_str() }))))
}

/// Credits the referrer when a referred team's invoice paid more than $0 (decision 0197).
async fn award_referral<S: Stores>(
    state: &AppState<S>,
    invoice: &PaidInvoice,
    kind: &str,
) -> Result<(StatusCode, Json<Value>), Failure> {
    let Some(rewards) = state.referral_rewards() else {
        return Ok((StatusCode::OK, Json(json!({ "ignored": kind }))));
    };
    let awarded = rewards
        .on_paid_invoice(invoice)
        .await
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    let Some(awarded) = awarded else {
        return Ok((StatusCode::OK, Json(json!({ "ignored": kind }))));
    };
    state.capture(
        &awarded.referrer_team,
        "referral_credit_awarded",
        std::collections::BTreeMap::from([
            ("referred_team".to_owned(), awarded.referred_team.to_string()),
            ("amount_cents".to_owned(), awarded.amount_cents.to_string()),
            ("stripe_balance_tx".to_owned(), awarded.stripe_balance_tx),
        ]),
    );
    Ok((
        StatusCode::OK,
        Json(json!({
            "credited": true,
            "referrer_team": awarded.referrer_team.to_string(),
            "amount_cents": awarded.amount_cents,
        })),
    ))
}

/// Whether `header` signs `body` under `auth`, within `TOLERANCE_SECONDS` of `now`: any of its `v1` may match.
fn signed(auth: &dyn MessageAuth, header: &str, body: &[u8], now: Timestamp) -> bool {
    let mut at = None;
    let mut tags = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", seconds)) => at = seconds.parse::<u64>().ok(),
            Some(("v1", tag)) => tags.extend(super::github::hex(tag)),
            _ => {}
        }
    }
    let Some(at) = at.filter(|at| at.abs_diff(now.as_millis() / 1000) <= TOLERANCE_SECONDS) else {
        return false;
    };
    let mut message = format!("{at}.").into_bytes();
    message.extend_from_slice(body);
    tags.iter().any(|tag| auth.verify(&message, tag))
}

#[cfg(test)]
#[path = "billing_tests.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "billing_gates_tests.rs"]
mod gates_tests;

//! Stripe's objects read into the port's types: a price's tiers, a checkout session, a subscription. A field Stripe
//! leaves out or sends as `null` reads as absent, never as an error, so a newer API's extra fields change nothing.

use serde_json::Value;
use weft_domain::{PriceTiers, TeamId, Tier, Timestamp};
use weft_ports::{BillingError, CheckoutSession, CheckoutState, Subscription};

/// The metadata key a subscription carries its team under.
pub(crate) const TEAM_KEY: &str = "weft_team";

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn id(value: &Value) -> Result<String, BillingError> {
    text(value, "id").ok_or_else(|| BillingError::Refused("Stripe answered without an id".to_owned()))
}

/// A field that is an id, or the object it names when expanded.
fn id_of(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(id) => Some(id.clone()),
        object @ Value::Object(_) => text(object, "id"),
        _ => None,
    }
}

fn team(value: Option<&Value>) -> Option<TeamId> {
    value.and_then(Value::as_str).and_then(|t| TeamId::parse(t).ok())
}

pub(crate) fn price(value: &Value) -> PriceTiers {
    let tiers = value
        .get("tiers")
        .and_then(Value::as_array)
        .map(|tiers| {
            tiers
                .iter()
                .map(|tier| Tier {
                    up_to: tier.get("up_to").and_then(Value::as_u64),
                    flat_cents: tier.get("flat_amount").and_then(Value::as_u64).unwrap_or(0),
                    unit_cents: tier.get("unit_amount").and_then(Value::as_u64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    PriceTiers {
        currency: text(value, "currency").unwrap_or_default(),
        interval: value.pointer("/recurring/interval").and_then(Value::as_str).unwrap_or_default().to_owned(),
        graduated: text(value, "billing_scheme").as_deref() == Some("tiered")
            && text(value, "tiers_mode").as_deref() == Some("graduated"),
        tiers,
    }
}

pub(crate) fn checkout(value: &Value) -> Result<CheckoutSession, BillingError> {
    let state = match text(value, "status").as_deref() {
        Some("complete") => CheckoutState::Complete,
        Some("expired") => CheckoutState::Expired,
        _ => CheckoutState::Open,
    };
    Ok(CheckoutSession {
        id: id(value)?,
        url: text(value, "url").filter(|_| state == CheckoutState::Open),
        state,
        team: team(value.get("client_reference_id")),
        subscription: id_of(value, "subscription"),
        customer: id_of(value, "customer"),
    })
}

pub(crate) fn subscription(value: &Value) -> Result<Subscription, BillingError> {
    let item = value.pointer("/items/data/0");
    // From the API version pinned (2025-03-31) the period is the item's; before it, the subscription's.
    let period_end = item
        .and_then(|i| i.get("current_period_end"))
        .or_else(|| value.get("current_period_end"))
        .and_then(Value::as_u64)
        .map(|seconds| Timestamp::from_millis(seconds.saturating_mul(1000)));
    Ok(Subscription {
        id: id(value)?,
        customer: id_of(value, "customer").unwrap_or_default(),
        status: text(value, "status").unwrap_or_default(),
        item: item.and_then(|i| text(i, "id")),
        quantity: item.and_then(|i| i.get("quantity")).and_then(Value::as_u64).unwrap_or(0),
        period_end,
        ends_at_period_end: value.get("cancel_at_period_end").and_then(Value::as_bool).unwrap_or(false),
        team: team(value.pointer(&format!("/metadata/{TEAM_KEY}"))),
    })
}

/// An active Stripe promotion code looked up before making a Checkout Session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PromotionCode {
    pub(crate) id: String,
    /// True only when the underlying coupon is valid, 100% off, and lasts forever ($0 forever).
    pub(crate) free_forever: bool,
}

const PROMO_NOT_FOUND: &str = "Promotion code not found or inactive";

pub(crate) fn promotion_code(value: &Value) -> Result<PromotionCode, BillingError> {
    let found = value
        .get("data")
        .and_then(Value::as_array)
        .and_then(|items| items.iter().find(|item| item.get("active").and_then(Value::as_bool) == Some(true)))
        .ok_or_else(|| BillingError::Refused(PROMO_NOT_FOUND.to_owned()))?;
    let id = text(found, "id")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BillingError::Refused(PROMO_NOT_FOUND.to_owned()))?;
    let coupon = found.get("coupon").or_else(|| found.pointer("/promotion/coupon"));
    if coupon.and_then(|c| c.get("valid")).and_then(Value::as_bool) != Some(true) {
        return Err(BillingError::Refused(PROMO_NOT_FOUND.to_owned()));
    }
    let percent_off_100 = coupon
        .and_then(|c| c.get("percent_off"))
        .and_then(Value::as_f64)
        .is_some_and(|p| (p - 100.0).abs() < f64::EPSILON);
    let forever = coupon.and_then(|c| c.get("duration")).and_then(Value::as_str) == Some("forever");
    Ok(PromotionCode { id, free_forever: percent_off_100 && forever })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_graduated_price_as_stripe_writes_it() {
        let read = price(&json!({
            "id": "price_1", "currency": "usd", "billing_scheme": "tiered", "tiers_mode": "graduated",
            "recurring": { "interval": "month", "usage_type": "licensed" },
            "tiers": [
                { "up_to": 2, "flat_amount": 500, "unit_amount": 0, "flat_amount_decimal": "500" },
                { "up_to": null, "flat_amount": null, "unit_amount": 300 }
            ]
        }));
        assert!(read.is_the_plan(), "{read:?}");
        assert!(
            !price(&json!({ "currency": "usd", "billing_scheme": "per_unit", "unit_amount": 500 }))
                .is_the_plan()
        );
    }

    #[test]
    fn reads_the_period_from_the_item_or_the_subscription() {
        let item = subscription(&json!({
            "id": "sub_1", "customer": "cus_1", "status": "active", "cancel_at_period_end": true,
            "metadata": { "weft_team": "team_acme" },
            "items": { "data": [{ "id": "si_1", "quantity": 3, "current_period_end": 1_767_225_600 }] }
        }))
        .unwrap();
        assert_eq!(item.period_end, Some(Timestamp::from_millis(1_767_225_600_000)));
        assert_eq!((item.item.as_deref(), item.quantity, item.ends_at_period_end), (Some("si_1"), 3, true));
        assert_eq!(item.team, Some(TeamId::parse("team_acme").unwrap()));
        let older = subscription(&json!({
            "id": "sub_1", "customer": { "id": "cus_1" }, "status": "past_due", "current_period_end": 10,
            "items": { "data": [{ "id": "si_1", "quantity": 1 }] }
        }))
        .unwrap();
        assert_eq!(
            (older.period_end, older.customer.as_str()),
            (Some(Timestamp::from_millis(10_000)), "cus_1")
        );
        assert_eq!(older.team, None, "made by something else");
    }

    #[test]
    fn a_session_that_is_over_gives_no_link() {
        let done = checkout(&json!({
            "id": "cs_1", "status": "complete", "url": "https://checkout.stripe.com/c/pay/cs_1",
            "client_reference_id": "team_acme", "subscription": "sub_1", "customer": "cus_1"
        }))
        .unwrap();
        assert_eq!((done.state, done.url), (CheckoutState::Complete, None));
        assert_eq!(done.subscription.as_deref(), Some("sub_1"));
        let open =
            checkout(&json!({ "id": "cs_2", "status": "open", "url": "https://checkout.stripe.com/x" }))
                .unwrap();
        assert_eq!(
            (open.state, open.url.as_deref()),
            (CheckoutState::Open, Some("https://checkout.stripe.com/x"))
        );
    }
}

//! Stripe's objects read into the port's types: a price's tiers, a checkout session, a subscription. A newer API's extra
//! fields change nothing. What Weft acts on is never made up: an answer without it is refused by the field's name, so
//! what was stored before stands and the event is tried again. A default would decide money (decision 0087).

use serde_json::Value;
use weft_domain::billing::is_over;
use weft_domain::{Discount, PriceTiers, TeamId, Tier, Timestamp};
use weft_ports::{BillingEndpoint, BillingError, CheckoutSession, CheckoutState, Subscription};

/// The metadata key a subscription carries its team under.
pub(crate) const TEAM_KEY: &str = "weft_team";

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// What Stripe always sends of `what` and Weft acts on.
fn required<T>(found: Option<T>, what: &str, field: &str) -> Result<T, BillingError> {
    found.ok_or_else(|| BillingError::Refused(format!("Stripe answered {what} without its {field}")))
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

/// A tier's amount in whole cents: Stripe sends none for a tier that has none, and one in fractions of a cent only as a
/// decimal, which is no price of Weft's.
fn cents(tier: &Value, key: &str) -> Result<u64, BillingError> {
    match (tier.get(key).and_then(Value::as_u64), text(tier, &format!("{key}_decimal"))) {
        (Some(cents), _) => Ok(cents),
        (None, None) => Ok(0),
        (None, Some(decimal)) => Err(BillingError::Refused(format!(
            "a tier's {key} is {decimal} cents, not a whole number of them"
        ))),
    }
}

/// A webhook endpoint as Stripe holds it.
pub(crate) fn endpoint(value: &Value) -> Result<BillingEndpoint, BillingError> {
    const WHAT: &str = "a webhook endpoint";
    let named = |events: &Vec<Value>| events.iter().map(|e| e.as_str().map(str::to_owned)).collect();
    Ok(BillingEndpoint {
        id: required(text(value, "id"), WHAT, "id")?,
        url: required(text(value, "url"), WHAT, "url")?,
        enabled: required(text(value, "status"), WHAT, "status")? == "enabled",
        events: required(
            value.get("enabled_events").and_then(Value::as_array).and_then(named),
            WHAT,
            "enabled_events",
        )?,
    })
}

/// A page of a list of `what`, each read by `one`, and whether there is another after it.
pub(crate) fn page<T>(
    value: &Value,
    what: &str,
    one: impl Fn(&Value) -> Result<T, BillingError>,
) -> Result<(Vec<T>, bool), BillingError> {
    let what = format!("its {what}");
    let data = required(value.get("data").and_then(Value::as_array), &what, "data")?;
    let more = required(value.get("has_more").and_then(Value::as_bool), &what, "has_more")?;
    Ok((data.iter().map(one).collect::<Result<_, _>>()?, more))
}

/// What moved a customer's balance: a credit is below zero, what the customer came to owe above.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Transaction {
    pub(crate) id: String,
    pub(crate) amount: i64,
    pub(crate) description: Option<String>,
}

pub(crate) fn transaction(value: &Value) -> Result<Transaction, BillingError> {
    const WHAT: &str = "a balance transaction";
    Ok(Transaction {
        id: required(text(value, "id"), WHAT, "id")?,
        amount: required(value.get("amount").and_then(Value::as_i64), WHAT, "amount")?,
        description: text(value, "description"),
    })
}

/// A price as Stripe holds it. One that lacks a field the plan has (a price paid once has no `recurring`, one at one
/// amount no tiers) reads as what the plan never is, so `is_the_plan` says no to it.
pub(crate) fn price(value: &Value) -> Result<PriceTiers, BillingError> {
    let is = |path: &str, wanted: &str| value.pointer(path).and_then(Value::as_str) == Some(wanted);
    let mut tiers = Vec::new();
    for tier in value.get("tiers").and_then(Value::as_array).into_iter().flatten() {
        tiers.push(Tier {
            up_to: tier.get("up_to").and_then(Value::as_u64),
            flat_cents: cents(tier, "flat_amount")?,
            unit_cents: cents(tier, "unit_amount")?,
        });
    }
    Ok(PriceTiers {
        // ast-grep-ignore: stripe-field-read-with-a-default -- no currency is not the plan's.
        currency: text(value, "currency").unwrap_or_default(),
        // ast-grep-ignore: stripe-field-read-with-a-default, json-as-unwrap-or -- nor is no interval.
        interval: value.pointer("/recurring/interval").and_then(Value::as_str).unwrap_or_default().to_owned(),
        // ast-grep-ignore: stripe-field-read-with-a-default, json-as-unwrap-or -- nor every 0 months.
        interval_count: value.pointer("/recurring/interval_count").and_then(Value::as_u64).unwrap_or(0),
        licensed: is("/recurring/usage_type", "licensed"),
        graduated: is("/billing_scheme", "tiered") && is("/tiers_mode", "graduated"),
        tiers,
    })
}

/// A checkout session. Weft's are in subscription mode and carry their team; one of the operator's own, for a payment
/// made once, is complete with no subscription, and is not judged by what Weft's hold.
pub(crate) fn checkout(value: &Value) -> Result<CheckoutSession, BillingError> {
    let id = required(text(value, "id"), "a checkout session", "id")?;
    let what = format!("checkout session {id}");
    let team = team(value.get("client_reference_id"));
    let ours = team.is_some() && !matches!(text(value, "mode").as_deref(), Some("payment" | "setup"));
    let state = match text(value, "status").as_deref() {
        Some("open") => CheckoutState::Open,
        Some("complete") => CheckoutState::Complete,
        Some("expired") => CheckoutState::Expired,
        _ if !ours => return Err(BillingError::NotOurs(what)),
        Some(new) => {
            return Err(BillingError::Refused(format!("{what} is {new:?}, which Weft does not know")));
        }
        None => return required(None, &what, "status"),
    };
    let subscription = id_of(value, "subscription");
    // Paid, and nothing says for what: taken for one that was not paid, a second would be made beside it.
    if ours && state == CheckoutState::Complete {
        required(subscription.as_ref(), &what, "subscription")?;
    }
    Ok(CheckoutSession {
        url: text(value, "url").filter(|_| state == CheckoutState::Open),
        state,
        team,
        subscription,
        customer: id_of(value, "customer"),
        id,
    })
}

/// A subscription, whose plan is at `plan_price`. The team comes first: what the operator sells besides Weft in the same
/// account has none, and is `NotOurs` rather than refused where it is not what Weft's plans are, or Stripe would send its
/// events again for days.
pub(crate) fn subscription(value: &Value, plan_price: &str) -> Result<Subscription, BillingError> {
    let id = required(text(value, "id"), "a subscription", "id")?;
    let team = team(value.pointer(&format!("/metadata/{TEAM_KEY}")));
    let what = format!("subscription {id}");
    let made_for_no_team = team.is_none();
    whole(value, plan_price, &what, (id, team))
        .map_err(|why| if made_for_no_team { BillingError::NotOurs(what) } else { why })
}

/// The subscription with all Weft acts on.
fn whole(
    value: &Value,
    plan_price: &str,
    what: &str,
    (id, team): (String, Option<TeamId>),
) -> Result<Subscription, BillingError> {
    let status = required(text(value, "status"), what, "status")?;
    let item = plan_item(value, plan_price);
    // From the API version pinned (2025-03-31) the period is the item's; before it, the subscription's.
    let period_end = item
        .and_then(|i| i.get("current_period_end"))
        .or_else(|| value.get("current_period_end"))
        .and_then(Value::as_u64)
        .map(|seconds| Timestamp::from_millis(seconds.saturating_mul(1000)));
    let followed = item.and_then(|i| Some((text(i, "id")?, i.get("quantity").and_then(Value::as_u64)?)));
    let (item, quantity) = match followed {
        Some((item, quantity)) => (Some(item), quantity),
        // Nothing is followed on one that is over: its end is what counts, and is never held up by an item.
        None if is_over(&status) => (None, 0),
        None => {
            return required(None, what, &format!("item at {plan_price}, with an id and a quantity"));
        }
    };
    Ok(Subscription {
        customer: required(id_of(value, "customer"), what, "customer")?,
        status,
        item,
        quantity,
        period_end,
        ends_at_period_end: required(
            value.get("cancel_at_period_end").and_then(Value::as_bool),
            what,
            "cancel_at_period_end",
        )?,
        team,
        discounts: discounts(value),
        id,
    })
}

/// The item whose quantity follows the team's servers: the only one, whatever its price, as an operator who moves to a
/// new price leaves teams on the one before; or, beside others the operator added in Stripe, the one at the plan's.
fn plan_item<'a>(value: &'a Value, plan_price: &str) -> Option<&'a Value> {
    match value.pointer("/items/data").and_then(Value::as_array)?.as_slice() {
        [only] => Some(only),
        several => several.iter().find(|item| id_of(item, "price").as_deref() == Some(plan_price)),
    }
}

/// A percent as Stripe writes it (80, 12.5), in hundredths of a percent.
fn hundredths(percent: f64) -> Option<u32> {
    if !percent.is_finite() || percent < 0.0 {
        return None;
    }
    let scaled = (percent * 100.0).round();
    (scaled <= f64::from(u32::MAX)).then_some(scaled as u32)
}

/// One discount, when it is expanded into its object with its coupon (or, on newer API versions, its coupon under
/// `source`). An id alone, not expanded, says nothing of the coupon and is left out.
fn discount(value: &Value) -> Option<Discount> {
    let coupon = [value.get("coupon"), value.pointer("/source/coupon")]
        .into_iter()
        .flatten()
        .find(|c| c.is_object())?;
    let percent_off = coupon.get("percent_off").and_then(Value::as_f64).and_then(hundredths);
    let amount_off = coupon.get("amount_off").and_then(Value::as_u64);
    if percent_off.is_none() && amount_off.is_none() {
        return None;
    }
    Some(Discount {
        name: text(coupon, "name").filter(|n| !n.is_empty()),
        percent_off,
        amount_off,
        currency: text(coupon, "currency"),
        // ast-grep-ignore: stripe-field-read-with-a-default -- shown to a person, and decides nothing.
        duration: text(coupon, "duration").unwrap_or_default(),
        duration_in_months: coupon.get("duration_in_months").and_then(Value::as_u64),
        ends_at: value
            .get("end")
            .and_then(Value::as_u64)
            .map(|seconds| Timestamp::from_millis(seconds.saturating_mul(1000))),
    })
}

/// The discounts on a subscription: its `discounts` array (the API from 2025 on), or the legacy `discount` object
/// when the array is absent or empty, and each item's own discounts.
fn discounts(value: &Value) -> Vec<Discount> {
    // ast-grep-ignore: stripe-field-read-with-a-default -- a subscription may have no discounts.
    let mut found: Vec<Discount> = value
        .get("discounts")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(discount).collect())
        .unwrap_or_default();
    if found.is_empty()
        && let Some(legacy) = value.get("discount").and_then(discount)
    {
        found.push(legacy);
    }
    if let Some(items) = value.pointer("/items/data").and_then(Value::as_array) {
        for item in items {
            if let Some(list) = item.get("discounts").and_then(Value::as_array) {
                found.extend(list.iter().filter_map(discount));
            }
        }
    }
    found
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
#[path = "read_tests.rs"]
mod tests;

#[cfg(test)]
mod discount_tests {
    use serde_json::json;

    use super::*;

    fn subscription(value: &Value) -> Result<Subscription, BillingError> {
        super::subscription(value, "price_plan")
    }

    fn coupon(percent: f64, duration: &str) -> Value {
        json!({ "id": "c_1", "object": "coupon", "name": "Early 25 (80% off forever)",
            "percent_off": percent, "amount_off": null, "currency": null, "duration": duration,
            "duration_in_months": null, "valid": true })
    }

    fn base(extra: &Value) -> Value {
        let mut sub = json!({
            "id": "sub_1", "customer": "cus_1", "status": "active", "cancel_at_period_end": false,
            "items": { "data": [{ "id": "si_1", "quantity": 2, "discounts": [] }] }
        });
        for (k, v) in extra.as_object().unwrap() {
            sub[k] = v.clone();
        }
        sub
    }

    #[test]
    fn reads_the_discounts_array_with_its_coupons_expanded() {
        // As live Stripe (2025-03-31.basil) answers a subscription with expand[]=discounts.
        let read = subscription(&base(&json!({
            "discount": null,
            "discounts": [{ "id": "di_1", "object": "discount", "coupon": coupon(80.0, "forever"),
                "end": null, "promotion_code": "promo_1", "subscription": "sub_1" }]
        })))
        .unwrap();
        assert_eq!(read.discounts.len(), 1);
        let d = &read.discounts[0];
        assert_eq!(d.percent_off, Some(8_000));
        assert_eq!(d.duration, "forever");
        assert_eq!(d.name.as_deref(), Some("Early 25 (80% off forever)"));
        assert_eq!(d.ends_at, None);
    }

    #[test]
    fn reads_the_legacy_discount_object() {
        let read = subscription(&base(&json!({
            "discount": { "id": "di_1", "object": "discount", "coupon": coupon(100.0, "forever"),
                "end": 1_800_000_000 }
        })))
        .unwrap();
        assert_eq!(read.discounts.len(), 1);
        assert_eq!(read.discounts[0].percent_off, Some(10_000));
        assert_eq!(read.discounts[0].ends_at, Some(Timestamp::from_millis(1_800_000_000_000)));
        // An empty array beside a legacy discount still reads the legacy one.
        let both = subscription(&base(&json!({
            "discounts": [], "discount": { "id": "di_1", "coupon": coupon(50.0, "once") }
        })))
        .unwrap();
        assert_eq!(both.discounts[0].percent_off, Some(5_000));
    }

    #[test]
    fn reads_amount_off_fractional_percents_and_item_discounts() {
        let read = subscription(&base(&json!({
            "discounts": [{ "id": "di_1", "coupon": { "id": "c_2", "percent_off": null, "amount_off": 250,
                "currency": "usd", "duration": "repeating", "duration_in_months": 3 } }],
            "items": { "data": [{ "id": "si_1", "quantity": 3,
                "discounts": [{ "id": "di_2", "coupon": coupon(12.5, "forever") }] }] }
        })))
        .unwrap();
        assert_eq!(read.discounts.len(), 2);
        assert_eq!(
            (read.discounts[0].amount_off, read.discounts[0].currency.as_deref()),
            (Some(250), Some("usd"))
        );
        assert_eq!(read.discounts[0].duration_in_months, Some(3));
        assert_eq!(read.discounts[1].percent_off, Some(1_250));
        // A newer API version's coupon under `source`.
        let newer = subscription(&base(&json!({
            "discounts": [{ "id": "di_3", "source": { "type": "coupon", "coupon": coupon(80.0, "forever") } }]
        })))
        .unwrap();
        assert_eq!(newer.discounts[0].percent_off, Some(8_000));
    }

    #[test]
    fn unexpanded_discount_ids_and_no_discounts_read_as_none() {
        let ids = subscription(&base(&json!({ "discounts": ["di_1"], "discount": null }))).unwrap();
        assert!(ids.discounts.is_empty());
        let none = subscription(&base(&json!({}))).unwrap();
        assert!(none.discounts.is_empty());
    }
}

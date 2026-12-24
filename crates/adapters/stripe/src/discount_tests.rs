//! The discounts Weft reads of a subscription, however Stripe's API version writes them.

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

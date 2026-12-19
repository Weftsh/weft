//! Promotion code lookup and `payment_method_collection` rules at Stripe checkout.

use serde_json::json;
use weft_ports::BillingProvider;

use super::tests::{PLAN, Shared, held, make, run};

fn checkout_request(team: &str, promo_code: Option<&str>) -> weft_ports::NewCheckout {
    weft_ports::NewCheckout {
        price: PLAN.to_owned(),
        quantity: 2,
        team: weft_domain::TeamId::parse(team).unwrap(),
        customer: None,
        promo_code: promo_code.map(str::to_owned),
        success_url: "https://weft.test/team?paid".to_owned(),
        cancel_url: "https://weft.test/team".to_owned(),
    }
}

fn seed_promos(account: &Shared) {
    held(account).promo_codes = vec![
        json!({ "id": "promo_forever_100", "code": "ADMINREMIX", "active": true,
            "coupon": { "id": "c_1", "valid": true, "percent_off": 100.0, "duration": "forever" } }),
        json!({ "id": "promo_once_100", "code": "FIRSTMONTH", "active": true,
            "coupon": { "id": "c_2", "valid": true, "percent_off": 100.0, "duration": "once" } }),
        json!({ "id": "promo_rep_100", "code": "THREEMONTHS", "active": true,
            "coupon": { "id": "c_3", "valid": true, "percent_off": 100.0, "duration": "repeating", "duration_in_months": 3 } }),
        json!({ "id": "promo_forever_50", "code": "HALF4EVER", "active": true,
            "coupon": { "id": "c_4", "valid": true, "percent_off": 50.0, "duration": "forever" } }),
        json!({ "id": "promo_inactive", "code": "EXPIRED100", "active": false,
            "coupon": { "id": "c_5", "valid": true, "percent_off": 100.0, "duration": "forever" } }),
        json!({ "id": "promo_invalid_coupon", "code": "DEADCOUPON", "active": true,
            "coupon": { "id": "c_6", "valid": false, "percent_off": 100.0, "duration": "forever" } }),
    ];
}

#[test]
fn checkout_without_promo_code_allows_codes_and_always_requires_a_card() {
    run(async {
        let (hosted, ()) = make().await;
        let session = hosted.stripe.start_checkout(&checkout_request("team_promo", None)).await.unwrap();
        let stored = held(&hosted.account).sessions.get(&session.id).cloned().unwrap();
        assert_eq!(stored["x_allow_promotion_codes"], "true");
        assert_eq!(stored["x_payment_method_collection"], "always");
        assert!(stored["x_discount_promotion_code"].is_null());
    });
}

#[test]
fn checkout_with_100_percent_forever_promo_skips_card_and_applies_discount() {
    run(async {
        let (hosted, ()) = make().await;
        seed_promos(&hosted.account);
        let session = hosted
            .stripe
            .start_checkout(&checkout_request("team_free", Some("  ADMINREMIX  ")))
            .await
            .unwrap();
        let stored = held(&hosted.account).sessions.get(&session.id).cloned().unwrap();
        assert_eq!(stored["x_discount_promotion_code"], "promo_forever_100");
        assert_eq!(stored["x_payment_method_collection"], "if_required");
        assert!(stored["x_allow_promotion_codes"].is_null());
    });
}

#[test]
fn checkout_with_temporary_or_partial_promo_still_requires_a_card() {
    run(async {
        let (hosted, ()) = make().await;
        seed_promos(&hosted.account);
        for (code, expected_id) in [
            ("FIRSTMONTH", "promo_once_100"),
            ("THREEMONTHS", "promo_rep_100"),
            ("HALF4EVER", "promo_forever_50"),
        ] {
            let session =
                hosted.stripe.start_checkout(&checkout_request("team_card", Some(code))).await.unwrap();
            let stored = held(&hosted.account).sessions.get(&session.id).cloned().unwrap();
            assert_eq!(stored["x_discount_promotion_code"], expected_id, "{code}");
            assert_eq!(stored["x_payment_method_collection"], "always", "{code} must require a card");
            assert!(stored["x_allow_promotion_codes"].is_null(), "{code}");
        }
    });
}

#[test]
fn checkout_with_unknown_or_inactive_promo_returns_clean_refusal() {
    run(async {
        let (hosted, ()) = make().await;
        seed_promos(&hosted.account);
        for code in ["NOPE", "EXPIRED100", "DEADCOUPON"] {
            let err =
                hosted.stripe.start_checkout(&checkout_request("team_bad", Some(code))).await.unwrap_err();
            assert_eq!(
                err,
                weft_ports::BillingError::Refused("Promotion code not found or inactive".to_owned()),
                "{code}"
            );
        }
    });
}

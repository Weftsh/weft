//! What Weft reads of Stripe's objects, and what it refuses to read without.

use serde_json::json;

use super::*;

const PLAN: &str = "price_plan";

/// The plan's price as Stripe answers it.
fn plan() -> Value {
    json!({
        "id": PLAN, "object": "price", "currency": "usd", "billing_scheme": "tiered", "tiers_mode": "graduated",
        "recurring": { "interval": "month", "interval_count": 1, "usage_type": "licensed" },
        "tiers": [
            { "up_to": 2, "flat_amount": 500, "flat_amount_decimal": "500", "unit_amount": 0 },
            { "up_to": null, "flat_amount": null, "unit_amount": 300, "unit_amount_decimal": "300" }
        ]
    })
}

/// A team's subscription to it, as Stripe answers it.
fn team_plan() -> Value {
    json!({
        "id": "sub_1", "object": "subscription", "customer": "cus_1", "status": "active",
        "cancel_at_period_end": true, "metadata": { "weft_team": "team_acme" }, "discounts": [],
        "items": { "object": "list", "data": [item("si_1", PLAN, 3)] }
    })
}

fn item(id: &str, price: &str, quantity: u64) -> Value {
    json!({ "id": id, "quantity": quantity, "current_period_end": 1_767_225_600, "price": { "id": price } })
}

/// A checkout session of a team's, paid.
fn paid() -> Value {
    json!({
        "id": "cs_1", "object": "checkout.session", "mode": "subscription", "status": "complete",
        "client_reference_id": "team_acme", "subscription": "sub_1", "customer": "cus_1"
    })
}

fn with(mut value: Value, at: &str, set: Value) -> Value {
    *value.pointer_mut(at).unwrap() = set;
    value
}

/// Every field of `value`, as the JSON pointers to them.
fn fields(value: &Value, at: &str) -> Vec<String> {
    let inner: Vec<(String, &Value)> = match value {
        Value::Object(fields) => fields.iter().map(|(k, v)| (format!("{at}/{k}"), v)).collect(),
        Value::Array(items) => items.iter().enumerate().map(|(i, v)| (format!("{at}/{i}"), v)).collect(),
        _ => Vec::new(),
    };
    inner.iter().flat_map(|(at, v)| [vec![at.clone()], fields(v, at)].concat()).collect()
}

fn without(value: &Value, at: &str) -> Value {
    let (parent, key) = at.rsplit_once('/').unwrap();
    let mut value = value.clone();
    match value.pointer_mut(parent).unwrap() {
        Value::Object(fields) => drop(fields.remove(key)),
        Value::Array(items) => drop(items.remove(key.parse().unwrap())),
        _ => unreachable!("only an object or a list has fields"),
    }
    value
}

/// The fields of `whole` whose loss changes what `read` answers instead of being refused: each a default Weft would act
/// on, unless absent means absent.
fn read_without<T: PartialEq>(
    whole: &Value,
    read: impl Fn(&Value) -> Result<T, BillingError>,
) -> Vec<String> {
    let before = read(whole).unwrap();
    let changes = |at: &String| read(&without(whole, at)).is_ok_and(|after| after != before);
    fields(whole, "").into_iter().filter(changes).collect()
}

#[test]
fn never_makes_up_a_field_a_subscription_came_without() {
    let read = |value: &Value| subscription(value, PLAN);
    // The period's end is shown to a person; without its team it is something else's.
    assert_eq!(
        read_without(&team_plan(), read),
        ["/items/data/0/current_period_end", "/metadata", "/metadata/weft_team"]
    );
    for (at, missing) in [
        ("/status", "status"),
        ("/customer", "customer"),
        ("/cancel_at_period_end", "cancel_at_period_end"),
        ("/items", "item at price_plan"),
        ("/items/data/0/id", "item at price_plan"),
        ("/items/data/0/quantity", "item at price_plan"),
    ] {
        let said = read(&without(&team_plan(), at)).unwrap_err().to_string();
        assert!(said.contains(&format!("subscription sub_1 without its {missing}")), "{at}: {said}");
    }
}

#[test]
fn never_makes_up_a_field_a_checkout_session_came_without() {
    // Without its team it is something else's, and nothing Weft does reads the customer from here.
    assert_eq!(read_without(&paid(), checkout), ["/client_reference_id", "/customer"]);
    let said = checkout(&without(&paid(), "/subscription")).unwrap_err().to_string();
    assert!(said.contains("checkout session cs_1 without its subscription"), "{said}");
    let said = checkout(&with(paid(), "/status", json!("a_status_stripe_adds_later"))).unwrap_err();
    assert!(matches!(said, BillingError::Refused(_)), "not one to pay at again: {said:?}");
}

#[test]
fn a_price_without_a_field_of_the_plans_is_not_the_plan() {
    let whole = price(&plan()).unwrap();
    assert!(whole.is_the_plan(), "{whole:?}");
    for at in fields(&plan(), "") {
        let read = price(&without(&plan(), &at)).ok().filter(PriceTiers::is_the_plan);
        // `up_to` absent is `null`: the tier without an end.
        let unread = [
            "/id",
            "/object",
            "/tiers/0/flat_amount_decimal",
            "/tiers/0/unit_amount",
            "/tiers/1/up_to",
            "/tiers/1/flat_amount",
            "/tiers/1/unit_amount_decimal",
        ];
        assert_eq!(read.is_some(), unread.contains(&at.as_str()), "without {at}");
    }
    assert!(
        !price(&json!({ "currency": "usd", "billing_scheme": "per_unit", "unit_amount": 500 }))
            .unwrap()
            .is_the_plan()
    );
}

#[test]
fn a_price_every_three_months_or_by_usage_or_in_fractions_of_a_cent_is_not_the_plan() {
    let quarterly = price(&with(plan(), "/recurring/interval_count", json!(3))).unwrap();
    assert!(!quarterly.is_the_plan(), "$5.00 every three months");
    let metered = price(&with(plan(), "/recurring/usage_type", json!("metered"))).unwrap();
    assert!(!metered.is_the_plan(), "by usage Weft never reports");
    let half_a_cent = with(
        plan(),
        "/tiers/0",
        json!({ "up_to": 2, "flat_amount": 500, "unit_amount": null,
        "unit_amount_decimal": "0.5" }),
    );
    let said = price(&half_a_cent).unwrap_err().to_string();
    assert!(said.contains("unit_amount is 0.5 cents"), "{said}");
}

#[test]
fn follows_the_plans_item_beside_one_the_operator_added() {
    let both = |first: Value, second: Value| {
        subscription(&with(team_plan(), "/items/data", json!([first, second])), PLAN)
    };
    let read = both(item("si_support", "price_support", 1), item("si_1", PLAN, 3)).unwrap();
    assert_eq!((read.item.as_deref(), read.quantity), (Some("si_1"), 3), "not the one that comes first");
    let unclear = both(item("si_support", "price_support", 1), item("si_1", "price_before", 3)).unwrap_err();
    assert!(unclear.to_string().contains("without its item at price_plan"), "{unclear}");
}

#[test]
fn follows_the_only_item_of_a_team_left_on_the_price_before() {
    let read =
        subscription(&with(team_plan(), "/items/data", json!([item("si_1", "price_before", 3)])), PLAN);
    let read = read.unwrap();
    assert_eq!((read.item.as_deref(), read.quantity), (Some("si_1"), 3));
}

#[test]
fn a_plan_that_is_over_is_read_as_over_whatever_its_items_say() {
    let over = with(team_plan(), "/status", json!("canceled"));
    let read = subscription(&with(over, "/items/data", json!([])), PLAN).unwrap();
    assert_eq!((read.status.as_str(), read.item), ("canceled", None));
}

#[test]
fn leaves_what_the_operator_sells_besides_weft_alone() {
    let mut other = with(team_plan(), "/metadata", json!({}));
    assert_eq!(subscription(&other, PLAN).unwrap().team, None);
    other["items"]["data"] = json!([item("si_1", "price_a", 1), item("si_2", "price_b", 1)]);
    assert_eq!(subscription(&other, PLAN), Err(BillingError::NotOurs("subscription sub_1".to_owned())));
    // A payment made once is complete with no subscription, and its reference is the operator's own.
    let once = with(with(paid(), "/mode", json!("payment")), "/subscription", Value::Null);
    let read = checkout(&once).unwrap();
    assert_eq!((read.state, read.subscription), (CheckoutState::Complete, None));
}

#[test]
fn reads_the_period_from_the_item_or_the_subscription() {
    let newer = subscription(&team_plan(), PLAN).unwrap();
    assert_eq!(newer.period_end, Some(Timestamp::from_millis(1_767_225_600_000)));
    assert_eq!((newer.item.as_deref(), newer.quantity, newer.ends_at_period_end), (Some("si_1"), 3, true));
    assert_eq!(newer.team, Some(TeamId::parse("team_acme").unwrap()));
    let older = subscription(
        &json!({
            "id": "sub_1", "customer": { "id": "cus_1" }, "status": "past_due", "current_period_end": 10,
            "cancel_at_period_end": false, "items": { "data": [{ "id": "si_1", "quantity": 1 }] }
        }),
        PLAN,
    )
    .unwrap();
    assert_eq!((older.period_end, older.customer.as_str()), (Some(Timestamp::from_millis(10_000)), "cus_1"));
    assert_eq!(older.team, None, "made by something else");
}

#[test]
fn a_session_that_is_over_gives_no_link() {
    let mut over = paid();
    over["url"] = json!("https://checkout.stripe.com/c/pay/cs_1");
    let done = checkout(&over).unwrap();
    assert_eq!((done.state, done.url), (CheckoutState::Complete, None));
    assert_eq!(done.subscription.as_deref(), Some("sub_1"));
    let open = json!({ "id": "cs_2", "status": "open", "url": "https://checkout.stripe.com/x" });
    let open = checkout(&open).unwrap();
    assert_eq!(
        (open.state, open.url.as_deref()),
        (CheckoutState::Open, Some("https://checkout.stripe.com/x"))
    );
}

/// A paid invoice of a team's plan, as Stripe answers it.
fn invoice() -> Value {
    json!({
        "id": "in_1", "object": "invoice", "customer": "cus_1", "status": "paid", "amount_paid": 500,
        "status_transitions": { "finalized_at": 1_767_225_500, "paid_at": 1_767_225_600 },
        "parent": { "type": "subscription_details", "quote_details": null,
            "subscription_details": { "subscription": "sub_1", "metadata": { "weft_team": "team_acme" } } }
    })
}

#[test]
fn never_makes_up_a_field_a_paid_invoice_came_without() {
    let whole = CollectedInvoice {
        id: "in_1".to_owned(),
        subscription: Some("sub_1".to_owned()),
        cents: 500,
        paid_at: Timestamp::from_millis(1_767_225_600_000),
    };
    assert_eq!(paid_invoice(&invoice()), Ok(whole.clone()));
    let expanded = with(
        invoice(),
        "/parent/subscription_details/subscription",
        json!({ "id": "sub_1", "object": "subscription" }),
    );
    assert_eq!(paid_invoice(&expanded), Ok(whole.clone()));
    // One made by hand is for no subscription, and is listed so.
    let by_hand = "/parent /parent/subscription_details /parent/subscription_details/subscription";
    assert_eq!(read_without(&invoice(), paid_invoice), by_hand.split(' ').collect::<Vec<_>>());
    assert_eq!(
        paid_invoice(&with(invoice(), "/parent", Value::Null)),
        Ok(CollectedInvoice { subscription: None, ..whole })
    );
    for (at, what) in [
        ("/id", "an invoice without its id"),
        ("/amount_paid", "invoice in_1 without its amount_paid"),
        ("/status_transitions", "invoice in_1 without its paid_at"),
        ("/status_transitions/paid_at", "invoice in_1 without its paid_at"),
    ] {
        for lacking in [without(&invoice(), at), with(invoice(), at, Value::Null)] {
            let why = format!("Stripe answered {what}");
            assert_eq!(paid_invoice(&lacking), Err(BillingError::Refused(why)), "{at}");
        }
    }
}

#[test]
fn refuses_a_balance_transaction_without_its_id_or_amount_by_name() {
    let whole = json!({ "id": "cbt_1", "amount": -500, "description": "Weft referral" });
    let read = transaction(&whole).unwrap();
    assert_eq!(
        (read.id.as_str(), read.amount, read.description.as_deref()),
        ("cbt_1", -500, Some("Weft referral"))
    );
    for field in ["id", "amount"] {
        let why = format!("Stripe answered a balance transaction without its {field}");
        assert_eq!(
            transaction(&with(whole.clone(), &format!("/{field}"), Value::Null)),
            Err(BillingError::Refused(why))
        );
    }
    assert_eq!(transaction(&with(whole, "/description", Value::Null)).unwrap().description, None);
    assert_eq!(transaction(&json!({ "id": "cbt_1", "amount": -500 })).unwrap().description, None);
}

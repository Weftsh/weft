//! What the stand-in for Stripe sells and the invoices of what was paid for it, listed a page at a time as Stripe does;
//! and which of a customer's the adapter lists, in what order.

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde_json::{Value, json};
use weft_domain::TeamId;
use weft_domain::billing::monthly;
use weft_ports::{BillingError, BillingProvider};

use super::{Account, Answer, Hosted, PLAN, Shared, allowed, held, make, missing, no_customer, ok, run};

pub(super) async fn price(State(_): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    if id != PLAN {
        return missing(&format!("price: '{id}'"));
    }
    ok(
        json!({ "id": PLAN, "object": "price", "currency": "usd", "billing_scheme": "tiered", "tiers_mode": "graduated",
        "recurring": { "interval": "month", "interval_count": 1, "usage_type": "licensed" },
        "tiers": [{ "up_to": 2, "flat_amount": 500, "unit_amount": 0 }, { "up_to": null, "flat_amount": null, "unit_amount": 300 }] }),
    )
}

fn invoice(id: &str, customer: &str, subscription: Option<&str>, cents: u64, paid_at: u64) -> Value {
    json!({ "id": id, "object": "invoice", "customer": customer, "status": "paid", "amount_paid": cents,
        "status_transitions": { "paid_at": paid_at },
        "parent": subscription.map(|id| json!({ "type": "subscription_details",
            "subscription_details": { "subscription": id } })) })
}

/// The invoice of `subscription`'s first month, paid as it was made.
pub(super) fn of_a_plan(account: &mut Account, subscription: &Value) {
    let text = |field: &str| subscription[field].as_str().unwrap();
    let cents = monthly(subscription["items"]["data"][0]["quantity"].as_u64().unwrap()).cents;
    let made = invoice(&account.id("in"), text("customer"), Some(text("id")), cents, 1_767_225_600);
    account.invoices.insert(0, made);
}

/// As Stripe lists them: everybody's when no customer is named, and of every status when none is.
pub(super) async fn list(
    State(account): State<Shared>,
    headers: HeaderMap,
    Query(query): Query<Vec<(String, String)>>,
) -> Answer {
    if let Err(no) = allowed(&headers) {
        return no;
    }
    let account = held(&account);
    let asked = |name: &str| query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
    if let Some(gone) = asked("customer").filter(|asked| !account.customers.iter().any(|c| c == asked)) {
        return no_customer(gone);
    }
    let is = |invoice: &Value, field: &str| asked(field).is_none_or(|wanted| invoice[field] == wanted);
    let all: Vec<_> = account.invoices.iter().filter(|i| is(i, "customer") && is(i, "status")).collect();
    let from =
        asked("starting_after").map_or(0, |after| all.iter().position(|i| i["id"] == after).unwrap() + 1);
    let limit = asked("limit").map_or(10, |limit| limit.parse().unwrap());
    assert!((1..=100).contains(&limit), "Stripe lists 100 at most on a page, asked for {limit}");
    let until = all.len().min(from + limit);
    ok(json!({ "object": "list", "data": all[from..until], "has_more": until < all.len() }))
}

/// A customer, and `invoices` in Stripe, newest made first.
async fn customer_with(hosted: &Hosted, invoices: impl Fn(&str) -> Vec<Value>) -> String {
    let customer = hosted.make_customer(&TeamId::parse("team_acme").unwrap(), None).await.unwrap();
    held(&hosted.account).invoices = invoices(&customer);
    customer
}

async fn ids(hosted: &Hosted, customer: &str) -> Vec<String> {
    hosted.paid_invoices(customer).await.unwrap().into_iter().map(|invoice| invoice.id).collect()
}

#[test]
fn lists_what_was_paid_in_the_order_it_was_paid_not_made() {
    run(async {
        let (hosted, ()) = make().await;
        let customer = customer_with(&hosted, |customer| {
            vec![
                invoice("in_made_third", customer, None, 300, 20),
                invoice("in_made_second", customer, Some("sub_1"), 500, 20),
                invoice("in_made_first", customer, Some("sub_1"), 500, 30),
            ]
        })
        .await;
        assert_eq!(ids(&hosted, &customer).await, ["in_made_second", "in_made_third", "in_made_first"]);
    });
}

#[test]
fn lists_the_invoice_paid_first_from_behind_a_whole_page() {
    run(async {
        let (hosted, ()) = make().await;
        let customer = customer_with(&hosted, |customer| {
            (1..=101).rev().map(|n| invoice(&format!("in_{n}"), customer, None, 500, n)).collect()
        })
        .await;
        let listed = ids(&hosted, &customer).await;
        assert_eq!((listed.len(), listed[0].as_str(), listed[100].as_str()), (101, "in_1", "in_101"));
    });
}

#[test]
fn lists_a_paid_invoice_of_nothing_and_none_that_is_not_paid() {
    run(async {
        let (hosted, ()) = make().await;
        let customer = customer_with(&hosted, |customer| {
            let unpaid = ["draft", "open", "void", "uncollectible"].map(|status| {
                let mut unpaid = invoice(&format!("in_{status}"), customer, None, 0, 10);
                unpaid["status"] = json!(status);
                unpaid["status_transitions"]["paid_at"] = Value::Null;
                unpaid
            });
            [unpaid.to_vec(), vec![invoice("in_free", customer, Some("sub_1"), 0, 10)]].concat()
        })
        .await;
        let listed = hosted.paid_invoices(&customer).await.unwrap();
        let read: Vec<_> = listed.iter().map(|invoice| (invoice.id.as_str(), invoice.cents)).collect();
        assert_eq!(read, [("in_free", 0)]);
    });
}

/// Asked for with no customer, Stripe lists everybody's.
#[test]
fn never_asks_for_the_invoices_of_no_customer() {
    run(async {
        let (hosted, ()) = make().await;
        customer_with(&hosted, |customer| vec![invoice("in_1", customer, None, 500, 10)]).await;
        let said = hosted.paid_invoices("").await;
        assert!(matches!(said, Err(BillingError::NotFound(_))), "{said:?}");
    });
}

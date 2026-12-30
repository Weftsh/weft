//! `BillingEvents` against a stand-in for Stripe's webhook endpoints in this process: its contract, its pages, what a
//! key may not do, and answers that lack what Weft acts on.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use weft_ports::{BillingEndpoint, BillingEvents, BillingEventsError, MOST_PAGES};
use weft_reach::Trust;
use weft_testkit::billing_events::{EndpointsHost, events};

use super::Stripe;
use super::tests::{Answer, KEY, PLAN, allowed, form, missing, ok, run};

#[derive(Debug, Default)]
struct Account {
    endpoints: Vec<Value>,
    /// What Stripe answers whatever it is asked, in the place of the endpoints.
    says: Option<(u16, Value)>,
    lists: u64,
}

type Shared = Arc<Mutex<Account>>;

/// Stripe's own refusal, or what the case has it say.
fn before(account: &Account, headers: &HeaderMap) -> Result<(), Answer> {
    allowed(headers)?;
    let said = account.says.clone();
    said.map_or(Ok(()), |(status, body)| Err((StatusCode::from_u16(status).unwrap(), axum::Json(body))))
}

async fn list(
    State(account): State<Shared>,
    headers: HeaderMap,
    Query(query): Query<Vec<(String, String)>>,
) -> Answer {
    let mut account = account.lock().unwrap_or_else(PoisonError::into_inner);
    account.lists += 1;
    if let Err(said) = before(&account, &headers) {
        return said;
    }
    let asked = |name: &str| query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
    let all = &account.endpoints;
    let from =
        asked("starting_after").map_or(0, |after| all.iter().position(|e| e["id"] == after).unwrap() + 1);
    let until = all.len().min(from + asked("limit").map_or(10, |limit| limit.parse().unwrap()));
    ok(json!({ "object": "list", "data": all[from..until], "has_more": until < all.len() }))
}

async fn update(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: String,
) -> Answer {
    let mut account = account.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(said) = before(&account, &headers) {
        return said;
    }
    let Some(found) = account.endpoints.iter_mut().find(|e| e["id"] == *id) else {
        return missing(&format!("webhook endpoint: '{id}'"));
    };
    let form = form(&body);
    assert!(form.keys().all(|field| field.starts_with("enabled_events[")), "nothing else is sent: {form:?}");
    found["enabled_events"] = json!(form.values().collect::<Vec<_>>());
    ok(found.clone())
}

struct Hosted {
    stripe: Stripe,
    account: Shared,
}

impl BillingEvents for Hosted {
    async fn endpoints(&self) -> Result<Vec<BillingEndpoint>, BillingEventsError> {
        self.stripe.endpoints().await
    }
    async fn set_events(
        &self,
        id: &str,
        events: &BTreeSet<String>,
    ) -> Result<BillingEndpoint, BillingEventsError> {
        self.stripe.set_events(id, events).await
    }
}

impl EndpointsHost for Hosted {
    fn make_endpoint(&self, url: &str, enabled: bool, events: &BTreeSet<String>) -> String {
        let all = &mut self.account.lock().unwrap().endpoints;
        let id = format!("we_{}", all.len() + 1);
        let status = if enabled { "enabled" } else { "disabled" };
        all.push(json!({ "id": id, "object": "webhook_endpoint", "api_version": null, "livemode": false,
            "url": url, "status": status, "enabled_events": events }));
        id
    }
}

impl Hosted {
    /// What the list and the write answer when Stripe says `body` with `status`.
    async fn told(&self, status: u16, body: Value) -> [BillingEventsError; 2] {
        self.account.lock().unwrap().says = Some((status, body));
        let written = self.set_events("we_1", &events(&["invoice.paid"])).await;
        [self.endpoints().await.unwrap_err(), written.unwrap_err()]
    }
}

async fn make() -> (Hosted, ()) {
    let account = Shared::default();
    let app = Router::new()
        .route("/v1/webhook_endpoints", get(list))
        .route("/v1/webhook_endpoints/{id}", post(update))
        .with_state(Arc::clone(&account));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (Hosted { stripe: Stripe::at(&base, KEY, PLAN, &Trust::default()), account }, ())
}

weft_testkit::billing_events_contract!(async make(), run);

#[test]
fn reads_every_page_of_the_list() {
    run(async {
        let (hosted, ()) = make().await;
        let made: Vec<String> = (0..101)
            .map(|n| hosted.make_endpoint(&format!("https://example.com/{n}"), true, &events(&["*"])))
            .collect();
        let listed: Vec<String> = hosted.endpoints().await.unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(listed, made, "the last is on the second page");
        assert_eq!(hosted.account.lock().unwrap().lists, 2);
    });
}

#[test]
fn stops_at_a_list_that_never_ends() {
    run(async {
        let (hosted, ()) = make().await;
        hosted.account.lock().unwrap().says = Some((200, json!({ "data": [], "has_more": true })));
        let said = hosted.endpoints().await.unwrap_err().to_string();
        assert!(said.contains("more than 1000 pages"), "{said}");
        assert_eq!(hosted.account.lock().unwrap().lists, MOST_PAGES);
    });
}

/// Stripe's own words for a restricted key, with a made-up one: they show its start and its end.
#[test]
fn says_apart_that_the_key_may_not_do_this_and_never_a_part_of_the_key() {
    run(async {
        let (hosted, ()) = make().await;
        let shown = "rk_test_51Made********************Up9Z";
        let not_allowed = json!({ "error": { "type": "invalid_request_error", "message": format!(
            "The provided key '{shown}' does not have the required permissions for this endpoint.") } });
        for said in hosted.told(403, not_allowed).await {
            assert_eq!(said, BillingEventsError::NotAllowed);
            assert_eq!(said.to_string(), "the Stripe key may not do this");
        }
        let unknown = json!({ "error": { "message": format!("Invalid API Key provided: {shown}") } });
        for said in hosted.told(401, unknown).await {
            assert_eq!(said, BillingEventsError::Refused("it does not know the key".to_owned()));
        }
        let other = json!({ "error": { "message": "Invalid enabled_events" } });
        for said in hosted.told(400, other).await {
            assert_eq!(said, BillingEventsError::Refused("Invalid enabled_events".to_owned()));
        }
        for said in hosted.told(403, json!("Blocked by a proxy")).await {
            assert!(matches!(said, BillingEventsError::Unreachable(_)), "{said:?}");
        }
    });
}

#[test]
fn refuses_an_endpoint_without_what_weft_acts_on_by_its_name() {
    run(async {
        let (hosted, ()) = make().await;
        let whole = json!({ "id": "we_1", "url": "https://example.com", "status": "enabled", "enabled_events": ["*"] });
        for field in ["id", "url", "status", "enabled_events"] {
            let mut lacking = whole.clone();
            lacking.as_object_mut().unwrap().remove(field);
            // One body for both calls: a page of the one endpoint, which is itself read as the answer to the write.
            lacking["data"] = json!([lacking.clone()]);
            lacking["has_more"] = json!(false);
            for said in hosted.told(200, lacking).await {
                let why = format!("Stripe answered a webhook endpoint without its {field}");
                assert_eq!(said, BillingEventsError::Refused(why));
            }
        }
        for field in ["data", "has_more"] {
            let mut page = json!({ "data": [], "has_more": false });
            page.as_object_mut().unwrap().remove(field);
            let [said, _] = hosted.told(200, page).await;
            assert!(said.to_string().ends_with(&format!("without its {field}")), "{said}");
        }
    });
}

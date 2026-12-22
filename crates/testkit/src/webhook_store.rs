//! The `WebhookStore` contract: `weft_testkit::webhook_store_contract!((store, guard))`.

use std::time::Duration;

use weft_domain::{
    TeamId, Timestamp, WebhookDeliveryEnd, WebhookDeliveryStatus, WebhookEndpoint, WebhookEndpointId,
    WebhookEventType, WebhookUrl,
};
use weft_ports::WebhookStore;

fn team(name: &str) -> TeamId {
    TeamId::parse(name).unwrap()
}

fn id(name: &str) -> WebhookEndpointId {
    WebhookEndpointId::parse(name).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(1_000_000 + seconds * 1_000)
}

fn endpoint(of: &str, name: &str, events: &[WebhookEventType], enabled: bool) -> WebhookEndpoint {
    WebhookEndpoint {
        id: id(name),
        team: team(of),
        url: WebhookUrl::parse("https://hooks.example.com/weft").unwrap(),
        events: events.to_vec(),
        enabled,
        sealed_secret: b"sealed".to_vec(),
        created_at: at(1),
        updated_at: at(1),
    }
}

pub async fn keeps_each_teams_endpoints(store: &impl WebhookStore) {
    let succeeded = [WebhookEventType::DeploySucceeded];
    store.create(&endpoint("team_a", "whook_b", &succeeded, true)).await.unwrap();
    store.create(&endpoint("team_a", "whook_a", &succeeded, true)).await.unwrap();
    store.create(&endpoint("team_b", "whook_c", &succeeded, true)).await.unwrap();
    let listed = store.list(&team("team_a")).await.unwrap();
    assert_eq!(listed.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["whook_a", "whook_b"]);
    assert_eq!(store.get(&team("team_a"), &id("whook_a")).await.unwrap().unwrap().team, team("team_a"));
    assert_eq!(store.get(&team("team_b"), &id("whook_a")).await.unwrap(), None, "another team's id");
    changes_and_removes_its_own(store, listed, &succeeded).await;
}

async fn changes_and_removes_its_own(
    store: &impl WebhookStore,
    listed: Vec<WebhookEndpoint>,
    succeeded: &[WebhookEventType],
) {
    let mut changed = listed.into_iter().next().unwrap();
    changed.url = WebhookUrl::parse("https://hooks.example.com/other").unwrap();
    changed.events = vec![WebhookEventType::DeployFailed];
    changed.enabled = false;
    changed.updated_at = at(4);
    assert!(store.update(&changed).await.unwrap());
    let again = store.get(&team("team_a"), &id("whook_a")).await.unwrap().unwrap();
    assert_eq!(
        (again.url.to_url(), again.events, again.enabled, again.updated_at),
        ("https://hooks.example.com/other".to_owned(), vec![WebhookEventType::DeployFailed], false, at(4),)
    );
    assert!(!store.update(&endpoint("team_a", "whook_missing", succeeded, true)).await.unwrap());
    assert!(store.delete(&team("team_a"), &id("whook_b")).await.unwrap());
    assert!(!store.delete(&team("team_a"), &id("whook_b")).await.unwrap());
    assert!(!store.delete(&team("team_b"), &id("whook_a")).await.unwrap());
    assert!(store.get(&team("team_a"), &id("whook_a")).await.unwrap().is_some());
    assert!(
        store.get(&team("team_b"), &id("whook_c")).await.unwrap().is_some(),
        "the other team keeps its own"
    );
}

/// Which addresses are taken may narrow after an endpoint was saved: it is still its team's to see and to remove, and
/// no read of it fails.
pub async fn keeps_an_endpoint_whose_address_is_no_longer_taken(store: &impl WebhookStore) {
    let mut row = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    row.url = WebhookUrl { host: "127.0.0.1".to_owned(), port: None, path: "/weft".to_owned(), query: None };
    assert!(WebhookUrl::parse(&row.url.to_url()).is_err());
    store.create(&row).await.unwrap();
    assert_eq!(store.get(&row.team, &row.id).await.unwrap(), Some(row.clone()));
    assert_eq!(store.list(&row.team).await.unwrap(), [row.clone()]);
    assert!(store.delete(&row.team, &row.id).await.unwrap());
}

pub async fn replaces_the_sealed_secret(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    assert!(store.set_secret(&team("team_a"), &hook.id, b"rotated", at(8)).await.unwrap());
    let kept = store.get(&team("team_a"), &hook.id).await.unwrap().unwrap();
    assert_eq!(
        (kept.sealed_secret.as_slice(), kept.updated_at, kept.created_at),
        (b"rotated".as_slice(), at(8), at(1))
    );
    assert!(!store.set_secret(&team("team_a"), &id("whook_missing"), b"no", at(9)).await.unwrap());
    assert!(!store.set_secret(&team("team_b"), &hook.id, b"theirs", at(9)).await.unwrap());
    assert_eq!(store.get(&team("team_a"), &hook.id).await.unwrap().unwrap().sealed_secret, b"rotated");
}

pub async fn claims_the_oldest_due_delivery_and_holds_the_lease(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    let lease = Duration::from_secs(30);
    store
        .enqueue(&team("team_a"), &hook.id, WebhookEventType::DeployFailed, "msg_later", "{}", at(100))
        .await
        .unwrap();
    store
        .enqueue(&team("team_a"), &hook.id, WebhookEventType::DeploySucceeded, "msg_soon", "{}", at(10))
        .await
        .unwrap();
    let claimed = store.claim(at(10), lease, 1).await.unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!(
        (claimed[0].msg_id.as_str(), claimed[0].tries, claimed[0].status, claimed[0].due),
        ("msg_soon", 1, WebhookDeliveryStatus::Delivering, at(10).plus(lease)),
    );
    assert!(store.claim(at(20), lease, 5).await.unwrap().is_empty(), "leased, and the later one is not due");
    let again = store.claim(at(40), lease, 5).await.unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!((again[0].msg_id.as_str(), again[0].tries), ("msg_soon", 2));
}

pub async fn ends_only_the_try_it_holds(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    store
        .enqueue(&team("team_a"), &hook.id, WebhookEventType::DeploySucceeded, "msg_1", "{}", at(1))
        .await
        .unwrap();
    let claimed = store.claim(at(1), Duration::from_secs(30), 1).await.unwrap();
    let row = &claimed[0];
    let mut wrong = row.clone();
    wrong.tries = 99;
    let retry = WebhookDeliveryEnd::Retry { due: at(40), status_code: Some(500), error: "no".into() };
    assert!(!store.end(&wrong, retry.clone()).await.unwrap());
    assert!(store.end(row, retry).await.unwrap());
    let failed = store.deliveries(&team("team_a"), &hook.id, 1).await.unwrap();
    assert_eq!(
        (failed[0].status, failed[0].last_status_code, failed[0].last_error.as_deref()),
        (WebhookDeliveryStatus::Failed, Some(500), Some("no")),
    );
    assert!(store.claim(at(10), Duration::from_secs(30), 5).await.unwrap().is_empty());
    let retried = store.claim(at(40), Duration::from_secs(30), 1).await.unwrap();
    assert_eq!(retried[0].tries, 2);
    assert!(store.end(&retried[0], WebhookDeliveryEnd::Sent { at: at(41), status_code: 204 }).await.unwrap());
    assert!(
        store.claim(at(80), Duration::from_secs(30), 5).await.unwrap().is_empty(),
        "a sent delivery is done"
    );
    gives_up_the_next_delivery(store, &hook).await;
}

async fn gives_up_the_next_delivery(store: &impl WebhookStore, hook: &WebhookEndpoint) {
    store
        .enqueue(&team("team_a"), &hook.id, WebhookEventType::DeployFailed, "msg_2", "{}", at(90))
        .await
        .unwrap();
    let second = store.claim(at(90), Duration::from_secs(30), 1).await.unwrap();
    assert!(store.end(&second[0], WebhookDeliveryEnd::GaveUp { error: "a day".into() }).await.unwrap());
    let listed = store.deliveries(&team("team_a"), &hook.id, 10).await.unwrap();
    assert_eq!(listed[0].status, WebhookDeliveryStatus::GaveUp);
    assert!(store.claim(at(200), Duration::from_secs(30), 5).await.unwrap().is_empty());
}

pub async fn lists_deliveries_newest_first_for_that_endpoint(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    let other = endpoint("team_a", "whook_b", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    store.create(&other).await.unwrap();
    store
        .enqueue(&team("team_a"), &hook.id, WebhookEventType::DeploySucceeded, "msg_1", "{}", at(1))
        .await
        .unwrap();
    let second = store
        .enqueue(&team("team_a"), &hook.id, WebhookEventType::DeployFailed, "msg_2", "{}", at(2))
        .await
        .unwrap();
    let page = store.deliveries(&team("team_a"), &hook.id, 1).await.unwrap();
    assert_eq!((page.len(), page[0].id, page[0].msg_id.as_str()), (1, second, "msg_2"));
    assert!(store.deliveries(&team("team_a"), &other.id, 10).await.unwrap().is_empty());
    assert!(store.deliveries(&team("team_b"), &hook.id, 10).await.unwrap().is_empty());
}

pub async fn listening_is_the_enabled_endpoints_for_that_event(store: &impl WebhookStore) {
    store.create(&endpoint("team_a", "whook_on", &[WebhookEventType::DeploySucceeded], true)).await.unwrap();
    store
        .create(&endpoint("team_a", "whook_off", &[WebhookEventType::DeploySucceeded], false))
        .await
        .unwrap();
    store.create(&endpoint("team_a", "whook_other", &[WebhookEventType::DeployFailed], true)).await.unwrap();
    store
        .create(&endpoint("team_b", "whook_theirs", &[WebhookEventType::DeploySucceeded], true))
        .await
        .unwrap();
    let listening = store.listening(&team("team_a"), WebhookEventType::DeploySucceeded).await.unwrap();
    assert_eq!(listening.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["whook_on"]);
}

/// A metadata `update` must not overwrite `sealed_secret` or `created_at` from a stale read (rotate / reseal race).
pub async fn update_preserves_secret_and_created_at(store: &impl WebhookStore) {
    let mut hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    hook.created_at = at(1);
    store.create(&hook).await.unwrap();
    assert!(store.set_secret(&team("team_a"), &hook.id, b"rotated", at(8)).await.unwrap());
    let mut stale = hook.clone();
    stale.url = WebhookUrl::parse("https://hooks.example.com/other").unwrap();
    stale.sealed_secret = b"stale-overwrite".to_vec();
    stale.created_at = at(99);
    stale.updated_at = at(9);
    assert!(store.update(&stale).await.unwrap());
    let kept = store.get(&team("team_a"), &hook.id).await.unwrap().unwrap();
    assert_eq!(
        (kept.sealed_secret.as_slice(), kept.created_at, kept.url.to_url().as_str(), kept.updated_at),
        (b"rotated".as_slice(), at(1), "https://hooks.example.com/other", at(9)),
    );
}

pub async fn prunes_terminal_deliveries_past_the_kept_limit(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    let keep = weft_domain::WEBHOOK_DELIVERIES_KEPT;
    for n in 0..(keep + 3) {
        store
            .enqueue(
                &team("team_a"),
                &hook.id,
                WebhookEventType::DeploySucceeded,
                &format!("msg_{n}"),
                "{}",
                at(1),
            )
            .await
            .unwrap();
    }
    for _ in 0..(keep + 3) {
        let claimed = store.claim(at(1), Duration::from_secs(30), 1).await.unwrap();
        let row = &claimed[0];
        assert!(store.end(row, WebhookDeliveryEnd::Sent { at: at(2), status_code: 200 }).await.unwrap());
    }
    let listed = store.deliveries(&team("team_a"), &hook.id, keep + 10).await.unwrap();
    assert_eq!(listed.len(), keep);
    assert_eq!(listed[0].msg_id, format!("msg_{}", keep + 2));
}

#[macro_export]
macro_rules! webhook_store_contract {
    (async $make:expr, $run:path) => {
        mod webhook_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(webhook_store; async $make, $run;
                keeps_each_teams_endpoints,
                keeps_an_endpoint_whose_address_is_no_longer_taken,
                replaces_the_sealed_secret,
                claims_the_oldest_due_delivery_and_holds_the_lease,
                ends_only_the_try_it_holds,
                lists_deliveries_newest_first_for_that_endpoint,
                listening_is_the_enabled_endpoints_for_that_event,
                update_preserves_secret_and_created_at,
                prunes_terminal_deliveries_past_the_kept_limit);
        }
    };
    ($make:expr) => {
        mod webhook_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(webhook_store; sync $make;
                keeps_each_teams_endpoints,
                keeps_an_endpoint_whose_address_is_no_longer_taken,
                replaces_the_sealed_secret,
                claims_the_oldest_due_delivery_and_holds_the_lease,
                ends_only_the_try_it_holds,
                lists_deliveries_newest_first_for_that_endpoint,
                listening_is_the_enabled_endpoints_for_that_event,
                update_preserves_secret_and_created_at,
                prunes_terminal_deliveries_past_the_kept_limit);
        }
    };
}

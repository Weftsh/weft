//! The `WebhookStore` contract: `weft_testkit::webhook_store_contract!((store, guard))`.

use std::time::Duration;

use weft_domain::{
    MOST_WEBHOOKS, TeamId, Timestamp, WebhookChange, WebhookDeliveryEnd, WebhookDeliveryStatus,
    WebhookEndpoint, WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{WebhookMessage, WebhookQueued, WebhookStore};

fn team(name: &str) -> TeamId {
    TeamId::parse(name).unwrap()
}

fn id(name: &str) -> WebhookEndpointId {
    WebhookEndpointId::parse(name).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(1_000_000 + seconds * 1_000)
}

/// The most that may wait for one endpoint in these cases.
const MOST: usize = 300;

async fn queue_event(
    store: &impl WebhookStore,
    hook: &WebhookEndpoint,
    event: WebhookEventType,
    msg_id: &str,
    due: u64,
) -> WebhookQueued {
    let message = WebhookMessage { event, msg_id, payload: "{}", due: at(due) };
    store.enqueue(&hook.team, &hook.id, &message, MOST).await.unwrap()
}

async fn queue(store: &impl WebhookStore, hook: &WebhookEndpoint, msg_id: &str, due: u64) -> WebhookQueued {
    queue_event(store, hook, WebhookEventType::DeploySucceeded, msg_id, due).await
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
    changes_and_removes_its_own(store, listed).await;
}

async fn again_as(store: &impl WebhookStore, id: &WebhookEndpointId) -> WebhookEndpoint {
    store.get(&team("team_a"), id).await.unwrap().unwrap()
}

async fn changes_and_removes_its_own(store: &impl WebhookStore, listed: Vec<WebhookEndpoint>) {
    let hook = listed.into_iter().next().unwrap();
    let change = WebhookChange {
        url: Some(WebhookUrl::parse("https://hooks.example.com/other").unwrap()),
        events: Some(vec![WebhookEventType::DeployFailed]),
        enabled: Some(false),
    };
    let changed = store.change(&team("team_a"), &hook.id, &change, at(4)).await.unwrap().unwrap();
    let again = store.get(&team("team_a"), &id("whook_a")).await.unwrap().unwrap();
    assert_eq!(
        (again.url.to_url(), again.events, again.enabled, again.updated_at),
        ("https://hooks.example.com/other".to_owned(), vec![WebhookEventType::DeployFailed], false, at(4),)
    );
    assert_eq!(again_as(store, &hook.id).await, changed, "what it says is what it kept");
    assert_eq!(store.change(&team("team_a"), &id("whook_missing"), &change, at(4)).await.unwrap(), None);
    assert_eq!(
        store.change(&team("team_b"), &hook.id, &change, at(5)).await.unwrap(),
        None,
        "another team's"
    );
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
    queue_event(store, &hook, WebhookEventType::DeployFailed, "msg_later", 100).await;
    queue_event(store, &hook, WebhookEventType::DeploySucceeded, "msg_soon", 10).await;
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
    queue_event(store, &hook, WebhookEventType::DeploySucceeded, "msg_1", 1).await;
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
    queue_event(store, hook, WebhookEventType::DeployFailed, "msg_2", 90).await;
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
    queue_event(store, &hook, WebhookEventType::DeploySucceeded, "msg_1", 1).await;
    let second = queue_event(store, &hook, WebhookEventType::DeployFailed, "msg_2", 2).await;
    let WebhookQueued::Queued(second) = second else { panic!("{second:?}") };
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

/// A change writes the fields it names: not the secret or when it was made, and not a field another change at the same
/// time wrote. Turned off by one person as another changed its address, a webhook was on again.
pub async fn a_change_writes_only_what_it_names(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    assert!(store.set_secret(&team("team_a"), &hook.id, b"rotated", at(8)).await.unwrap());
    let off = WebhookChange { enabled: Some(false), ..WebhookChange::default() };
    store.change(&team("team_a"), &hook.id, &off, at(9)).await.unwrap().unwrap();
    let moved = WebhookChange {
        url: Some(WebhookUrl::parse("https://hooks.example.com/other").unwrap()),
        ..WebhookChange::default()
    };
    store.change(&team("team_a"), &hook.id, &moved, at(10)).await.unwrap().unwrap();
    let kept = store.get(&team("team_a"), &hook.id).await.unwrap().unwrap();
    assert_eq!(
        (kept.sealed_secret.as_slice(), kept.created_at, kept.url.to_url().as_str(), kept.updated_at),
        (b"rotated".as_slice(), at(1), "https://hooks.example.com/other", at(10)),
    );
    assert_eq!((kept.enabled, kept.events), (false, vec![WebhookEventType::DeploySucceeded]));
}

/// What `WebhookUrl::parse` refuses grew after some were kept: such a webhook was on no list, and counted still.
pub async fn an_address_no_longer_taken_is_shown_changed_and_removed(store: &impl WebhookStore) {
    let listens = [WebhookEventType::DeploySucceeded];
    let long = format!("https://hooks.example.com/weft?token={}", "a".repeat(3_000));
    for url in [long.as_str(), "https://hooks.example.com/a b?c=\"<d>", "https://10.0.0.1/weft"] {
        assert!(WebhookUrl::parse(url).is_err(), "{url}");
        let mut hook = endpoint("team_a", "whook_a", &listens, true);
        hook.url = WebhookUrl::kept(url).unwrap();
        store.create(&hook).await.unwrap();
        assert_eq!(store.list(&hook.team).await.unwrap(), [hook.clone()], "{url}");
        assert_eq!(store.listening(&hook.team, listens[0]).await.unwrap(), [hook.clone()], "{url}");
        assert_eq!(again_as(store, &hook.id).await, hook);
        let off = WebhookChange { enabled: Some(false), ..WebhookChange::default() };
        let changed = store.change(&hook.team, &hook.id, &off, at(2)).await.unwrap().unwrap();
        assert_eq!((changed.url, changed.enabled), (hook.url, false));
        assert!(store.delete(&hook.team, &hook.id).await.unwrap());
    }
}

pub async fn a_team_holds_no_more_than_the_most_webhooks(store: &impl WebhookStore) {
    for n in 0..MOST_WEBHOOKS {
        assert!(store.create(&endpoint("team_a", &format!("whook_{n}"), &[], true)).await.unwrap());
    }
    assert!(!store.create(&endpoint("team_a", "whook_more", &[], true)).await.unwrap());
    assert!(
        store.create(&endpoint("team_b", "whook_theirs", &[], true)).await.unwrap(),
        "another team's own"
    );
    assert_eq!(store.list(&team("team_a")).await.unwrap().len(), MOST_WEBHOOKS);
    assert!(store.delete(&team("team_a"), &id("whook_0")).await.unwrap());
    assert!(store.create(&endpoint("team_a", "whook_more", &[], true)).await.unwrap());
}

/// One team's thousand deliveries were all sent before the next team's one.
pub async fn hands_out_every_teams_first_before_any_teams_second(store: &impl WebhookStore) {
    let busy = endpoint("team_a", "whook_a", &[], true);
    let quiet = endpoint("team_b", "whook_b", &[], true);
    store.create(&busy).await.unwrap();
    store.create(&quiet).await.unwrap();
    for n in 0..10 {
        queue(store, &busy, &format!("msg_a{n}"), 1).await;
    }
    queue(store, &quiet, "msg_b0", 5).await;
    let lease = Duration::from_secs(30);
    let first: Vec<_> =
        store.claim(at(9), lease, 3).await.unwrap().into_iter().map(|row| row.msg_id).collect();
    assert_eq!(first, ["msg_a0", "msg_a1", "msg_b0"], "in its turn, though ten came before it");
    let rest = store.claim(at(9), lease, 20).await.unwrap();
    assert_eq!(rest.len(), 8, "a team alone is handed all of its own");
}

/// A report sent again, its answer lost, was a second event with a name of its own.
pub async fn queues_a_message_once(store: &impl WebhookStore) {
    let (hook, other) = two_endpoints(store).await;
    assert!(is_queued(&queue(store, &hook, "msg_1", 1).await));
    assert_eq!(queue(store, &hook, "msg_1", 2).await, WebhookQueued::Already);
    assert!(is_queued(&queue(store, &other, "msg_1", 2).await), "the other's own");
    send_one(store, at(2)).await;
    assert_eq!(queue(store, &hook, "msg_1", 4).await, WebhookQueued::Already, "sent already");
}

pub async fn queues_nothing_for_an_endpoint_that_is_gone(store: &impl WebhookStore) {
    let (hook, _) = two_endpoints(store).await;
    assert!(is_queued(&queue(store, &hook, "msg_1", 1).await));
    assert!(store.delete(&hook.team, &hook.id).await.unwrap());
    assert_eq!(queue(store, &hook, "msg_2", 5).await, WebhookQueued::Gone);
    let left = store.deliveries(&hook.team, &hook.id, 10).await.unwrap();
    assert!(left.is_empty(), "its deliveries went with it");
}

pub async fn holds_what_waits_for_an_endpoint_to_its_most(store: &impl WebhookStore) {
    let (hook, other) = two_endpoints(store).await;
    assert!(is_queued(&queue_to_two(store, &hook, "msg_1").await));
    assert!(is_queued(&queue_to_two(store, &hook, "msg_2").await));
    assert_eq!(queue_to_two(store, &hook, "msg_3").await, WebhookQueued::Full);
    let again = queue_to_two(store, &hook, "msg_2").await;
    assert_eq!(again, WebhookQueued::Already, "it waits, so nothing is refused");
    assert!(is_queued(&queue_to_two(store, &other, "msg_3").await), "the other's own");
}

pub async fn has_room_for_a_delivery_once_one_is_sent(store: &impl WebhookStore) {
    let (hook, _) = two_endpoints(store).await;
    queue_to_two(store, &hook, "msg_1").await;
    queue_to_two(store, &hook, "msg_2").await;
    let sending = store.claim(at(1), Duration::from_secs(30), 1).await.unwrap();
    assert_eq!(queue_to_two(store, &hook, "msg_3").await, WebhookQueued::Full, "one being sent waits still");
    let sent = WebhookDeliveryEnd::Sent { at: at(2), status_code: 200 };
    assert!(store.end(&sending[0], sent).await.unwrap());
    assert!(is_queued(&queue_to_two(store, &hook, "msg_3").await), "one was sent");
}

async fn two_endpoints(store: &impl WebhookStore) -> (WebhookEndpoint, WebhookEndpoint) {
    let two = (endpoint("team_a", "whook_a", &[], true), endpoint("team_a", "whook_b", &[], true));
    store.create(&two.0).await.unwrap();
    store.create(&two.1).await.unwrap();
    two
}

/// Queues `msg_id` where two deliveries may wait.
async fn queue_to_two(store: &impl WebhookStore, hook: &WebhookEndpoint, msg_id: &str) -> WebhookQueued {
    let event = WebhookEventType::DeploySucceeded;
    let message = WebhookMessage { event, msg_id, payload: "{}", due: at(1) };
    store.enqueue(&hook.team, &hook.id, &message, 2).await.unwrap()
}

/// The oldest due at `now`, sent.
async fn send_one(store: &impl WebhookStore, now: Timestamp) {
    let claimed = store.claim(now, Duration::from_secs(30), 1).await.unwrap();
    let sent = WebhookDeliveryEnd::Sent { at: now, status_code: 200 };
    assert!(store.end(&claimed[0], sent).await.unwrap());
}

fn is_queued(answer: &WebhookQueued) -> bool {
    matches!(answer, WebhookQueued::Queued(_))
}

pub async fn prunes_terminal_deliveries_past_the_kept_limit(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[WebhookEventType::DeploySucceeded], true);
    store.create(&hook).await.unwrap();
    let keep = weft_domain::WEBHOOK_DELIVERIES_KEPT;
    for n in 0..(keep + 3) {
        queue(store, &hook, &format!("msg_{n}"), 1).await;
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
                a_change_writes_only_what_it_names,
                an_address_no_longer_taken_is_shown_changed_and_removed,
                a_team_holds_no_more_than_the_most_webhooks,
                hands_out_every_teams_first_before_any_teams_second,
                queues_a_message_once,
                queues_nothing_for_an_endpoint_that_is_gone,
                holds_what_waits_for_an_endpoint_to_its_most,
                has_room_for_a_delivery_once_one_is_sent,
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
                a_change_writes_only_what_it_names,
                an_address_no_longer_taken_is_shown_changed_and_removed,
                a_team_holds_no_more_than_the_most_webhooks,
                hands_out_every_teams_first_before_any_teams_second,
                queues_a_message_once,
                queues_nothing_for_an_endpoint_that_is_gone,
                holds_what_waits_for_an_endpoint_to_its_most,
                has_room_for_a_delivery_once_one_is_sent,
                prunes_terminal_deliveries_past_the_kept_limit);
        }
    };
}

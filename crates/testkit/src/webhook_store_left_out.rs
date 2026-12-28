//! The part of the `WebhookStore` contract about when an event was last left out of an endpoint's deliveries (decision
//! 0236): `weft_testkit::left_out_webhooks_contract!((store, guard))`.

use weft_domain::{WebhookChange, WebhookEndpoint, WebhookEventType, WebhookUrl};
use weft_ports::WebhookStore;

use crate::webhook_store::{at, endpoint, team};

const EVENT: WebhookEventType = WebhookEventType::DeploySucceeded;

async fn made(store: &impl WebhookStore, of: &str, name: &str) -> WebhookEndpoint {
    let hook = endpoint(of, name, &[EVENT], true);
    assert!(store.create(&hook).await.unwrap());
    hook
}

async fn kept(store: &impl WebhookStore, hook: &WebhookEndpoint) -> WebhookEndpoint {
    store.get(&hook.team, &hook.id).await.unwrap().unwrap()
}

/// Every way an endpoint is read says it, and that nothing else of it changed.
pub async fn keeps_the_latest_time_an_event_was_left_out(store: &impl WebhookStore) {
    let hook = made(store, "team_a", "whook_a").await;
    assert_eq!(kept(store, &hook).await.left_out_at, None);
    for (told, latest) in [(20, 20), (50, 50), (30, 50), (50, 50)] {
        store.left_out(&hook.team, &hook.id, at(told)).await.unwrap();
        let expected = WebhookEndpoint { left_out_at: Some(at(latest)), ..hook.clone() };
        assert_eq!(kept(store, &hook).await, expected, "told {told}");
        assert_eq!(store.list(&hook.team).await.unwrap(), std::slice::from_ref(&expected));
        assert_eq!(store.listening(&hook.team, EVENT).await.unwrap(), std::slice::from_ref(&expected));
        assert_eq!(store.missing(EVENT, &[(&hook.team, "msg_1")]).await.unwrap(), [(0, expected)]);
    }
}

pub async fn an_event_left_out_of_one_endpoint_is_said_of_no_other(store: &impl WebhookStore) {
    let hook = made(store, "team_a", "whook_a").await;
    let others = [made(store, "team_a", "whook_b").await, made(store, "team_b", "whook_c").await];
    store.left_out(&hook.team, &hook.id, at(20)).await.unwrap();
    store.left_out(&team("team_b"), &hook.id, at(90)).await.unwrap();
    assert_eq!(kept(store, &hook).await.left_out_at, Some(at(20)), "another team tells nothing of it");
    for other in &others {
        assert_eq!(&kept(store, other).await, other);
    }
    assert!(store.delete(&hook.team, &hook.id).await.unwrap());
    store.left_out(&hook.team, &hook.id, at(30)).await.unwrap();
    assert_eq!(store.get(&hook.team, &hook.id).await.unwrap(), None, "one that is gone stays gone");
}

pub async fn a_change_leaves_when_an_event_was_left_out(store: &impl WebhookStore) {
    let hook = made(store, "team_a", "whook_a").await;
    store.left_out(&hook.team, &hook.id, at(20)).await.unwrap();
    let url = WebhookUrl::parse("https://hooks.example.com/other").unwrap();
    for change in [
        WebhookChange { url: Some(url), ..WebhookChange::default() },
        WebhookChange { events: Some(vec![WebhookEventType::DeployFailed]), ..WebhookChange::default() },
        WebhookChange { enabled: Some(false), ..WebhookChange::default() },
        WebhookChange { enabled: Some(true), ..WebhookChange::default() },
    ] {
        let changed = store.change(&hook.team, &hook.id, &change, at(40)).await.unwrap().unwrap();
        assert_eq!(changed.left_out_at, Some(at(20)), "{change:?}");
    }
    assert!(store.set_secret(&hook.team, &hook.id, b"rotated", at(41)).await.unwrap());
    assert_eq!(kept(store, &hook).await.left_out_at, Some(at(20)));
}

#[macro_export]
macro_rules! left_out_webhooks_contract {
    (async $make:expr, $run:path) => {
        mod left_out_webhooks_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(webhook_store_left_out; async $make, $run;
                keeps_the_latest_time_an_event_was_left_out,
                an_event_left_out_of_one_endpoint_is_said_of_no_other,
                a_change_leaves_when_an_event_was_left_out);
        }
    };
    ($make:expr) => {
        mod left_out_webhooks_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(webhook_store_left_out; sync $make;
                keeps_the_latest_time_an_event_was_left_out,
                an_event_left_out_of_one_endpoint_is_said_of_no_other,
                a_change_leaves_when_an_event_was_left_out);
        }
    };
}

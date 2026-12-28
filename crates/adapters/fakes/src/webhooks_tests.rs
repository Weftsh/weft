use std::time::Duration;

use weft_domain::{
    TeamId, Timestamp, WebhookChange, WebhookDeliveryEnd, WebhookDeliveryStatus, WebhookEndpoint,
    WebhookEndpointId, WebhookEventType, WebhookUrl,
};
use weft_ports::{SealedKind, SealedValues, WebhookMessage, WebhookPostError, WebhookPoster, WebhookStore};
use weft_testkit::block_on;

use super::MemoryWebhooks;
use crate::MemoryWebhookPoster;

fn team(n: u8) -> TeamId {
    TeamId::parse(&format!("team_{n}")).unwrap()
}

fn endpoint(n: u8, sealed: &[u8]) -> WebhookEndpoint {
    let id = WebhookEndpointId::parse(&format!("whook_{n}")).unwrap();
    WebhookEndpoint {
        id,
        team: team(n),
        url: WebhookUrl::parse("https://hooks.example.com/x").unwrap(),
        events: vec![WebhookEventType::DeploySucceeded],
        enabled: true,
        sealed_secret: sealed.to_vec(),
        created_at: Timestamp::from_millis(1),
        updated_at: Timestamp::from_millis(1),
        left_out_at: None,
    }
}

fn queue(
    store: &MemoryWebhooks,
    endpoint: &WebhookEndpointId,
    event: WebhookEventType,
    msg_id: &str,
    due: Timestamp,
) {
    let message = WebhookMessage { event, msg_id, payload: "{}", due };
    block_on(store.enqueue(&team(1), endpoint, &message, 300)).unwrap();
}

#[test]
fn claim_takes_the_oldest_due_and_end_keeps_only_that_try() {
    let store = MemoryWebhooks::default();
    let now = Timestamp::from_millis(5_000);
    let later = now.plus(Duration::from_secs(30));
    block_on(store.create(&endpoint(1, b"a"))).unwrap();
    queue(&store, &endpoint(1, b"a").id, WebhookEventType::DeployFailed, "msg_b", later);
    queue(&store, &endpoint(1, b"a").id, WebhookEventType::DeploySucceeded, "msg_a", now);
    let claimed = block_on(store.claim(now, Duration::from_secs(60), 1)).unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed.first().unwrap().msg_id, "msg_a");
    assert_eq!(claimed.first().unwrap().tries, 1);
    assert!(block_on(store.claim(now, Duration::from_secs(60), 5)).unwrap().is_empty());
    let stale = claimed.first().unwrap().clone();
    assert!(
        block_on(
            store.end(
                &stale,
                WebhookDeliveryEnd::Retry { due: now, status_code: Some(500), error: "no".into() },
            )
        )
        .unwrap()
    );
    let mut wrong = stale;
    wrong.tries = 99;
    assert!(!block_on(store.end(&wrong, WebhookDeliveryEnd::GaveUp { error: "no".into() })).unwrap());
    let rows = block_on(store.deliveries(&team(1), &endpoint(1, b"").id, 10)).unwrap();
    assert_eq!(rows.first().unwrap().status, WebhookDeliveryStatus::Failed);
}

#[test]
fn sealed_pages_webhook_secrets_and_reseals_only_the_bytes_it_read() {
    let store = MemoryWebhooks::default();
    for n in 1..=5 {
        block_on(store.create(&endpoint(n, &[n, 0, 255, n]))).unwrap();
    }
    let page = block_on(store.sealed(SealedKind::WebhookSecrets, None, 2)).unwrap();
    assert_eq!(page.len(), 2);
    let next =
        block_on(store.sealed(SealedKind::WebhookSecrets, page.last().map(|value| &value.at), 10)).unwrap();
    assert_eq!(next.len(), 3);
    assert!(block_on(store.sealed(SealedKind::Variables, None, 10)).unwrap().is_empty());
    let first = page.first().unwrap();
    assert!(block_on(store.reseal(first, b"new")).unwrap());
    assert!(!block_on(store.reseal(first, b"newer")).unwrap());
    let again = block_on(store.sealed(SealedKind::WebhookSecrets, None, 1)).unwrap();
    assert_eq!(again.first().unwrap().sealed, b"new");
}

#[test]
fn the_poster_records_the_post_and_refuses_what_it_was_told() {
    let poster = MemoryWebhookPoster::succeeding();
    assert_eq!(
        block_on(poster.post("https://hooks.example.com/x", &[("webhook-id", "msg_1")], b"{}")),
        Ok(200)
    );
    poster.fail_http(500);
    assert_eq!(
        block_on(poster.post("https://hooks.example.com/x", &[], b"{}")),
        Err(WebhookPostError::Http(500))
    );
    poster.fail_private();
    assert_eq!(block_on(poster.post("https://10.0.0.1/x", &[], b"{}")), Err(WebhookPostError::Private));
    poster.succeed(204);
    assert_eq!(block_on(poster.post("https://hooks.example.com/x", &[], b"ok")), Ok(204));
    assert_eq!(poster.posts().len(), 4);
    assert_eq!(poster.posts().first().unwrap().headers.first().unwrap().0, "webhook-id");
}

weft_testkit::webhook_store_contract!((MemoryWebhooks::default(), ()));
weft_testkit::missing_webhooks_contract!((MemoryWebhooks::default(), ()));
weft_testkit::left_out_webhooks_contract!((MemoryWebhooks::default(), ()));
weft_testkit::sealed_values_contract!(WebhookSecrets; (MemoryWebhooks::default(), ()));

#[test]
fn debug_shows_no_sealed_bytes() {
    let store = MemoryWebhooks::default();
    block_on(store.create(&endpoint(1, b"whsec_hidden"))).unwrap();
    let shown = format!("{store:?}");
    assert!(shown.contains("endpoints"));
    assert!(!shown.contains("whsec_hidden"));
}

#[test]
fn a_change_keeps_a_secret_rotated_before_it() {
    let store = MemoryWebhooks::default();
    let mut hook = endpoint(1, b"sealed-old");
    hook.created_at = Timestamp::from_millis(10);
    block_on(store.create(&hook)).unwrap();
    assert!(
        block_on(store.set_secret(&team(1), &hook.id, b"sealed-new", Timestamp::from_millis(20))).unwrap()
    );
    let url = Some(WebhookUrl::parse("https://hooks.example.com/next").unwrap());
    let change = WebhookChange { url, ..WebhookChange::default() };
    assert!(
        block_on(store.change(&team(1), &hook.id, &change, Timestamp::from_millis(30))).unwrap().is_some()
    );
    let kept = block_on(store.get(&team(1), &hook.id)).unwrap().unwrap();
    assert_eq!(kept.sealed_secret, b"sealed-new");
    assert_eq!(kept.created_at, Timestamp::from_millis(10));
    assert_eq!(kept.url.to_url(), "https://hooks.example.com/next");
    assert_eq!(kept.updated_at, Timestamp::from_millis(30));
}

/// What the application's tests read for a row another release wrote.
#[test]
fn an_endpoint_made_unreadable_is_in_no_list_and_refused_alone() {
    let store = MemoryWebhooks::default();
    let hook = endpoint(1, b"a");
    block_on(store.create(&hook)).unwrap();
    store.make_unreadable(&hook.id);
    assert!(block_on(store.list(&team(1))).unwrap().is_empty());
    assert!(block_on(store.listening(&team(1), WebhookEventType::DeploySucceeded)).unwrap().is_empty());
    assert!(block_on(store.get(&team(1), &hook.id)).is_err());
}

#[test]
fn end_prunes_deliveries_past_the_kept_limit() {
    let store = MemoryWebhooks::default();
    let hook = endpoint(1, b"a");
    block_on(store.create(&hook)).unwrap();
    let now = Timestamp::from_millis(1_000);
    for n in 0..(weft_domain::WEBHOOK_DELIVERIES_KEPT + 5) {
        queue(&store, &hook.id, WebhookEventType::DeploySucceeded, &format!("msg_{n}"), now);
    }
    for _ in 0..(weft_domain::WEBHOOK_DELIVERIES_KEPT + 5) {
        let claimed = block_on(store.claim(now, Duration::from_secs(30), 1)).unwrap();
        let row = claimed.first().unwrap();
        assert!(block_on(store.end(row, WebhookDeliveryEnd::Sent { at: now, status_code: 200 })).unwrap());
    }
    let kept =
        block_on(store.deliveries(&team(1), &hook.id, weft_domain::WEBHOOK_DELIVERIES_KEPT + 10)).unwrap();
    assert_eq!(kept.len(), weft_domain::WEBHOOK_DELIVERIES_KEPT);
    assert_eq!(kept.first().unwrap().msg_id, format!("msg_{}", weft_domain::WEBHOOK_DELIVERIES_KEPT + 4));
}

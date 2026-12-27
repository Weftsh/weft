use std::sync::Arc;
use std::time::Duration;

use weft_adapter_crypto::StandardWebhooks;
use weft_adapter_fakes::{ManualClock, MemoryWebhookPoster, MemoryWebhooks, SequentialIds, TestSealer};
use weft_domain::{
    Timestamp, WEBHOOK_GIVE_UP_AFTER, WEBHOOK_ID_HEADER, WEBHOOK_SIGNATURE_HEADER, WEBHOOK_TIMESTAMP_HEADER,
    WebhookDeliveryStatus, WebhookEndpointId, WebhookEventType,
};
use weft_ports::{Clock, KeyId, SealedKind, Sealer, WebhookSigner, WebhookStore};
use weft_testkit::block_on;

use super::{WHEN, World, create, header, team};
use crate::key_ring::{KeyRing, Keyed};
use crate::rekey::Rekey;
use crate::webhooks::{DeliveryPass, Happened, Webhooks, WebhooksError, secret_context};

#[test]
fn emit_queues_one_delivery_per_listening_endpoint() {
    let world = World::at(WHEN);
    let listening = create(&world, "https://hooks.example.com/a");
    let other = block_on(world.webhooks().create(
        &team("team_a"),
        "https://hooks.example.com/b",
        &[WebhookEventType::DeployFailed],
        true,
    ))
    .unwrap();
    let quiet = block_on(world.webhooks().create(
        &team("team_a"),
        "https://hooks.example.com/c",
        &[WebhookEventType::DeploySucceeded],
        false,
    ))
    .unwrap();
    assert_eq!(
        block_on(world.webhooks().emit(
            &team("team_a"),
            WebhookEventType::DeploySucceeded,
            "rev_1",
            r#"{"project":"shop"}"#
        ))
        .unwrap(),
        1
    );
    let rows = block_on(world.webhooks().deliveries(&team("team_a"), &listening.endpoint.id)).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows.first().unwrap().payload.contains(r#""type":"deploy.succeeded""#));
    assert!(rows.first().unwrap().payload.contains(r#""project":"shop""#));
    assert!(block_on(world.webhooks().deliveries(&team("team_a"), &other.endpoint.id)).unwrap().is_empty());
    assert!(block_on(world.webhooks().deliveries(&team("team_a"), &quiet.endpoint.id)).unwrap().is_empty());
    assert_eq!(
        block_on(world.webhooks().emit(&team("team_b"), WebhookEventType::DeploySucceeded, "rev_1", "{}"))
            .unwrap(),
        0
    );
}

/// A clock that moves on by a millisecond at each read, as a real one does between two statements.
#[derive(Debug)]
struct Ticking(ManualClock);

impl Clock for Ticking {
    fn now(&self) -> Timestamp {
        self.0.advance(Duration::from_millis(1));
        self.0.now()
    }
}

type OnTicking<'a> =
    Webhooks<'a, MemoryWebhooks, MemoryWebhookPoster, StandardWebhooks, TestSealer, SequentialIds, Ticking>;

/// Two endpoints of one team are told of one event by `tell`: under one `webhook-id` both get the same body, due at the
/// same time.
fn both_are_told_the_same(tell: impl Fn(&OnTicking<'_>) -> Result<usize, WebhooksError>) {
    let world = World::at(WHEN);
    let hooks = ["a", "b"].map(|path| create(&world, &format!("https://hooks.example.com/{path}")));
    let clock = Ticking(ManualClock::at(WHEN));
    let World { store, poster, signer, seal, ids, .. } = &world;
    assert_eq!(tell(&Webhooks { store, poster, signer, seal, ids, clock: &clock }), Ok(2));
    let [a, b] = hooks.map(|hook| {
        let rows = block_on(world.webhooks().deliveries(&team("team_a"), &hook.endpoint.id)).unwrap();
        rows.into_iter().map(|row| (row.msg_id, row.payload, row.due)).collect::<Vec<_>>()
    });
    assert_eq!(a.len(), 1);
    assert_eq!(a, b);
}

#[test]
fn every_endpoint_an_event_is_emitted_to_gets_the_same_body() {
    let event = WebhookEventType::DeploySucceeded;
    both_are_told_the_same(|webhooks| block_on(webhooks.emit(&team("team_a"), event, "rev_1", "{}")));
}

#[test]
fn every_endpoint_that_missed_an_event_gets_the_same_body() {
    let missed = [Happened { team: team("team_a"), about: "rev_1".into(), data_json: "{}".into() }];
    both_are_told_the_same(|webhooks| {
        block_on(webhooks.emit_missing(WebhookEventType::DeploySucceeded, &missed))
    });
}

#[test]
fn deliver_signs_and_posts_standard_webhooks_headers() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://Hooks.Example.com/weft");
    block_on(world.webhooks().test(&team("team_a"), &shown.endpoint.id, None)).unwrap();
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!(pass, DeliveryPass { sent: 1, ..DeliveryPass::default() });
    let post = world.poster.posts().into_iter().next().unwrap();
    assert_eq!(post.url, "https://hooks.example.com/weft");
    let names: Vec<_> = post.headers.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec![WEBHOOK_ID_HEADER, WEBHOOK_TIMESTAMP_HEADER, WEBHOOK_SIGNATURE_HEADER]);
    assert_eq!(header(&post, WEBHOOK_TIMESTAMP_HEADER), "1614265330");
    let body = std::str::from_utf8(&post.body).unwrap();
    let signed =
        StandardWebhooks.sign(&shown.secret, header(&post, WEBHOOK_ID_HEADER), 1_614_265_330, body).unwrap();
    assert_eq!(header(&post, WEBHOOK_SIGNATURE_HEADER), format!("v1,{signed}"));
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &shown.endpoint.id)).unwrap();
    assert_eq!(row.first().unwrap().status, WebhookDeliveryStatus::Succeeded);
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().sent, 0);
}

#[test]
fn a_failed_post_is_retried_with_backoff_then_sent() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    block_on(world.webhooks().test(
        &team("team_a"),
        &shown.endpoint.id,
        Some(WebhookEventType::DeployFailed),
    ))
    .unwrap();
    world.poster.fail_http(500);
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!(pass.retrying, 1);
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &shown.endpoint.id)).unwrap();
    let failed = row.first().unwrap();
    assert_eq!(failed.status, WebhookDeliveryStatus::Failed);
    assert_eq!(failed.tries, 1);
    assert_eq!(failed.last_status_code, Some(500));
    assert_eq!(failed.due, world.clock.now().plus(Duration::from_secs(60)));
    world.clock.advance(Duration::from_secs(59));
    assert_eq!(block_on(world.webhooks().deliver()).unwrap(), DeliveryPass::default());
    world.clock.advance(Duration::from_secs(1));
    world.poster.succeed(204);
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().sent, 1);
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &shown.endpoint.id)).unwrap();
    assert_eq!(row.first().unwrap().status, WebhookDeliveryStatus::Succeeded);
    assert_eq!(row.first().unwrap().last_status_code, Some(204));
}

#[test]
fn a_delivery_gives_up_after_a_day() {
    let world = World::at(1_000);
    let shown = create(&world, "https://hooks.example.com/weft");
    block_on(world.webhooks().test(&team("team_a"), &shown.endpoint.id, None)).unwrap();
    world.clock.advance(WEBHOOK_GIVE_UP_AFTER + Duration::from_millis(1));
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!(pass.gave_up, 1);
    assert!(world.poster.posts().is_empty());
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &shown.endpoint.id)).unwrap();
    assert_eq!(row.first().unwrap().status, WebhookDeliveryStatus::GaveUp);
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().gave_up, 0);
}

#[test]
fn a_removed_endpoint_is_sent_nothing_and_a_private_answer_is_retried() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    block_on(world.webhooks().emit(&team("team_a"), WebhookEventType::DeploySucceeded, "rev_1", "{}"))
        .unwrap();
    assert!(block_on(world.webhooks().delete(&team("team_a"), &shown.endpoint.id)).unwrap());
    assert_eq!(block_on(world.webhooks().deliver()).unwrap(), DeliveryPass::default());
    assert!(world.poster.posts().is_empty());

    let shown = create(&world, "https://hooks.example.com/again");
    block_on(world.webhooks().test(&team("team_a"), &shown.endpoint.id, None)).unwrap();
    world.poster.fail_private();
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().retrying, 1);
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &shown.endpoint.id)).unwrap();
    assert!(row.first().unwrap().last_error.as_deref().unwrap().contains("private"));
    assert_eq!(world.poster.posts().len(), 1);
}

#[test]
fn a_secret_that_will_not_open_or_sign_is_retried() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    let id = shown.endpoint.id;
    block_on(world.webhooks().test(&team("team_a"), &id, None)).unwrap();
    let now = world.clock.now();
    block_on(world.store.set_secret(&team("team_a"), &id, b"not-sealed", now)).unwrap();
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().retrying, 1);
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &id)).unwrap();
    assert!(row.first().unwrap().last_error.as_deref().unwrap().contains("does not open"));

    let sealed = world.seal.seal("nope", &secret_context(&team("team_a"), &id));
    block_on(world.store.set_secret(&team("team_a"), &id, &sealed, now)).unwrap();
    // The failed row is due a minute out; move the clock and sign the bad secret.
    world.clock.advance(Duration::from_secs(60));
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().retrying, 1);
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &id)).unwrap();
    assert!(row.first().unwrap().last_error.as_deref().unwrap().contains("whsec_"));
    assert!(!row.first().unwrap().last_error.as_deref().unwrap().contains("nope"));
}

#[test]
fn debug_hides_the_signing_secret() {
    let world = World { seal: TestSealer::under("super-secret-key"), ..World::at(WHEN) };
    let shown = create(&world, "https://hooks.example.com/weft");
    let debug = format!("{shown:?} {:?}", world.webhooks());
    assert!(!debug.contains(&shown.secret));
    assert!(!debug.contains("whsec_"));
    assert!(!debug.contains("super-secret-key"));
}

#[test]
fn resealing_opens_under_the_new_key() {
    let world = World { seal: TestSealer::under("old"), ..World::at(WHEN) };
    let shown = create(&world, "https://hooks.example.com/weft");
    let ring = KeyRing::switched(
        Keyed::new(KeyId::parse("new").unwrap(), Arc::new(TestSealer::under("new"))),
        Keyed::new(KeyId::parse("old").unwrap(), Arc::new(TestSealer::under("old"))),
    );
    let rekey = Rekey { values: &world.store, ring: &ring };
    assert_eq!(block_on(rekey.pass(SealedKind::WebhookSecrets)).unwrap().resealed, 1);
    let endpoint = block_on(world.webhooks().get(&team("team_a"), &shown.endpoint.id)).unwrap().unwrap();
    let opened = TestSealer::under("new")
        .open(&endpoint.sealed_secret, &secret_context(&team("team_a"), &endpoint.id));
    assert_eq!(opened.unwrap(), shown.secret);
    assert!(
        world.seal.open(&endpoint.sealed_secret, &secret_context(&team("team_a"), &endpoint.id)).is_err()
    );
}

#[test]
fn secret_context_names_the_team_and_endpoint() {
    let id = WebhookEndpointId::parse("whook_1").unwrap();
    assert_eq!(secret_context(&team("team_a"), &id), "team/team_a/webhook/whook_1");
    assert_ne!(secret_context(&team("team_b"), &id), secret_context(&team("team_a"), &id));
}

#[test]
fn a_disabled_endpoint_gives_up_queued_deliveries() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    block_on(world.webhooks().emit(&team("team_a"), WebhookEventType::DeploySucceeded, "rev_1", "{}"))
        .unwrap();
    block_on(world.webhooks().update(&team("team_a"), &shown.endpoint.id, None, None, Some(false))).unwrap();
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!(pass.gave_up, 1);
    assert!(world.poster.posts().is_empty());
    let row = block_on(world.webhooks().deliveries(&team("team_a"), &shown.endpoint.id)).unwrap();
    assert_eq!(row.first().unwrap().status, WebhookDeliveryStatus::GaveUp);
    assert!(row.first().unwrap().last_error.as_deref().unwrap().contains("disabled"));
}

#[test]
fn deliver_posts_several_endpoints_at_once() {
    let world = World::at(WHEN);
    world.poster.wait_until_inflight(3);
    for n in 0..3 {
        create(&world, &format!("https://hooks.example.com/{n}"));
    }
    assert_eq!(
        block_on(world.webhooks().emit(&team("team_a"), WebhookEventType::DeploySucceeded, "rev_1", "{}"))
            .unwrap(),
        3
    );
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!(pass.sent, 3);
    assert!(
        world.poster.peak_inflight() >= 3,
        "peak was {}, expected concurrent POSTs",
        world.poster.peak_inflight()
    );
}

#[test]
fn a_metadata_update_keeps_a_rotated_secret_and_created_at() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    let id = shown.endpoint.id.clone();
    let created_at = shown.endpoint.created_at;
    let rotated = block_on(world.webhooks().rotate_secret(&team("team_a"), &id)).unwrap();
    let next = Some("https://hooks.example.com/next");
    world.clock.advance(Duration::from_secs(99));
    block_on(world.webhooks().update(&team("team_a"), &id, next, None, None)).unwrap();
    let kept = block_on(world.webhooks().get(&team("team_a"), &id)).unwrap().unwrap();
    assert_eq!(kept.url.to_url(), "https://hooks.example.com/next");
    assert_eq!(kept.created_at, created_at);
    let opened = world.seal.open(&kept.sealed_secret, &secret_context(&team("team_a"), &id)).unwrap();
    assert_eq!(opened, rotated.secret);
    assert_ne!(kept.sealed_secret, shown.endpoint.sealed_secret);
}

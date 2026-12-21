use std::sync::Arc;
use std::time::Duration;

use weft_adapter_crypto::StandardWebhooks;
use weft_adapter_fakes::{
    ManualClock, MemoryWebhookPoster, MemoryWebhooks, RecordedPost, SequentialIds, TestSealer,
};
use weft_domain::{
    TeamId, WEBHOOK_GIVE_UP_AFTER, WEBHOOK_ID_HEADER, WEBHOOK_SIGNATURE_HEADER, WEBHOOK_TIMESTAMP_HEADER,
    WebhookDeliveryStatus, WebhookEndpointId, WebhookEventType,
};
use weft_ports::{Clock, KeyId, SealedKind, Sealer, WebhookSigner, WebhookStore};
use weft_testkit::block_on;

use super::{DeliveryPass, ShownSecret, Webhooks, WebhooksError, secret_context};
use crate::key_ring::{KeyRing, Keyed};
use crate::rekey::Rekey;

const WHEN: u64 = 1_614_265_330_000;

struct World {
    store: MemoryWebhooks,
    poster: MemoryWebhookPoster,
    signer: StandardWebhooks,
    seal: TestSealer,
    ids: SequentialIds,
    clock: ManualClock,
}

impl World {
    fn at(millis: u64) -> Self {
        Self {
            store: MemoryWebhooks::default(),
            poster: MemoryWebhookPoster::succeeding(),
            signer: StandardWebhooks,
            seal: TestSealer::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(millis),
        }
    }

    fn webhooks(
        &self,
    ) -> Webhooks<
        '_,
        MemoryWebhooks,
        MemoryWebhookPoster,
        StandardWebhooks,
        TestSealer,
        SequentialIds,
        ManualClock,
    > {
        Webhooks {
            store: &self.store,
            poster: &self.poster,
            signer: &self.signer,
            seal: &self.seal,
            ids: &self.ids,
            clock: &self.clock,
        }
    }
}

fn team(name: &str) -> TeamId {
    TeamId::parse(name).unwrap()
}

fn create(world: &World, url: &str) -> ShownSecret {
    block_on(world.webhooks().create(
        &team("team_a"),
        url,
        &[WebhookEventType::DeploySucceeded, WebhookEventType::DeploySucceeded],
        true,
    ))
    .unwrap()
}

fn header<'a>(post: &'a RecordedPost, name: &str) -> &'a str {
    post.headers.iter().find(|(got, _)| got == name).map(|(_, value)| value.as_str()).unwrap()
}

#[test]
fn create_seals_the_secret_and_shows_it_once() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    assert!(shown.secret.starts_with("whsec_"));
    let listed = block_on(world.webhooks().list(&team("team_a"))).unwrap();
    let endpoint = listed.first().unwrap();
    assert_eq!(endpoint.id, shown.endpoint.id);
    assert_eq!(endpoint.events, vec![WebhookEventType::DeploySucceeded]);
    let opened =
        world.seal.open(&endpoint.sealed_secret, &secret_context(&team("team_a"), &endpoint.id)).unwrap();
    assert_eq!(opened, shown.secret);
    assert!(!format!("{endpoint:?}").contains(&shown.secret));
    assert!(block_on(world.webhooks().list(&team("team_b"))).unwrap().is_empty());
}

#[test]
fn refuses_a_private_or_non_https_url() {
    let world = World::at(WHEN);
    for url in ["http://hooks.example.com/weft", "https://127.0.0.1/hook", "https://10.0.0.1/hook"] {
        assert!(matches!(
            block_on(world.webhooks().create(&team("team_a"), url, &[WebhookEventType::DeployFailed], true)),
            Err(WebhooksError::Url(_))
        ));
    }
    assert!(block_on(world.webhooks().list(&team("team_a"))).unwrap().is_empty());
}

#[test]
fn a_team_holds_at_most_twenty_webhooks() {
    let world = World::at(WHEN);
    for n in 0..20 {
        create(&world, &format!("https://hooks.example.com/{n}"));
    }
    let error = block_on(world.webhooks().create(
        &team("team_a"),
        "https://hooks.example.com/extra",
        &[WebhookEventType::DeploySucceeded],
        true,
    ))
    .unwrap_err();
    assert_eq!(error, WebhooksError::TooMany);
    assert_eq!(block_on(world.webhooks().list(&team("team_a"))).unwrap().len(), 20);
    block_on(world.webhooks().create(
        &team("team_b"),
        "https://hooks.example.com/b",
        &[WebhookEventType::DeploySucceeded],
        true,
    ))
    .unwrap();
}

#[test]
fn update_changes_the_url_events_and_enabled_flag() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    let id = &shown.endpoint.id;
    let updated = block_on(world.webhooks().update(
        &team("team_a"),
        id,
        Some("https://hooks.example.com/next"),
        Some(&[WebhookEventType::DeployFailed]),
        Some(false),
    ))
    .unwrap();
    assert_eq!(updated.url.to_url(), "https://hooks.example.com/next");
    assert_eq!(updated.events, vec![WebhookEventType::DeployFailed]);
    assert!(!updated.enabled);
    assert!(matches!(
        block_on(world.webhooks().update(&team("team_a"), id, Some("https://192.168.1.1/hook"), None, None,)),
        Err(WebhooksError::Url(_))
    ));
    assert_eq!(
        block_on(world.webhooks().get(&team("team_a"), id)).unwrap().unwrap().url.to_url(),
        "https://hooks.example.com/next"
    );
    let missing = WebhookEndpointId::parse("whook_missing").unwrap();
    assert_eq!(
        block_on(world.webhooks().update(&team("team_a"), &missing, None, None, None)).unwrap_err(),
        WebhooksError::Missing(missing)
    );
}

#[test]
fn rotate_secret_replaces_the_sealed_secret() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    let id = shown.endpoint.id.clone();
    let rotated = block_on(world.webhooks().rotate_secret(&team("team_a"), &id)).unwrap();
    assert_ne!(rotated.secret, shown.secret);
    let endpoint = block_on(world.webhooks().get(&team("team_a"), &id)).unwrap().unwrap();
    let opened = world.seal.open(&endpoint.sealed_secret, &secret_context(&team("team_a"), &id)).unwrap();
    assert_eq!(opened, rotated.secret);
    assert_ne!(endpoint.sealed_secret, shown.endpoint.sealed_secret);
    let previous =
        world.seal.open(&shown.endpoint.sealed_secret, &secret_context(&team("team_a"), &id)).unwrap();
    assert_eq!(previous, shown.secret);
    assert!(block_on(world.webhooks().delete(&team("team_a"), &id)).unwrap());
    assert!(!block_on(world.webhooks().delete(&team("team_a"), &id)).unwrap());
    assert_eq!(
        block_on(world.webhooks().rotate_secret(&team("team_a"), &id)).unwrap_err(),
        WebhooksError::Missing(id)
    );
}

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
        block_on(world.webhooks().emit(&team("team_b"), WebhookEventType::DeploySucceeded, "{}")).unwrap(),
        0
    );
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
fn a_removed_endpoint_gives_up_and_a_private_answer_is_retried() {
    let world = World::at(WHEN);
    let shown = create(&world, "https://hooks.example.com/weft");
    block_on(world.webhooks().emit(&team("team_a"), WebhookEventType::DeploySucceeded, "{}")).unwrap();
    assert!(block_on(world.webhooks().delete(&team("team_a"), &shown.endpoint.id)).unwrap());
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().gave_up, 1);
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

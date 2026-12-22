use weft_adapter_crypto::StandardWebhooks;
use weft_adapter_fakes::{
    ManualClock, MemoryWebhookPoster, MemoryWebhooks, RecordedPost, SequentialIds, TestSealer,
};
use weft_domain::{TeamId, WebhookChange, WebhookEndpointId, WebhookEventType, WebhookUrl};
use weft_ports::{Clock, Sealer, WebhookStore};
use weft_testkit::block_on;

use super::{ShownSecret, Webhooks, WebhooksError, secret_context};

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

/// Blocks kept for benchmarking and for protocols, and IPv6 forms that carry an IPv4 address in them: as a webhook is
/// added, and as one is changed. A name that leads to one is refused where it is sent to (`weft-adapter-fetch`).
#[test]
fn refuses_an_address_kept_for_something_else_as_it_is_added_and_as_it_is_changed() {
    let world = World::at(WHEN);
    let team = team("team_a");
    let webhooks = world.webhooks();
    let kept = create(&world, "https://hooks.example.com/weft").endpoint.id;
    for host in ["198.18.0.1", "192.0.0.192", "[64:ff9b::a9fe:a9fe]", "[2002:7f00:1::]"] {
        let url = format!("https://{host}/hook");
        let added = webhooks.create(&team, &url, &[WebhookEventType::DeployFailed], true);
        assert!(matches!(block_on(added), Err(WebhooksError::Url(_))), "{url} was added");
        let changed = webhooks.update(&team, &kept, Some(&url), None, None);
        assert!(matches!(block_on(changed), Err(WebhooksError::Url(_))), "{url} was taken as a change");
    }
    let listed = block_on(webhooks.list(&team)).unwrap();
    assert_eq!(listed.iter().map(|w| w.url.to_url()).collect::<Vec<_>>(), ["https://hooks.example.com/weft"]);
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

/// The rule for an address is asked of one a person names, never of one kept before the rule was.
#[test]
fn an_address_no_longer_taken_is_refused_only_as_it_is_named() {
    let world = World::at(WHEN);
    let id = create(&world, "https://hooks.example.com/weft").endpoint.id;
    let old = format!("https://hooks.example.com/weft?token={}", "a".repeat(3_000));
    let kept = WebhookChange { url: Some(WebhookUrl::kept(&old).unwrap()), ..WebhookChange::default() };
    block_on(world.store.change(&team("team_a"), &id, &kept, world.clock.now())).unwrap().unwrap();
    let failed = [WebhookEventType::DeployFailed];
    let changed =
        block_on(world.webhooks().update(&team("team_a"), &id, None, Some(&failed), Some(true))).unwrap();
    assert_eq!((changed.url.to_url(), changed.events), (old.clone(), failed.to_vec()));
    let named = block_on(world.webhooks().update(&team("team_a"), &id, Some(&old), None, None));
    assert!(matches!(named, Err(WebhooksError::Url(_))), "{named:?}");
    block_on(world.webhooks().test(&team("team_a"), &id, None)).unwrap();
    assert_eq!(block_on(world.webhooks().deliver()).unwrap().sent, 1);
    assert_eq!(world.poster.posts().first().unwrap().url, old);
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

#[path = "webhooks_deliver_tests.rs"]
mod deliver;

#[path = "webhooks_outbox_tests.rs"]
mod outbox;

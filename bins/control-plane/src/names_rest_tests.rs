//! Two control planes' names loops wake each other as one records where a name is published (decision 0210), and come to
//! rest: a record that changed on every pass would have every agent read its table again each time.

use weft_adapter_fakes::MemoryChangeFeed;
use weft_domain::{AgentReport, Timestamp};
use weft_ports::{PublishedNameStore, ServerStore};

use super::*;
use crate::changes::Changes;
use crate::state::InMemory;

/// Weft's own name server, which every control plane has for itself, and may be asked as often as anyone likes.
#[derive(Clone, Default)]
struct Own(Shared);

impl Dns for Own {
    const ALLOWANCE: Option<Allowance> = None;

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        self.0.listed().await
    }

    async fn publish(&self, name: &str, at: &BTreeSet<std::net::IpAddr>) -> Result<(), DnsError> {
        self.0.publish(name, at).await
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.add_challenge(name, value).await
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.remove_challenge(name, value).await
    }
}

/// srv_1 calls in from `address`, and its team hears of it.
async fn at(state: &AppState<InMemory>, address: &str) {
    let report = AgentReport { address: Some(address.parse().unwrap()), ..AgentReport::new("0.1.0", None) };
    let (server, now) = (ServerId::parse("srv_1").unwrap(), Timestamp::from_millis(1_000));
    assert!(state.servers.seen(&server, &TeamId::first(), &report, now).await.unwrap());
    state.changes.announce(Some(&TeamId::first())).await;
}

/// Runs the loops of two control planes with `dns`, a provider each, which `asked` counts the passes of. Each time shop
/// goes live or its server moves, every plane has settled within ten seconds, long before the pass every half minute.
async fn come_to_rest<D: Dns + 'static>(dns: [D; 2], asked: impl Fn() -> u32) {
    let (mut one, feed) = (state(), MemoryChangeFeed::default());
    one.changes = Changes::shared(feed.clone()).await.unwrap();
    let mut other = one.clone();
    other.changes = Changes::shared(feed).await.unwrap();
    let app = crate::http::router(one.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    let (_, made) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let shop = one.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let revision = weft_domain::RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
    let ready = weft_domain::BuildEnd::Ready;
    one.deployments().finish(&shop, &revision, ready, Vec::new(), None, None).await.unwrap();

    let settle = Duration::from_millis(100);
    let [here, there] = dns;
    let _loops = (
        tokio::task::JoinSet::from_iter([run(one.clone(), here, false, settle)]),
        tokio::task::JoinSet::from_iter([run(other, there, false, settle)]),
    );
    let mut before = 0;
    for address in ["95.217.0.1", "95.217.0.2"] {
        at(&one, address).await;
        tokio::time::sleep(LONG).await;
        let recorded = one.servers.published_names().await.unwrap();
        assert_eq!(recorded.len(), 2, "{recorded:?}");
        let there = BTreeSet::from([address.parse().unwrap()]);
        assert!(recorded.iter().all(|kept| kept.addresses == there), "{recorded:?}");
        let passes = asked();
        assert!(
            passes > before && passes - before <= 8,
            "{passes} passes, {before} of them before {address}"
        );
        tokio::time::sleep(LONG).await;
        assert_eq!(asked(), passes, "a pass with nothing to do");
        before = passes;
    }
}

#[tokio::test(start_paused = true)]
async fn two_control_planes_with_one_provider_come_to_rest() {
    let provider = Shared::default();
    let dns = [provider.clone(), provider.clone()];
    come_to_rest(dns, || *provider.0.listings.borrow()).await;
}

#[tokio::test(start_paused = true)]
async fn two_control_planes_with_a_name_server_each_come_to_rest() {
    let dns = [Own::default(), Own::default()];
    let all = dns.clone();
    come_to_rest(dns, || all.iter().map(|own| *own.0.0.listings.borrow()).sum()).await;
}

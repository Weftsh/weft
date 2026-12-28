//! The names loop against a provider that counts what it is asked for and can refuse it.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::http::{Method, StatusCode};
use serde_json::json;
use tokio::sync::watch;
use weft_adapter_fakes::MemoryDns;
use weft_domain::{ProjectId, ServerId, TeamId};
use weft_ports::DnsListing;
use weft_testkit::{heard_on_every_thread, traced_through};

use super::*;
use crate::http::tests::{authed, state};
use crate::state::InMemory;

const CHALLENGED: &str = "_acme-challenge.preview.test";

#[derive(Default)]
struct Provider {
    dns: MemoryDns,
    listings: watch::Sender<u32>,
    /// What every listing is refused with, for the rate.
    limited: Mutex<Option<Duration>>,
}

#[derive(Clone, Default)]
struct Shared(Arc<Provider>);

impl Dns for Shared {
    const ALLOWANCE: Option<Allowance> = Some(Allowance { calls: 1_000_000, within: Duration::from_secs(1) });

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        self.0.listings.send_modify(|n| *n += 1);
        if let Some(wait) = *self.0.limited.lock().unwrap() {
            return Err(DnsError::Limited { said: "too many".to_owned(), wait: Some(wait) });
        }
        Ok(DnsListing { calls: 1, ..self.0.dns.listed().await? })
    }

    async fn publish(&self, name: &str, at: &BTreeSet<std::net::IpAddr>) -> Result<(), DnsError> {
        self.0.dns.publish(name, at).await
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.dns.add_challenge(name, value).await
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.0.dns.remove_challenge(name, value).await
    }
}

impl Shared {
    /// Whether it is listed `times` times within `most`.
    async fn listed_within(&self, times: u32, most: Duration) -> bool {
        let mut listings = self.0.listings.subscribe();
        tokio::time::timeout(most, listings.wait_for(|n| *n >= times)).await.is_ok()
    }
}

/// A server's challenge kept and announced, as its agent asks: something to publish.
async fn challenge(state: &AppState<impl Stores>) {
    let value: String = std::iter::repeat_n('a', 42).chain(std::iter::once('A')).collect();
    let (team, server) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    state.challenges().keep(&team, &server, CHALLENGED, &value, state.clock.now()).await.unwrap();
    state.changes.announce(None).await;
}

/// shop, with a build that production serves.
async fn shop_goes_live(state: &AppState<InMemory>) -> ProjectId {
    let app = crate::http::router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    let (_, made) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let revision = weft_domain::RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
    let ready = weft_domain::BuildEnd::Ready;
    state.deployments().finish(&shop, &revision, ready, Vec::new(), None, None).await.unwrap();
    shop
}

const LONG: Duration = Duration::from_secs(10);
const SHORT: Duration = Duration::from_millis(50);

#[tokio::test]
async fn a_change_that_moves_no_name_asks_the_provider_nothing_and_one_that_does_asks_at_once() {
    let (state, provider) = (state(), Shared::default());
    let app = crate::http::router(state.clone());
    let mut finished = state.challenges_published.subscribe();
    let _loop =
        tokio::task::JoinSet::from_iter([run(state.clone(), provider.clone(), false, Duration::ZERO)]);
    finished.changed().await.unwrap();
    // Each announced to the team, as an agent's report of a job or an app's state is.
    for name in ["shop", "blog", "docs"] {
        let project = json!({"name": name, "repo": format!("acme/{name}")});
        assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(project)).await.0, StatusCode::CREATED);
    }
    assert!(!provider.listed_within(2, SHORT).await, "a project with nothing deployed has no name to move");
    challenge(&state).await;
    assert!(provider.listed_within(2, LONG).await);
}

/// What the loop says of a name has the name in a field, which stays on the server (decision 0252), and says a failure
/// louder than what it did.
#[tokio::test(start_paused = true)]
async fn a_line_names_what_was_published_in_a_field_and_a_failed_pass_is_louder() {
    heard_on_every_thread();
    let (state, provider) = (state(), Shared::default());
    let one_pass = || {
        let names = run(state.clone(), provider.clone(), false, Duration::ZERO);
        traced_through(tokio::time::timeout(SHORT, names))
    };
    let first = one_pass();
    challenge(&state).await;
    let (_, lines) = first.await;
    let [published] = &lines[..] else { panic!("one line: {lines:?}") };
    assert_eq!((published.level.as_str(), published.message()), ("INFO", "a challenge's value is published"));
    assert_eq!(published.fields.get("domain").map(String::as_str), Some(CHALLENGED));
    assert_eq!(published.fields.len(), 2, "{published:?}");

    *provider.0.limited.lock().unwrap() = Some(LONG);
    let (_, lines) = one_pass().await;
    let [limited] = &lines[..] else { panic!("one line: {lines:?}") };
    assert_eq!((limited.level.as_str(), limited.fields["seconds"].as_str()), ("WARN", "10"));
    assert!(limited.fields["error"].contains("too many"), "{limited:?}");
}

/// Whoever runs the control plane has the row to mend, and reads of it once, not every half minute until it is.
#[tokio::test(start_paused = true)]
async fn a_name_held_back_is_said_once_with_whose_it_is_and_why_and_again_once_it_read_in_between() {
    heard_on_every_thread();
    let (state, provider) = (state(), Shared::default());
    let shop = shop_goes_live(&state).await;
    rest::at(&state, "95.217.0.1").await;
    publish_once(&state, &provider, false).await.unwrap();
    let loops = run(state.clone(), provider.clone(), false, Duration::ZERO);
    let minutes = async {
        for unread in [true, false, true] {
            state.deployments.unread_alias(&shop, unread);
            tokio::time::sleep(EVERY * 4).await;
        }
    };
    let both = async {
        tokio::select! { () = loops => {}, () = minutes => {} }
    };
    let ((), lines) = traced_through(both).await;
    assert!(*provider.0.listings.borrow() > 10, "a pass every half minute");
    let held: Vec<_> = lines.iter().filter(|line| line.level == "ERROR").collect();
    let [first, _] = &held[..] else { panic!("one line each time it begins: {lines:?}") };
    assert_eq!(first.message(), "a project's production name is left as it is in DNS");
    assert_eq!(first.fields["project"], shop.to_string());
    assert!(first.fields["error"].contains("a row in `aliases` does not read back"), "{first:?}");
}

#[tokio::test]
async fn asks_nothing_of_a_provider_that_said_to_wait_until_the_wait_is_over() {
    let wait = Duration::from_millis(200);
    let (state, provider) = (state(), Shared::default());
    *provider.0.limited.lock().unwrap() = Some(wait);
    let started = Instant::now();
    let _loop =
        tokio::task::JoinSet::from_iter([run(state.clone(), provider.clone(), false, Duration::ZERO)]);
    assert!(provider.listed_within(1, LONG).await);
    *provider.0.limited.lock().unwrap() = None;
    challenge(&state).await;
    assert!(provider.listed_within(2, LONG).await, "what changed meanwhile is published once it is");
    assert!(started.elapsed() >= wait, "{:?}", started.elapsed());
}

fn limited(wait: Option<u64>) -> Result<Pass, NamesError> {
    let wait = wait.map(Duration::from_secs);
    Err(NamesError::Dns(DnsError::Limited { said: "too many".to_owned(), wait }))
}

fn listed(calls: u32) -> Result<Pass, NamesError> {
    Ok(Pass { calls, ..Pass::default() })
}

#[test]
fn a_larger_zones_passes_are_further_apart_and_a_small_ones_only_the_least() {
    let least = DIGITALOCEAN_SETTLE;
    let mut pace = Pace::new(least, weft_adapter_digitalocean_dns::DigitalOcean::ALLOWANCE);
    assert_eq!(pace.after(&listed(1)), least);
    // A thousand names, two records each, 200 a page: a pass every 14.4 s is 2,500 of the 5,000 calls an hour.
    assert_eq!(pace.after(&listed(10)), Duration::from_millis(14_400));
    let down = Err(NamesError::Dns(DnsError::Unavailable("down".to_owned())));
    assert_eq!(pace.after(&down), Duration::from_millis(14_400), "a pass that failed is no reason to hurry");
    assert_eq!(Pace::new(Duration::ZERO, None).after(&listed(0)), Duration::ZERO, "its own name server");
}

#[test]
fn a_provider_that_takes_no_more_calls_is_left_alone_as_it_says_or_longer_each_time() {
    let mut pace = Pace::new(CLOUDFLARE_SETTLE, weft_adapter_cloudflare::Cloudflare::ALLOWANCE);
    let mut after = |wait| pace.after(&wait).as_secs();
    assert_eq!([after(limited(Some(42))), after(limited(Some(86_400)))], [42, 300]);
    after(listed(1));
    let untold: Vec<u64> = (0..6).map(|_| after(limited(None))).collect();
    assert_eq!(untold, [5, 10, 20, 40, 60, 60]);
    assert_eq!(after(listed(1)), 2, "and as before once it takes them again");
}

#[path = "names_rest_tests.rs"]
mod rest;

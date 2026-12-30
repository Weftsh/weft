//! The names loop against a provider that counts what it is asked for and can refuse it.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::http::{Method, StatusCode};
use serde_json::json;
use tokio::sync::watch;
use weft_adapter_fakes::MemoryDns;
use weft_domain::{Activity, ProjectId, ServerId, TeamId};
use weft_ports::{ActivityStore, AlertStore, DnsListing, EdgeStore, EdgeWritten};
use weft_testkit::time_that_ran::Limit;
use weft_testkit::traced_through;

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
    /// What every change of a name is refused with.
    refusal: Mutex<Option<&'static str>>,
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
        if let Some(said) = *self.0.refusal.lock().unwrap() {
            return Err(DnsError::Refused(said.to_owned()));
        }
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
        Limit::of(most).wait_for(listings.wait_for(|n| *n >= times)).await.is_ok()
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
    // ast-grep-ignore: test-limit-counts-a-halt (a real time: the wait the provider asked for)
    let waited = started.elapsed() >= wait;
    assert!(waited, "{:?}", started.elapsed());
}

/// What the made-up provider answers, about the operator's own token there.
const ANSWER: &str = "token op-4711 may not edit the zone weft.test";

/// shop's two names at its team's edge address, whose edge mode was then turned off, at a provider that takes no change
/// any more; its alerts are mailed. The clock is set to `minutes` after that.
async fn an_address_kept(minutes: u64) -> (AppState<InMemory>, Shared, ProjectId) {
    let (mut state, provider) = (state(), Shared::default());
    let off = state.clock.now();
    state.clock = Arc::new(weft_adapter_fakes::ManualClock::at(off.as_millis() + minutes * 60_000));
    let shop = shop_goes_live(&state).await;
    rest::at(&state, "95.217.0.1").await;
    let to = weft_domain::EmailAddress::parse("ops@example.com").unwrap();
    state.activity.add_address(&TeamId::first(), &to, "digest", off, off).await.unwrap();
    assert!(state.activity.confirm("digest", off).await.unwrap().is_some());
    let edge = weft_domain::EdgeRecord {
        team: TeamId::first(),
        cloud: weft_domain::CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: "95.217.0.50".parse().unwrap(),
        region: None,
        holder: Some(ServerId::parse("srv_1").unwrap()),
        standby: None,
        routes: Default::default(),
        revision: 0,
        since: off,
        ending: None,
        names_left: None,
        read_at: None,
    };
    let EdgeWritten::Done(edge) = state.servers.start_edge(&edge).await.unwrap() else { panic!("no edge") };
    publish_once(&state, &provider, false).await.unwrap();
    let ended = state.servers.end_edge(&edge.team, edge.revision, off).await.unwrap();
    assert!(matches!(ended, EdgeWritten::Done(_)), "{ended:?}");
    *provider.0.refusal.lock().unwrap() = Some(ANSWER);
    (state, provider, shop)
}

/// What `state`'s team was told of its edge: in its activity log, and by mail.
async fn told(state: &AppState<InMemory>) -> [Vec<Activity>; 2] {
    let log = state.activity.recent_by(&TeamId::first(), weft_application::EDGE, 100).await.unwrap();
    let mails = state.activity.claim_alerts(state.clock.now(), Duration::ZERO, 100).await.unwrap();
    [log, mails.into_iter().map(|alert| alert.entry).collect()]
}

/// The mark is the store's (`specs/tla/StepTold.tla`), so it is the same whichever of them looks first.
#[tokio::test]
async fn of_two_control_planes_that_keep_an_address_one_tells_its_team_once_and_nothing_the_provider_said() {
    for first in [0, 1] {
        let (state, provider, _) = an_address_kept(10).await;
        let planes = [state.clone(), state.clone()];
        for plane in [first, 1 - first, first] {
            let pass = publish_once(&planes[plane], &provider, false).await.unwrap();
            assert_eq!(pass.refused.len(), 2, "{pass:?}");
        }
        let [log, mails] = told(&state).await;
        let [entry] = &log[..] else { panic!("one entry: {log:?}") };
        assert_eq!(mails, log);
        assert_eq!(entry.what, "95.217.0.50 is not given back yet: 2 of Weft's names still lead there");
        let text = format!("{} {}", entry.what, entry.why);
        for kept_back in ["op-4711", "token", "weft.test", "preview.test", "shop"] {
            assert!(!text.contains(kept_back), "{kept_back:?} in {text:?}");
        }
    }
    let (state, provider, _) = an_address_kept(9).await;
    publish_once(&state, &provider, false).await.unwrap();
    assert_eq!(told(&state).await, [vec![], vec![]], "not yet");
}

/// Whoever runs the control plane mends such a row, and has its line in the log.
#[tokio::test]
async fn an_address_kept_for_a_row_that_does_not_read_back_tells_its_team_nothing() {
    let (state, provider, shop) = an_address_kept(10).await;
    state.deployments.unread_alias(&shop, true);
    *provider.0.refusal.lock().unwrap() = None;
    let pass = publish_once(&state, &provider, false).await.unwrap();
    assert!(!pass.held.is_empty(), "{pass:?}");
    let edge = state.servers.edge(&TeamId::first()).await.unwrap().unwrap();
    assert_eq!(edge.names_left, None, "the address is kept");
    assert_eq!(told(&state).await, [vec![], vec![]]);
}

#[tokio::test(start_paused = true)]
async fn a_telling_that_fails_is_logged_and_the_names_loop_goes_on_and_tells_later() {
    let (state, provider, _) = an_address_kept(10).await;
    state.activity.refuse_for(&TeamId::first());
    let loops = run(state.clone(), provider.clone(), false, Duration::ZERO);
    let mended = async {
        tokio::time::sleep(EVERY * 2).await;
        assert_eq!(told(&state).await, [vec![], vec![]]);
        state.activity.refuse_for(&TeamId::parse("team_other").unwrap());
        tokio::time::sleep(EVERY * 2).await;
    };
    let both = async {
        tokio::select! { () = loops => panic!("the loop ended"), () = mended => {} }
    };
    let ((), lines) = traced_through(both).await;
    let failed = lines.iter().find(|line| line.level == "ERROR").expect("the failure is logged");
    assert_eq!(failed.message(), "a team is not told that its edge's address is kept");
    assert_eq!(failed.fields["team"], TeamId::first().to_string());
    let [log, mails] = told(&state).await;
    assert_eq!((log.len(), mails.len()), (1, 1));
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

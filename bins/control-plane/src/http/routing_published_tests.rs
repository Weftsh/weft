//! Where Weft's names are published, as every control plane's routing table says it and held claims hear of it
//! (decision 0210).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryChangeFeed, MemoryDns};
use weft_domain::{AccessPolicy, ProjectId, ServerId, TeamId};
use weft_testkit::time_that_ran::Limit;

use super::super::router;
use super::super::tests::{AGENT_TOKEN, State, authed, call, state};
use crate::changes::{Changes, HeldFor};
use crate::names::publish_once;

const AT: &str = "95.217.0.1";
const DOMAIN: &str = "www.shop.example";

/// Two control planes on one store, the second just started, each publishing Weft's names and hearing the other.
async fn two() -> (State, State) {
    let (mut one, feed) = (state(), MemoryChangeFeed::default());
    one.changes = Changes::shared(feed.clone()).await.unwrap();
    one.names_published = Arc::new(AtomicBool::new(true));
    let mut other = one.clone();
    other.changes = Changes::shared(feed).await.unwrap();
    other.names_published = Arc::new(AtomicBool::new(true));
    (one, other)
}

async fn agent(app: &Router, path: &str, body: Value) -> Value {
    let (status, answer) = call(app, Method::POST, path, Some(body), Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{path}: {answer}");
    answer
}

/// `name`, live on srv_1 at `AT` with a build of the branch fix beside it.
async fn live(app: &Router, name: &str) -> ProjectId {
    let project = json!({"name": name, "repo": format!("acme/{name}")});
    let (status, made) = authed(app, Method::POST, "/v1/projects", Some(project)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    for branch in ["main", "fix"] {
        let path = format!("/v1/projects/{name}/deployments");
        authed(app, Method::POST, &path, Some(json!({"branch": branch}))).await;
        let claimed = agent(app, "/v1/agent/claim", json!({"server": "srv_1", "address": AT})).await;
        let report = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
        agent(app, &report, json!({"server": "srv_1", "succeeded": true})).await;
    }
    ProjectId::parse(made["id"].as_str().unwrap()).unwrap()
}

async fn table(app: &Router) -> Value {
    let (status, table) =
        call(app, Method::GET, "/v1/agent/routes?server=srv_1", None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{table}");
    table
}

/// Each host of `list` in srv_1's table, by the first part of its name, with where it says it is published.
async fn said(app: &Router, list: &str) -> Vec<(String, Option<Value>)> {
    let table = table(app).await;
    let routes = table[list].as_array().cloned().unwrap_or_default();
    let mut said: Vec<_> = routes
        .iter()
        .map(|route| {
            let host = route["host"].as_str().unwrap();
            let host = if host == DOMAIN { host } else { host.rsplit_once('-').unwrap().0 };
            (host.to_owned(), route.get("published").cloned())
        })
        .collect();
    said.sort_by(|a, b| a.0.cmp(&b.0));
    said
}

fn entry(host: &str, published: bool) -> (String, Option<Value>) {
    (host.to_owned(), published.then(|| json!([AT])))
}

#[tokio::test]
async fn says_where_productions_name_and_a_previews_are_published_once_they_are_and_nothing_of_a_domain() {
    let (state, _) = two().await;
    let (app, dns) = (router(state.clone()), MemoryDns::default());
    live(&app, "shop").await;
    let domain = json!({"domain": DOMAIN});
    assert_eq!(
        authed(&app, Method::POST, "/v1/projects/shop/domains", Some(domain)).await.0,
        StatusCode::CREATED
    );
    let hosts = ["fix--shop", "main--shop", "shop"];
    let all = |published| {
        let mut all: Vec<_> = hosts.map(|host| entry(host, published)).into();
        all.push(entry(DOMAIN, false));
        all
    };
    assert_eq!(said(&app, "routes").await, all(false), "not published yet");
    publish_once(&state, &dns, false).await.unwrap();
    assert_eq!(said(&app, "routes").await, all(true));
    // One that no longer publishes says nothing of what it did.
    state.names_published.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(said(&app, "routes").await, all(false));
}

#[tokio::test]
async fn says_nothing_of_a_name_the_provider_refused() {
    let (state, _) = two().await;
    let (app, dns) = (router(state.clone()), MemoryDns::default());
    live(&app, "shop").await;
    let table = table(&app).await;
    let hosts = table["routes"].as_array().unwrap().iter().map(|route| route["host"].as_str().unwrap());
    dns.refuse(hosts.into_iter().find(|host| host.starts_with("shop-")).unwrap());
    publish_once(&state, &dns, false).await.unwrap();
    assert_eq!(
        said(&app, "routes").await,
        [entry("fix--shop", true), entry("main--shop", true), entry("shop", false)]
    );
}

#[tokio::test]
async fn says_nothing_on_a_private_projects_routes_though_its_record_is_still_there() {
    let (state, _) = two().await;
    let app = router(state.clone());
    let shop = live(&app, "shop").await;
    publish_once(&state, &MemoryDns::default(), false).await.unwrap();
    let private = AccessPolicy { private: true, ..AccessPolicy::default() };
    weft_testkit::with_access(&*state.projects, &shop, &private).await.unwrap();
    assert_eq!(said(&app, "routes").await, []);
    let kept = [entry("fix--shop", false), entry("main--shop", false), entry("shop", false)];
    assert_eq!(said(&app, "private").await, kept);
}

/// A claim of srv_1's that waits with the table it last had is answered by a pass on another control plane, and the one
/// it was held at, which has made no pass itself, then sends the same table under the same `ETag`.
#[tokio::test]
async fn a_pass_answers_the_teams_held_claims_on_every_control_plane_and_no_other_teams() {
    let (one, other) = two().await;
    let (here, there) = (router(one.clone()), router(other.clone()));
    live(&here, "shop").await;
    let etag = |state: State| async move {
        let server = ServerId::parse("srv_1").unwrap();
        let table = super::super::routing_table::table_for(&state, &TeamId::first(), Some(&server)).await;
        super::super::routing_table::tagged(&state, &table.unwrap_or_default())
    };
    let before = etag(other.clone()).await;
    assert_eq!(etag(one.clone()).await, before);

    let hold = |state: &State, team: &str| {
        let (team, server) = (TeamId::parse(team).unwrap(), ServerId::parse("srv_9").unwrap());
        state.changes.hold(&team, &server, HeldFor::Work, Duration::from_secs(20))
    };
    let theirs = [hold(&one, "team_other"), hold(&other, "team_other")];
    let hello = json!({"server": "srv_1", "address": AT, "wait_seconds": 20, "routes": before.1});
    let mut claims = tokio::task::JoinSet::new();
    for (app, state) in [(here, &one), (there, &other)] {
        let hello = hello.clone();
        claims.spawn(async move { agent(&app, "/v1/agent/claim", hello).await });
        while state.changes.held(&TeamId::first()) == 0 {
            tokio::task::yield_now().await;
        }
    }
    publish_once(&one, &MemoryDns::default(), false).await.unwrap();
    let answered = Limit::of(Duration::from_secs(5)).wait_for(claims.join_all()).await;
    assert_eq!(
        answered.expect("answered by the pass, not as the hold runs out"),
        vec![json!({"changed": true}); 2]
    );
    for hold in theirs {
        // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which none may be woken)
        let again = tokio::time::timeout(Duration::from_millis(50), hold.again(None)).await;
        assert!(again.is_err(), "another team's claim was woken");
    }

    let after = etag(one.clone()).await;
    assert_ne!(after, before);
    assert_eq!(etag(other).await, after, "byte for byte, though it has made no pass");
}

//! `logs.whole` (decision 0085) and `metrics.full` (decision 0099): a link to each server that serves the project, with
//! a grant its routers take.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_crypto::Ed25519Check;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{Kept, ROUTER_GRANT_MS, RouterGrant};
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{
    BuildEnd, CustomDomain, EnvTarget, MoveEvent, MoveId, Placement, ProjectId, RevisionId, ServerId, Spread,
    SpreadEvent, SpreadPhase, TeamId, failover,
};
use weft_ports::{
    AbuseStore, Clock, DomainStore, MoveStore, ProjectStore, ServerStore, SignatureCheck, SpreadStore,
};

use super::server_list_teams_tests::{OVER, moves};
use super::tests::{AGENT_TOKEN, State, agent, authed, call, project_with_builds, state};
use crate::fixtures::stop;

#[tokio::test]
async fn links_each_server_that_serves_the_project_on_its_production_host_for_five_minutes() {
    let (app, _) = project_with_builds(&[("main", true), ("feature/login", true)]).await;
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let (status, whole) = authed(&app, Method::GET, "/v1/projects/shop/logs/whole", None).await;
    assert_eq!(status, StatusCode::OK, "{whole}");
    let [link] = whole["links"].as_array().unwrap().as_slice() else { panic!("one link: {whole}") };
    assert_eq!(link["server"], "srv_1");
    let url = link["url"].as_str().unwrap();
    let grant = url.strip_prefix("https://shop-1757ems0.weft.test/.weft/logs?grant=").unwrap();
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let key = table["key"].as_str().unwrap().to_owned();
    let grant =
        RouterGrant::decode(grant, Kept::Logs, |json, signature| Ed25519Check.verify(&key, json, signature))
            .unwrap();
    assert_eq!((grant.project.as_str(), grant.host.as_str()), ("prj_1", "shop-1757ems0.weft.test"));
    assert_eq!(grant.expires_at - grant.issued_at, ROUTER_GRANT_MS);
    assert_eq!(link["expires_at"], grant.expires_at);
}

#[tokio::test]
async fn links_no_server_before_one_serves_the_project_and_finds_no_project_it_lacks() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, whole) = authed(&app, Method::GET, "/v1/projects/shop/logs/whole", None).await;
    assert_eq!(whole, json!({"links": []}));
    let (status, _) = authed(&app, Method::GET, "/v1/projects/blog/logs/whole", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn links_full_metrics_with_a_grant_for_metrics_alone() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let (status, full) = authed(&app, Method::GET, "/v1/projects/shop/metrics/full", None).await;
    assert_eq!(status, StatusCode::OK, "{full}");
    let [link] = full["links"].as_array().unwrap().as_slice() else { panic!("one link: {full}") };
    let url = link["url"].as_str().unwrap();
    let grant = url.strip_prefix("https://shop-1757ems0.weft.test/.weft/metrics?grant=").unwrap();
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let key = table["key"].as_str().unwrap().to_owned();
    let check =
        |kept| RouterGrant::decode(grant, kept, |json, signature| Ed25519Check.verify(&key, json, signature));
    assert_eq!(check(Kept::Metrics).map(|grant| grant.project), Some("prj_1".to_owned()));
    assert_eq!(check(Kept::Logs), None, "a metrics grant opens no whole log");
}

const PRODUCTION: &str = "shop-1757ems0.weft.test";

/// shop, with a production and a preview that are built, in a team of the servers srv_1, srv_2 and srv_3.
struct Shop {
    state: State,
    app: Router,
    id: ProjectId,
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

impl Shop {
    /// Its production placed on the first of `on`, and its previews on the second.
    async fn placed(on: [&str; 2]) -> Self {
        let mut state = state();
        state.clock = Arc::new(ManualClock::at(1_000_000));
        let app = crate::router(state.clone());
        for (server, last) in [("srv_1", 1), ("srv_2", 2), ("srv_3", 3)] {
            let address = format!("203.0.113.{last}");
            let hello = json!({"server": server, "memory_mb": 4096, "address": address, "spreads": true});
            assert_eq!(agent(&app, "/v1/agent/claim", hello).await.0, StatusCode::OK);
        }
        let (_, made) =
            authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"})))
                .await;
        let id = ProjectId::parse(made["id"].as_str().unwrap()).unwrap();
        let deployments = "/v1/projects/shop/deployments";
        for (branch, environment, on) in
            [("main", EnvTarget::Production, on[0]), ("login", EnvTarget::Preview, on[1])]
        {
            let (_, started) = authed(&app, Method::POST, deployments, Some(json!({"branch": branch}))).await;
            let revision = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
            let built = BuildEnd::Ready;
            state.deployments().finish(&id, &revision, built, Vec::new(), None, None).await.unwrap();
            let (project, placed_at) = (id.clone(), state.clock.now());
            let app = Placement { project, environment, server: server(on), memory_mb: 512, placed_at };
            assert!(state.servers.place(app).await.unwrap().is_some());
        }
        Self { state, app, id }
    }

    /// Each server linked, with the host its link is on, for both calls the same.
    async fn links(&self) -> Vec<(String, String)> {
        let of = |answer: &Value| -> Vec<(String, String)> {
            let link = |link: &Value| {
                let url = link["url"].as_str().unwrap().strip_prefix("https://").unwrap();
                (link["server"].as_str().unwrap().to_owned(), url.split_once('/').unwrap().0.to_owned())
            };
            answer["links"].as_array().unwrap().iter().map(link).collect()
        };
        let (status, full) = authed(&self.app, Method::GET, "/v1/projects/shop/metrics/full", None).await;
        assert_eq!(status, StatusCode::OK, "{full}");
        let (_, whole) = authed(&self.app, Method::GET, "/v1/projects/shop/logs/whole", None).await;
        assert_eq!(of(&full), of(&whole));
        of(&full)
    }

    async fn has(&self, domain: &str) {
        let domain = CustomDomain::parse(domain, &[]).unwrap();
        self.state.custom_domains.add(&self.id, &domain).await.unwrap();
    }

    async fn moves(&self, steps: &[MoveEvent]) {
        let (from, to, now) = (server("srv_1"), server("srv_2"), self.state.clock.now());
        moves(&self.state, &TeamId::first(), &self.id, (&from, &to), now, steps).await;
    }
}

fn on(server: &str, host: &str) -> (String, String) {
    (server.to_owned(), host.to_owned())
}

#[tokio::test]
async fn links_each_server_that_serves_one_of_the_projects_apps_and_no_other() {
    let links = Shop::placed(["srv_3", "srv_1"]).await.links().await;
    let [(first, preview), last] = links.as_slice() else { panic!("two links: {links:?}") };
    assert_eq!(first, "srv_1");
    assert!(preview.contains("login"), "{preview}");
    assert_eq!(last, &on("srv_3", PRODUCTION));
}

#[tokio::test]
async fn links_a_server_on_productions_own_name_before_its_domains_and_previews() {
    let shop = Shop::placed(["srv_2", "srv_2"]).await;
    shop.has("a.example.com").await;
    assert_eq!(shop.links().await, [on("srv_2", PRODUCTION)]);
}

/// A host leads a browser to one server, so a second link on it would ask the same one again.
#[tokio::test]
async fn links_no_two_servers_on_one_host() {
    let shop = Shop::placed(["srv_1", "srv_1"]).await;
    let (servers, now) = (&shop.state.servers, shop.state.clock.now());
    let spread = Spread {
        team: TeamId::first(),
        project: shop.id.clone(),
        server: server("srv_2"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: now,
        left_at: None,
    };
    assert!(servers.spread(spread, failover::cutoff(now)).await.unwrap());
    assert!(servers.advance_spread(&shop.id, &server("srv_2"), SpreadEvent::Serve).await.unwrap());
    assert_eq!(shop.links().await, [on("srv_1", PRODUCTION)]);
}

#[tokio::test]
async fn links_no_server_an_app_is_moving_away_from_and_the_one_it_moves_to_from_the_switch_on() {
    let shop = Shop::placed(["srv_1", "srv_3"]).await;
    // Reached by srv_1's address, which forwards it for as long as it is the team's.
    shop.has("shop.example").await;
    let of_production = async || -> Vec<String> {
        let links = shop.links().await;
        links.into_iter().filter(|(server, _)| server != "srv_3").map(|(server, _)| server).collect()
    };
    shop.moves(&[]).await;
    assert_eq!(of_production().await, ["srv_1"], "booked");
    let id = MoveId::parse("mov_1").unwrap();
    for (step, linked) in OVER.into_iter().zip([None, Some("srv_2"), Some("srv_2"), Some("srv_2")]) {
        assert!(shop.state.servers.advance(&id, step, shop.state.clock.now(), None).await.unwrap());
        assert_eq!(of_production().await, Vec::from_iter(linked), "{step:?}");
    }
}

#[tokio::test]
async fn links_no_server_of_a_project_that_is_private_taken_down_or_stopped() {
    let shop = Shop::placed(["srv_1", "srv_2"]).await;
    assert_eq!(shop.links().await.len(), 2);
    let (by, reason) = (TakenDownBy::Operator, "Phishing".to_owned());
    let down = Takedown { project: shop.id.clone(), by, reason, at: shop.state.clock.now() };
    shop.state.reports.take_down(&down).await.unwrap();
    assert_eq!(shop.links().await, [], "taken down");

    let shop = Shop::placed(["srv_1", "srv_2"]).await;
    let private = Some(json!({"private": "on"}));
    let (status, said) = authed(&shop.app, Method::PUT, "/v1/projects/shop/access/private", private).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(shop.links().await, [], "private");

    let shop = Shop::placed(["srv_1", "srv_2"]).await;
    stop(&shop.state, &shop.state.projects.by_id(&shop.id).await.unwrap().unwrap()).await;
    assert_eq!(shop.links().await, [], "stopped: its router answers every path with 503");
    assert!(shop.state.projects.start(&shop.id).await.unwrap());
    assert_eq!(shop.links().await.len(), 2, "started again");
}

#[tokio::test]
async fn finds_no_project_of_another_team() {
    let shop = Shop::placed(["srv_1", "srv_2"]).await;
    let team = TeamId::parse("team_hubot").unwrap();
    let (member, _) = shop.state.accounts().add_member(&team, "hubot").await.unwrap();
    let account = weft_testkit::github_account(&member);
    let token = shop.state.accounts().issue_token(&team, &account).await.unwrap().token;
    for path in ["metrics/full", "logs/whole"] {
        let path = format!("/v1/projects/shop/{path}");
        let (status, said) = call(&shop.app, Method::GET, &path, None, Some(&token)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {said}");
        assert!(!said.to_string().contains("grant"), "{said}");
    }
}

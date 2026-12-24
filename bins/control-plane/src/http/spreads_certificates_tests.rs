//! A spread waits for the certificates its home has (decision 0178, `specs/tla/Spreads.tla`): what visitors are led by,
//! Weft's names and the edge's turns, has its server only once that server says it has them.

use std::net::IpAddr;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::MemoryDns;
use weft_domain::{CloudKind, ProjectId, ServerId, Spread, SpreadPhase, TeamId, failover};
use weft_ports::{Clock, SpreadStore};

use super::super::edge::loop_tests::Plane as Edge;
use super::super::router;
use super::super::routing_table::table_for;
use super::super::tests::{agent, authed};

const HOME: &str = "203.0.113.1";
const SPREAD: &str = "203.0.113.2";
/// Of the shop that `super::plane` makes.
const NAME: &str = "shop-1757ems0.weft.test";
const DOMAIN: &str = "shop.example.com";

/// shop's production, live on `home`, which holds the team's edge address, and starting on `spread`, its standby.
struct Rig {
    edge: Edge,
    app: Router,
    /// shop's own name.
    name: String,
    project: String,
    revision: String,
    home: ServerId,
    spread: ServerId,
}

fn active(host: &str) -> Value {
    json!({"host": host, "state": "active", "not_after": 9_999_999_999_999_u64})
}

impl Rig {
    async fn new() -> Self {
        let edge = Edge::new();
        let (_, [home, spread]) = edge.team(TeamId::first().as_str(), CloudKind::Hetzner).await;
        let app = router(edge.state.clone());
        let shop = json!({"name": "shop", "repo": "acme/shop"});
        let (_, project) = authed(&app, Method::POST, "/v1/projects", Some(shop)).await;
        let domain = json!({"domain": DOMAIN});
        authed(&app, Method::POST, "/v1/projects/shop/domains", Some(domain)).await;
        let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
        let id = |v: &Value| v["id"].as_str().unwrap().to_owned();
        let scope = weft_domain::project_scope(&ProjectId::parse(&id(&project)).unwrap());
        let name = format!("shop-{scope}.weft.test");
        let rig = Self { edge, app, name, project: id(&project), revision: id(&started), home, spread };
        let claimed = rig.calls_in(&rig.home, HOME).await;
        let job = claimed["job"]["id"].as_str().unwrap();
        let built = json!({"server": rig.home.as_str(), "succeeded": true, "commit": "c".repeat(40)});
        agent(&rig.app, &format!("/v1/agent/jobs/{job}/report"), built).await;
        rig.calls_in(&rig.spread, SPREAD).await;
        let now = rig.edge.state.clock.now();
        let made = Spread {
            team: TeamId::first(),
            project: ProjectId::parse(&rig.project).unwrap(),
            server: rig.spread.clone(),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: now,
            left_at: None,
        };
        assert!(rig.edge.state.servers.spread(made, failover::cutoff(now)).await.unwrap());
        rig
    }

    async fn calls_in(&self, server: &ServerId, address: &str) -> Value {
        let hello = json!({"server": server.as_str(), "memory_mb": 4096, "address": address, "spreads": true,
                           "edge_ready": true});
        agent(&self.app, "/v1/agent/claim", hello).await.1
    }

    async fn says(&self, server: &ServerId, tls: &[Value]) {
        runs_with(&self.app, server.as_str(), (&self.project, &self.revision), tls).await;
    }

    async fn phase(&self) -> SpreadPhase {
        self.edge.state.servers.spreads().await.unwrap()[0].phase
    }

    /// The servers that the home's router, which holds the edge address, gives turns to beside itself.
    async fn turns(&self) -> Vec<IpAddr> {
        let table = table_for(&self.edge.state, &TeamId::first(), Some(&self.home)).await.ok().unwrap();
        let passes = table.edge.expect("the home holds the edge address").passes;
        let turns = passes.into_iter().filter(|pass| pass.host == self.name);
        turns.flat_map(|pass| std::iter::once(pass.to).chain(pass.also)).collect()
    }
}

/// `server` says that the `revision` of `project` runs there, and `tls` of its certificates.
async fn runs_with(app: &Router, server: &str, (project, revision): (&str, &str), tls: &[Value]) {
    let apps = json!([{"project": project, "revision": revision, "state": "running"}]);
    let report = json!({"server": server, "apps": apps, "tls": tls, "answers_sent_on_challenges": true});
    let (status, kept) = agent(app, "/v1/agent/apps", report).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
}

#[tokio::test]
async fn the_edge_gives_a_spread_turns_only_once_its_server_has_the_certificates_its_home_has() {
    let rig = Rig::new().await;
    rig.says(&rig.home, &[active(&rig.name), active(DOMAIN)]).await;
    rig.says(&rig.spread, &[]).await;
    rig.says(&rig.spread, &[active(&rig.name)]).await;
    assert_eq!(rig.phase().await, SpreadPhase::Starting, "it has none for the custom domain");
    assert_eq!(rig.turns().await, Vec::<IpAddr>::new());

    let changes = rig.edge.state.changes.subscribe_all();
    rig.says(&rig.spread, &[active(&rig.name), active(DOMAIN)]).await;
    assert_eq!(rig.phase().await, SpreadPhase::Serving, "in that same call");
    assert!(changes.has_changed().unwrap(), "the team's held claims are answered");
    assert_eq!(rig.turns().await, [SPREAD.parse::<IpAddr>().unwrap()]);
}

#[tokio::test]
async fn names_lead_to_a_spread_only_once_its_server_has_the_certificates_its_home_has() {
    let plane = super::plane().await;
    plane.spread().await;
    let shop = (plane.project.as_str(), plane.revision.as_str());
    let named = async || {
        let dns = MemoryDns::default();
        crate::names::publish_once(&plane.state, &dns, true).await.unwrap();
        dns.addresses(NAME)
    };
    let [home, spread]: [IpAddr; 2] = [HOME, SPREAD].map(|at| at.parse().unwrap());
    runs_with(&plane.app, "srv_1", shop, &[active(NAME)]).await;
    runs_with(&plane.app, "srv_2", shop, &[]).await;
    assert_eq!((plane.phase().await, named().await), (Some(SpreadPhase::Starting), vec![home]));
    runs_with(&plane.app, "srv_2", shop, &[active(NAME)]).await;
    assert_eq!((plane.phase().await, named().await), (Some(SpreadPhase::Serving), vec![home, spread]));
}

/// The home fails just as the spread is needed: its last word, still fresh, is older than its silence.
#[tokio::test]
async fn a_home_quiet_as_long_as_a_failover_waits_holds_no_spread_up() {
    let rig = Rig::new().await;
    rig.says(&rig.home, &[active(&rig.name)]).await;
    rig.edge.clock.advance(failover::FAIL_AFTER);
    rig.calls_in(&rig.spread, SPREAD).await;
    rig.says(&rig.spread, &[]).await;
    assert_eq!(rig.phase().await, SpreadPhase::Serving);
}

#[tokio::test]
async fn a_word_from_a_server_on_which_no_spread_starts_reads_where_apps_are_placed_no_more_often() {
    let rig = Rig::new().await;
    rig.says(&rig.spread, &[active(&rig.name)]).await;
    assert_eq!(rig.phase().await, SpreadPhase::Serving, "the home has said nothing");
    let reads = rig.edge.state.servers.whole_reads();
    rig.says(&rig.home, &[active(&rig.name), active(DOMAIN)]).await;
    rig.says(&rig.spread, &[active(&rig.name)]).await;
    assert_eq!(rig.edge.state.servers.whole_reads(), reads);
}

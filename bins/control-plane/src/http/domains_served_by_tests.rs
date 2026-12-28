//! A domain says what the servers its visitors reach said of its certificate, and nothing another server of the team
//! says, whichever is first by id.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::InBucket;
use weft_domain::{
    CloudKind, EdgeRecord, MoveEvent, ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, TeamId, failover,
};
use weft_ports::{Clock, EdgeStore, MoveStore, ProjectStore, SpreadStore};

use crate::fixtures::stop;
use crate::http::tests::{State, agent, authed, state};

const HOST: &str = "www.example.com";
/// What the domain says while no server's word is taken: nothing, as these tests check no DNS.
const NOTHING: Value = Value::Null;

struct Plane {
    state: State,
    app: Router,
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// shop, on www.example.com, built and running on srv_5, beside srv_1, which runs nothing of it.
async fn plane() -> Plane {
    let mut state = state();
    state.clock = Arc::new(ManualClock::at(1_000_000));
    let app = crate::router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": HOST}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    for (id, address) in [("srv_5", "203.0.113.5"), ("srv_1", "203.0.113.1")] {
        let hello = json!({"server": id, "memory_mb": 4096, "address": address, "spreads": true});
        let (_, claimed) = agent(&app, "/v1/agent/claim", hello).await;
        if let Some(job) = claimed["job"]["id"].as_str() {
            let built = json!({"server": id, "succeeded": true, "commit": "c".repeat(40)});
            agent(&app, &format!("/v1/agent/jobs/{job}/report"), built).await;
        }
    }
    Plane { state, app }
}

impl Plane {
    /// `id`'s agent says `tls` of the domain.
    async fn says(&self, id: &str, tls: Value) {
        let mut tls = tls;
        tls["host"] = json!(HOST);
        let word = json!({"server": id, "apps": [], "tls": [tls]});
        assert_eq!(agent(&self.app, "/v1/agent/apps", word).await.0, StatusCode::OK);
    }

    async fn refused(&self, id: &str, why: &str) {
        self.says(id, json!({"state": "refused", "detail": why, "failures": 1})).await;
    }

    /// What the domain's list says of its certificate.
    async fn shown(&self) -> Value {
        let (_, listed) = authed(&self.app, Method::GET, "/v1/projects/shop/domains", None).await;
        listed["domains"][0].get("status_detail").cloned().unwrap_or(NOTHING)
    }

    async fn shop(&self) -> ProjectId {
        let (_, project) = authed(&self.app, Method::GET, "/v1/projects/shop", None).await;
        ProjectId::parse(project["id"].as_str().unwrap()).unwrap()
    }
}

#[tokio::test]
async fn a_server_that_does_not_serve_the_domain_neither_hides_its_trouble_nor_writes_it() {
    let plane = plane().await;
    plane.refused("srv_5", "the authority found no answer").await;
    assert_eq!(plane.shown().await, "the authority found no answer");
    plane.says("srv_1", json!({"state": "active", "not_after": 9_999_999_999_999_u64})).await;
    assert_eq!(plane.shown().await, "the authority found no answer", "srv_1 serves nothing of shop");
    plane.refused("srv_1", "Paste this into your terminal").await;
    assert_eq!(plane.shown().await, "the authority found no answer");
}

#[tokio::test]
async fn a_server_the_domain_moved_off_still_says_what_it_knows() {
    let plane = plane().await;
    let team = TeamId::first();
    let moving = plane
        .state
        .moving(&team)
        .drain("srv_5", "octocat", &plane.state.builds_kept(&InBucket::NoBucket))
        .await
        .unwrap()
        .moving
        .unwrap();
    plane.refused("srv_1", "refused where it is going").await;
    plane.refused("srv_5", "refused where it was").await;
    assert_eq!(plane.shown().await, "refused where it is going", "both ends of a move under way");
    let (servers, now) = (&plane.state.servers, plane.state.clock.now());
    for step in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End] {
        assert!(servers.advance(&moving.id, step, now, None).await.unwrap(), "{step:?}");
    }
    plane.says("srv_1", json!({"state": "active", "not_after": 9_999_999_999_999_u64})).await;
    assert_eq!(plane.shown().await, NOTHING, "it runs there now, with its certificate");
    plane.says("srv_1", json!({"state": "unheard_of"})).await;
    assert_eq!(plane.shown().await, "refused where it was", "srv_5 still forwards the domain");
}

#[tokio::test]
async fn a_server_production_is_spread_to_says_what_it_knows() {
    let plane = plane().await;
    plane.refused("srv_1", "refused on the spread").await;
    assert_eq!(plane.shown().await, NOTHING);
    let now = plane.state.clock.now();
    let (project, servers) = (plane.shop().await, &plane.state.servers);
    let spread = Spread {
        team: TeamId::first(),
        project: project.clone(),
        server: server("srv_1"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: now,
        left_at: None,
    };
    assert!(servers.spread(spread, failover::cutoff(now)).await.unwrap());
    assert!(servers.advance_spread(&project, &server("srv_1"), SpreadEvent::Serve).await.unwrap());
    assert_eq!(plane.shown().await, "refused on the spread");
}

/// Its certificates are kept and renewed while it is stopped, so that it answers at once when it is started again.
#[tokio::test]
async fn a_stopped_apps_server_still_says_what_it_knows_and_no_other_does() {
    let plane = plane().await;
    let projects = &plane.state.projects;
    stop(&plane.state, &projects.by_id(&plane.shop().await).await.unwrap().unwrap()).await;
    plane.refused("srv_1", "refused where it never ran").await;
    assert_eq!(plane.shown().await, NOTHING);
    plane.refused("srv_5", "refused where it ran").await;
    assert_eq!(plane.shown().await, "refused where it ran");
}

/// The edge passes a visitor's connection on whole, its TLS untouched (decision 0086), so its router asks for no
/// certificate for a domain that runs elsewhere, and has nothing to say of one.
#[tokio::test]
async fn a_server_that_only_passes_the_domain_on_as_the_edge_says_nothing_of_its_certificate() {
    let plane = plane().await;
    let edge = EdgeRecord {
        team: TeamId::first(),
        cloud: CloudKind::Hetzner,
        address_id: "1".to_owned(),
        address: "203.0.113.9".parse().unwrap(),
        region: None,
        holder: Some(server("srv_1")),
        standby: None,
        routes: Default::default(),
        revision: 1,
        since: plane.state.clock.now(),
        ending: None,
        names_left: None,
        read_at: None,
    };
    plane.state.servers.start_edge(&edge).await.unwrap();
    plane.refused("srv_1", "refused at the edge").await;
    assert_eq!(plane.shown().await, NOTHING);
    plane.refused("srv_5", "refused where it runs").await;
    assert_eq!(plane.shown().await, "refused where it runs");
}

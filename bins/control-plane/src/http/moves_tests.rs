//! Apps moving between servers (decision 0071), as the control plane tells each server its part in a move and
//! takes what their agents say of it.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_domain::{MoveId, MovePhase, ServerId, Standing, TeamId};
use weft_ports::{AbuseStore, Clock, MoveStore, ServerStore};

use super::router;
use super::routing_table::challenges_passed_tests::passed_among;
use super::tests::{AGENT_TOKEN, State, agent, authed, call, state};

struct Plane {
    state: State,
    app: Router,
    clock: Arc<ManualClock>,
    /// shop's production.
    revision: String,
}

impl Plane {
    /// What `server`'s routing table says of the move of the app on `host`, if anything.
    async fn part(&self, server: &str, host: &str) -> Option<Value> {
        let path = format!("/v1/agent/routes?server={server}");
        let (status, table) = call(&self.app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
        assert_eq!(status, StatusCode::OK, "{table}");
        let routes = table["routes"].as_array().unwrap();
        let route =
            routes.iter().find(|r| r["host"] == host).unwrap_or_else(|| panic!("{server} has no {host}"));
        route.get("moving").cloned()
    }

    /// The addresses whose `X-Forwarded-For` `server`'s router believes.
    async fn forwarders(&self, server: &str) -> Value {
        let path = format!("/v1/agent/routes?server={server}");
        let (_, table) = call(&self.app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
        table.get("forwarders").cloned().unwrap_or_else(|| json!([]))
    }

    async fn routed(&self, server: &str, host: &str) -> bool {
        let path = format!("/v1/agent/routes?server={server}");
        let (_, table) = call(&self.app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
        table["routes"].as_array().unwrap().iter().any(|r| r["host"] == host)
    }

    /// `server` calls in, saying where it is, as an agent does every time, and that it reached `reached` in move `id`.
    async fn says(&self, server: &str, id: &MoveId, reached: &str) {
        let address = if server == "srv_1" { "203.0.113.1" } else { "203.0.113.2" };
        let moves = json!([{"id": id.as_str(), "reached": reached}]);
        let hello = json!({"server": server, "address": address, "moves": moves});
        let (status, claimed) = agent(&self.app, "/v1/agent/claim", hello).await;
        assert_eq!(status, StatusCode::OK, "{claimed}");
    }

    async fn phase(&self, id: &MoveId) -> MovePhase {
        self.state.servers.find_move(id).await.unwrap().unwrap().phase
    }

    /// srv_1 is drained, and shop's production goes the whole way to srv_2: its move is over.
    async fn moved_off_srv_1(&self) -> MoveId {
        let id = self.drain().await;
        self.finish(&id).await;
        id
    }

    /// The move `id` goes the whole way: each server says what it reached, and the window closes.
    async fn finish(&self, id: &MoveId) {
        for (server, reached) in [("srv_2", "staged"), ("srv_1", "stopped"), ("srv_2", "running")] {
            self.says(server, id, reached).await;
        }
        self.clock.advance(Duration::from_secs(11 * 60));
        for (server, address) in [("srv_1", "203.0.113.1"), ("srv_2", "203.0.113.2")] {
            agent(&self.app, "/v1/agent/claim", json!({"server": server, "address": address})).await;
        }
        // The first turn records when the names moved (with none published, at the switch), the next ends the move.
        for _ in 0..2 {
            crate::moving::step_every_team(&self.state).await;
        }
        assert_eq!(self.phase(id).await, MovePhase::Done);
    }

    /// `servers.list`'s row for `id`.
    async fn listed(&self, id: &str) -> Value {
        let (_, servers) = authed(&self.app, Method::GET, "/v1/servers", None).await;
        servers.as_array().unwrap().iter().find(|s| s["id"] == id).cloned().unwrap()
    }

    /// srv_1 starts draining: shop's production is booked onto srv_2.
    async fn drain(&self) -> MoveId {
        let drained = self.state.moving(&TeamId::first()).drain("srv_1", "octocat").await.unwrap();
        drained.moving.unwrap().id
    }
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// shop's production, built and running on srv_1, at 203.0.113.1, beside srv_2, at 203.0.113.2, with more room.
async fn plane() -> Plane {
    let mut state = state();
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": "shop.example.com"})))
        .await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let first = json!({"server": "srv_1", "memory_mb": 2048, "address": "203.0.113.1"});
    let (_, claimed) = agent(&app, "/v1/agent/claim", first).await;
    let job = claimed["job"]["id"].as_str().unwrap();
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "c".repeat(40)});
    agent(&app, &format!("/v1/agent/jobs/{job}/report"), built).await;
    let second = json!({"server": "srv_2", "memory_mb": 4096, "address": "203.0.113.2"});
    agent(&app, "/v1/agent/claim", second).await;
    let revision = started["id"].as_str().unwrap().to_owned();
    Plane { state, app, clock, revision }
}

#[tokio::test]
async fn tells_each_server_its_part_in_a_move_on_every_name_the_app_answers_on() {
    let plane = plane().await;
    assert!(!plane.routed("srv_2", "shop-1757ems0.weft.test").await, "shop runs on srv_1 alone");
    let id = plane.drain().await;
    let arriving = json!({"part": "arriving", "id": id.as_str()});
    assert_eq!(
        plane.part("srv_1", "shop-1757ems0.weft.test").await,
        None,
        "booked: srv_1 serves it as before"
    );
    assert_eq!(
        plane.part("srv_2", "shop-1757ems0.weft.test").await,
        Some(arriving.clone()),
        "srv_2 stages it"
    );
    assert_eq!(plane.part("srv_2", "shop.example.com").await, Some(arriving));

    assert_eq!(plane.forwarders("srv_2").await, json!([]), "nothing forwards to it before the switch");
    plane.says("srv_2", &id, "staged").await;
    let leaving = json!({"part": "leaving", "id": id.as_str()});
    assert_eq!(
        plane.part("srv_1", "shop-1757ems0.weft.test").await,
        Some(leaving.clone()),
        "srv_1 holds and stops it"
    );
    assert_eq!(plane.part("srv_1", "shop.example.com").await, Some(leaving));

    plane.says("srv_1", &id, "stopped").await;
    let forwarding = json!({"part": "forwarding", "id": id.as_str(), "to": "203.0.113.2"});
    assert_eq!(plane.part("srv_1", "shop-1757ems0.weft.test").await, Some(forwarding.clone()));
    assert_eq!(
        plane.part("srv_2", "shop-1757ems0.weft.test").await,
        Some(json!({"part": "arrived", "id": id.as_str()}))
    );
    let placed = plane.state.servers.placements().await.unwrap();
    assert_eq!(placed.iter().map(|p| p.server.as_str()).collect::<Vec<_>>(), ["srv_2"], "switched");
    assert_eq!(plane.forwarders("srv_2").await, json!(["203.0.113.1"]), "srv_2 hears who asked from srv_1");
    assert_eq!(plane.forwarders("srv_1").await, json!([]));
    let servers = [("srv_1", "203.0.113.1"), ("srv_2", "203.0.113.2")];
    assert!(
        passed_among(&plane.app, &servers).await >= 2,
        "on every name shop answers on, srv_2 knows of srv_1"
    );

    plane.says("srv_2", &id, "running").await;
    assert_eq!(plane.phase(&id).await, MovePhase::Started);
    assert_eq!(plane.part("srv_2", "shop-1757ems0.weft.test").await, None, "srv_2 runs it as its own");
    assert_eq!(plane.forwarders("srv_2").await, json!(["203.0.113.1"]), "through the forwarding window");
    assert_eq!(
        plane.part("srv_1", "shop.example.com").await,
        Some(forwarding),
        "until the window has passed"
    );
}

#[tokio::test]
async fn takes_each_step_only_from_the_server_it_is_for_however_often_it_is_said() {
    let plane = plane().await;
    let id = plane.drain().await;
    plane.says("srv_1", &id, "staged").await;
    plane.says("srv_2", &id, "stopped").await;
    assert_eq!(plane.phase(&id).await, MovePhase::Booked, "srv_2 stages it, and srv_1 hands it over");
    plane.says("srv_2", &id, "staged").await;
    plane.says("srv_2", &id, "staged").await;
    assert_eq!(plane.phase(&id).await, MovePhase::Staged, "said again with every claim, taken once");
    let unknown = json!({"server": "srv_2", "moves": [{"id": "not an id", "reached": "running"}]});
    let (status, _) = agent(&plane.app, "/v1/agent/claim", unknown).await;
    assert_eq!(status, StatusCode::OK, "a report of no move is passed over");
    let newer = json!({"server": "srv_2", "moves": [{"id": id.as_str(), "reached": "teleported"}]});
    let (status, _) = agent(&plane.app, "/v1/agent/claim", newer).await;
    assert_eq!(status, StatusCode::OK, "a step from a newer agent is passed over, and the heartbeat taken");
    assert_eq!(plane.phase(&id).await, MovePhase::Staged);
}

#[tokio::test]
async fn takes_a_step_from_a_server_whose_job_still_runs_as_it_renews_the_lease() {
    let plane = plane().await;
    let id = plane.drain().await;
    // Whether the lease is still its own or not: the visitors its router holds wait on the move, not on the job.
    let hello = json!({"server": "srv_2", "moves": [{"id": id.as_str(), "reached": "staged"}]});
    let (status, _) = agent(&plane.app, "/v1/agent/jobs/job_lost/renew", hello).await;
    assert!(status.is_client_error(), "{status}");
    assert_eq!(plane.phase(&id).await, MovePhase::Staged, "no claim comes until the job ends");
}

#[tokio::test]
async fn builds_the_app_again_for_its_target_and_a_build_that_fails_there_cancels_the_move() {
    let plane = plane().await;
    let id = plane.drain().await;
    let missing = json!({"server": "srv_2", "folder": "f2",
        "missing": [{"project": "prj_1", "revision": plane.revision}]});
    let (_, claimed) = agent(&plane.app, "/v1/agent/claim", missing).await;
    let job = claimed["job"]["id"].as_str().expect("srv_2 builds shop again, for the move").to_owned();
    assert_eq!(claimed["job"]["work"]["commit"], "c".repeat(40), "from the commit it was first built from");
    let failed = json!({"server": "srv_2", "succeeded": false, "detail": "`npm ci` exited with 1"});
    let (status, _) = agent(&plane.app, &format!("/v1/agent/jobs/{job}/report"), failed).await;
    assert_eq!(status, StatusCode::OK);
    let cancelled = plane.state.servers.find_move(&id).await.unwrap().unwrap();
    assert_eq!(cancelled.phase, MovePhase::Cancelled);
    assert_eq!(cancelled.why.as_deref(), Some("srv_2 could not stage its build: `npm ci` exited with 1"));
    assert!(!plane.routed("srv_2", "shop-1757ems0.weft.test").await, "shop stays on srv_1");
    let records = plane.state.servers.list(&TeamId::first()).await.unwrap();
    let srv_1 = records.iter().find(|r| r.id == server("srv_1")).unwrap();
    assert_eq!(srv_1.standing, Standing::Active, "the drain stopped: srv_1 takes apps again");
}

/// The build that failed is of a deployment made as a preview, and the move is of production, which serves it.
#[tokio::test]
async fn a_promoted_preview_that_fails_to_build_on_the_target_cancels_productions_move() {
    let plane = plane().await;
    let branch = Some(json!({"branch": "feature"}));
    let (_, preview) = authed(&plane.app, Method::POST, "/v1/projects/shop/deployments", branch).await;
    let preview = preview["id"].as_str().unwrap();
    let (_, claimed) = agent(&plane.app, "/v1/agent/claim", json!({"server": "srv_2"})).await;
    let job = claimed["job"]["id"].as_str().expect("srv_2 has more room, and takes the previews");
    let built = json!({"server": "srv_2", "succeeded": true, "commit": "d".repeat(40)});
    agent(&plane.app, &format!("/v1/agent/jobs/{job}/report"), built).await;
    let promote = format!("/v1/projects/shop/deployments/{preview}/promote");
    let (status, live) = authed(&plane.app, Method::POST, &promote, None).await;
    assert_eq!(status, StatusCode::OK, "{live}");
    let id = plane.drain().await;
    let missing = json!({"server": "srv_2", "folder": "a-new-folder",
        "missing": [{"project": "prj_1", "revision": preview}]});
    let (_, claimed) = agent(&plane.app, "/v1/agent/claim", missing).await;
    let job = claimed["job"]["id"].as_str().expect("srv_2 builds it again");
    let failed = json!({"server": "srv_2", "succeeded": false, "detail": "no space left"});
    agent(&plane.app, &format!("/v1/agent/jobs/{job}/report"), failed).await;
    assert_eq!(plane.phase(&id).await, MovePhase::Cancelled, "production stays on srv_1");
}

/// The build again for a move is a build as any other: an agent too old for what the project asks is not given it, and
/// the app stays where it runs rather than being served there as its source.
#[tokio::test]
async fn a_target_whose_agent_is_too_old_for_what_the_app_asks_cancels_the_move() {
    let plane = plane().await;
    let setting = json!({"dockerfile_path": "ci_cd/Dockerfile"});
    authed(&plane.app, Method::PUT, "/v1/projects/shop", Some(setting)).await;
    let id = plane.drain().await;
    let missing = json!({"server": "srv_2", "version": "0.1.1", "folder": "f2",
        "missing": [{"project": "prj_1", "revision": plane.revision}]});
    let (_, claimed) = agent(&plane.app, "/v1/agent/claim", missing).await;
    assert!(claimed.get("job").is_none(), "{claimed}");
    let cancelled = plane.state.servers.find_move(&id).await.unwrap().unwrap();
    assert_eq!(cancelled.phase, MovePhase::Cancelled);
    assert!(cancelled.why.unwrap().contains("srv_2's agent is 0.1.1"));
    assert!(plane.routed("srv_1", "shop-1757ems0.weft.test").await, "shop stays on srv_1");
}

#[tokio::test]
async fn the_loop_cancels_a_move_that_never_switched_and_then_has_nothing_to_turn() {
    let plane = plane().await;
    let id = plane.drain().await;
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!(turns, vec![(TeamId::first(), Ok(false))], "booked a moment ago: nothing to do yet");
    plane.clock.advance(Duration::from_secs(46 * 60));
    agent(&plane.app, "/v1/agent/claim", json!({"server": "srv_2"})).await;
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!(turns, vec![(TeamId::first(), Ok(true))]);
    let cancelled = plane.state.servers.find_move(&id).await.unwrap().unwrap();
    assert_eq!(cancelled.why.as_deref(), Some("it did not switch within 45 minutes of its booking"));
    assert_eq!(crate::moving::step_every_team(&plane.state).await, Vec::new(), "no move, no server draining");
}

/// Neither server's table names an app that is taken down, so neither says a step of its move.
#[tokio::test]
async fn the_loop_takes_the_move_of_an_app_taken_down_to_its_end() {
    let plane = plane().await;
    let id = plane.drain().await;
    let (by, reason) = (weft_domain::abuse::TakenDownBy::Operator, "phishing".to_owned());
    let project = weft_domain::ProjectId::parse("prj_1").unwrap();
    let down = weft_domain::abuse::Takedown { project, by, reason, at: plane.clock.now() };
    plane.state.reports.take_down(&down).await.unwrap();
    for server in ["srv_1", "srv_2"] {
        assert!(!plane.routed(server, "shop-1757ems0.weft.test").await);
    }
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!(turns, vec![(TeamId::first(), Ok(true))]);
    assert_eq!(plane.phase(&id).await, MovePhase::Done);
    let placed = plane.state.servers.placements().await.unwrap();
    assert_eq!(placed.iter().map(|p| p.server.as_str()).collect::<Vec<_>>(), ["srv_2"]);
}

#[tokio::test]
async fn a_drain_says_the_move_it_began_and_each_record_to_change_by_hand() {
    let plane = plane().await;
    let (status, drained) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
    assert_eq!(status, StatusCode::OK, "{drained}");
    let id = drained["moving"]["id"].clone();
    let moving = json!({"id": id, "app": "shop", "from": "srv_1", "to": "srv_2", "phase": "booked"});
    assert_eq!(drained["moving"], moving);
    assert_eq!(drained["apps"], 1);
    // This control plane publishes no names, so the custom domain reaches production by its server's address.
    let record = json!({"type": "A", "name": "shop", "zone": "example.com", "value": "203.0.113.2"});
    assert_eq!(drained["repoint"][0]["domain"], "shop.example.com");
    assert_eq!(drained["repoint"][0]["records"], json!([record]));

    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    let srv_1 = servers.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").cloned().unwrap();
    assert_eq!(srv_1["status"], "draining");
    let (_, again) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
    assert_eq!(again["moving"], Value::Null, "one app moves off it at a time: {again}");
    assert_eq!(plane.state.servers.moving().await.unwrap().len(), 1);
}

#[tokio::test]
async fn refuses_a_drain_whose_app_fits_on_no_other_server_and_leaves_the_server_taking_apps() {
    let plane = plane().await;
    let (status, _) = authed(&plane.app, Method::POST, "/v1/servers/srv_2/drain", None).await;
    assert_eq!(status, StatusCode::OK, "srv_2 runs nothing, and takes no new apps now");
    let (status, refused) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "conflict");
    let said = refused["message"].as_str().unwrap();
    assert!(
        said.starts_with(
            "shop's production fits on no other server (every server labelled `prod` is offline or draining)"
        ),
        "{said}"
    );
    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    let srv_1 = servers.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").cloned().unwrap();
    assert_eq!(srv_1["status"], "online");
    assert!(plane.state.servers.moving().await.unwrap().is_empty());
}

/// shop.example.com reaches shop by srv_1's address (this control plane publishes no names): once shop's move is over,
/// srv_1 still forwards that domain to srv_2, which still believes who asked from srv_1, and nothing else of shop.
#[tokio::test]
async fn the_server_production_left_forwards_a_domain_on_its_address_after_the_move() {
    let plane = plane().await;
    let id = plane.moved_off_srv_1().await;
    let forwarding = json!({"part": "forwarding", "id": id.as_str(), "to": "203.0.113.2"});
    assert_eq!(plane.part("srv_1", "shop.example.com").await, Some(forwarding));
    assert!(!plane.routed("srv_1", "shop-1757ems0.weft.test").await, "Weft's own names point at srv_2 now");
    assert_eq!(plane.part("srv_2", "shop.example.com").await, None, "srv_2 runs it as its own");
    assert_eq!(plane.forwarders("srv_2").await, json!(["203.0.113.1"]));

    authed(&plane.app, Method::DELETE, "/v1/projects/shop/domains/shop.example.com", None).await;
    assert!(!plane.routed("srv_1", "shop.example.com").await, "nothing left to forward");
    assert_eq!(plane.forwarders("srv_2").await, json!([]));
}

/// Removing the server production left ends its forwarding, and says which record to change: the domain still
/// pointed there.
#[tokio::test]
async fn removing_the_server_says_the_domain_it_forwarded_still_points_there() {
    let plane = plane().await;
    plane.moved_off_srv_1().await;
    let (status, removed) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/remove", None).await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let record = json!({"type": "A", "name": "shop", "zone": "example.com", "value": "203.0.113.2"});
    assert_eq!(removed["repoint"][0]["domain"], "shop.example.com");
    assert_eq!(removed["repoint"][0]["records"], json!([record]));
    assert_eq!(plane.forwarders("srv_2").await, json!([]), "srv_1 forwards nothing now");
}

/// `weft servers list` names the move on both servers, holds the app's room on the one it moves to from the booking,
/// and, once it is over, says which domain the server it left still forwards and the record that ends it.
#[tokio::test]
async fn the_servers_list_names_each_move_on_both_servers_and_what_the_one_left_still_forwards() {
    let plane = plane().await;
    let shop = plane.listed("srv_1").await["reserved_mb"].clone();
    assert_eq!(plane.listed("srv_2").await["reserved_mb"], 0);
    let id = plane.drain().await;
    let moving =
        json!([{"id": id.as_str(), "app": "shop", "from": "srv_1", "to": "srv_2", "phase": "booked"}]);
    let (srv_1, srv_2) = (plane.listed("srv_1").await, plane.listed("srv_2").await);
    assert_eq!((&srv_1["moving"], &srv_2["moving"]), (&moving, &moving));
    assert_eq!(srv_2["reserved_mb"], shop, "the booking holds shop's room on srv_2");
    assert_eq!(srv_2["apps"], Value::Null, "placed there only at the switch");
    assert_eq!(srv_1["forwards"], Value::Null, "its window is the move's own");

    plane.finish(&id).await;
    let (srv_1, srv_2) = (plane.listed("srv_1").await, plane.listed("srv_2").await);
    assert_eq!((&srv_1["moving"], &srv_2["moving"]), (&Value::Null, &Value::Null));
    assert_eq!((&srv_2["reserved_mb"], &srv_2["apps"]), (&shop, &json!(["shop"])));
    let record = json!({"type": "A", "name": "shop", "zone": "example.com", "value": "203.0.113.2"});
    assert_eq!(srv_1["forwards"][0]["domain"], "shop.example.com");
    assert_eq!(srv_1["forwards"][0]["records"], json!([record]));
    assert_eq!(srv_2["forwards"], Value::Null);
}

#[path = "agent_reads_tests.rs"]
mod agent_reads;

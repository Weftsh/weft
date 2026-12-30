//! A production spread across its team's servers (decision 0178), as the control plane tells each server its part
//! and takes what their agents say of the app.

use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::ManualClock;
use weft_domain::{
    AccessPolicy, AgentReport, ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, TeamId, failover,
};
use weft_ports::{Clock, MoveStore, ServerStore, SpreadStore};
use weft_testkit::time_that_ran::Limit;

use super::router;
use super::routing_table::challenges_passed_tests::passed_among;
use super::tests::{AGENT_TOKEN, State, agent, authed, call, state};

#[path = "spreads_certificates_tests.rs"]
mod certificates;

const NOW: u64 = 1_000_000;

struct Plane {
    state: State,
    app: Router,
    /// shop's id, and its production's revision.
    project: String,
    revision: String,
}

fn key(of: &str) -> String {
    format!("ed25519:{}", of.repeat(32))
}

impl Plane {
    /// `server`'s routing table, and its `ETag`.
    async fn table(&self, server: &str) -> (Value, String) {
        let request = Request::builder()
            .uri(format!("/v1/agent/routes?server={server}"))
            .header(header::AUTHORIZATION, format!("Bearer {AGENT_TOKEN}"))
            .body(Body::empty())
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let etag = response.headers()[header::ETAG].to_str().unwrap().to_owned();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (serde_json::from_slice(&body).unwrap(), etag)
    }

    /// The route on `host` in `server`'s table, if it routes it.
    async fn route(&self, server: &str, host: &str) -> Option<Value> {
        let (table, _) = self.table(server).await;
        table["routes"].as_array().unwrap().iter().find(|r| r["host"] == host).cloned()
    }

    /// The other servers serving shop's production that `server`'s table names, by id.
    async fn others(&self, server: &str) -> Vec<String> {
        let route = self.route(server, "shop-1757ems0.weft.test").await.unwrap();
        let servers = route.get("servers").and_then(Value::as_array).cloned().unwrap_or_default();
        servers.iter().map(|s| s["id"].as_str().unwrap().to_owned()).collect()
    }

    /// `server` says shop's production is in `awake` there.
    async fn says(&self, server: &str, awake: &str) {
        let apps = json!([{"project": self.project, "revision": self.revision, "state": awake}]);
        let (status, kept) =
            agent(&self.app, "/v1/agent/apps", json!({"server": server, "apps": apps})).await;
        assert_eq!(status, StatusCode::OK, "{kept}");
    }

    /// `server` says it has yet to build `newest` and serves shop's first deployment meanwhile.
    async fn is_behind(&self, server: &str, newest: &str) {
        let apps = json!([{"project": self.project, "revision": self.revision, "state": "running",
                           "stands_in_for": {"revision": newest}}]);
        let (status, kept) =
            agent(&self.app, "/v1/agent/apps", json!({"server": server, "apps": apps})).await;
        assert_eq!((status, &kept["kept"]), (StatusCode::OK, &json!(1)), "{kept}");
    }

    /// shop's spread on srv_2 is made, as the autoscaler makes one.
    async fn spread(&self) {
        let now = self.state.clock.now();
        let spread = Spread {
            team: TeamId::first(),
            project: ProjectId::parse(&self.project).unwrap(),
            server: ServerId::parse("srv_2").unwrap(),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: now,
            left_at: None,
        };
        assert!(self.state.servers.spread(spread, failover::cutoff(now)).await.unwrap(), "spread");
    }

    async fn phase(&self) -> Option<SpreadPhase> {
        let spreads = self.state.servers.spreads().await.unwrap();
        spreads.into_iter().find(|s| s.server.as_str() == "srv_2").map(|s| s.phase)
    }
}

/// shop's production, built and running on srv_1, at 203.0.113.1, beside srv_2, at 203.0.113.2, which takes spreads;
/// each said its router's key.
async fn plane() -> Plane {
    let mut state = state();
    state.clock = Arc::new(ManualClock::at(NOW));
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": "shop.example.com"})))
        .await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let first =
        json!({"server": "srv_1", "memory_mb": 2048, "address": "203.0.113.1", "router_key": key("a1")});
    let (_, claimed) = agent(&app, "/v1/agent/claim", first).await;
    let job = claimed["job"]["id"].as_str().unwrap();
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "c".repeat(40)});
    agent(&app, &format!("/v1/agent/jobs/{job}/report"), built).await;
    let second = json!({"server": "srv_2", "memory_mb": 4096, "address": "203.0.113.2", "spreads": true,
                        "router_key": key("b2")});
    agent(&app, "/v1/agent/claim", second).await;
    let (_, project) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    let id = |v: &Value| v["id"].as_str().unwrap().to_owned();
    Plane { state, app, project: id(&project), revision: id(&started) }
}

#[tokio::test]
async fn a_spread_runs_its_production_from_its_home_and_is_named_by_the_home_once_its_server_says_it_runs() {
    let plane = plane().await;
    assert_eq!(plane.route("srv_2", "shop-1757ems0.weft.test").await, None, "shop runs on srv_1 alone");
    plane.spread().await;

    let spread = plane.route("srv_2", "shop-1757ems0.weft.test").await.expect("srv_2 runs shop's production");
    assert_eq!(spread["spread_from"], "srv_1", "its web processes alone");
    assert_eq!(spread["servers"], json!([{"id": "srv_1", "address": "203.0.113.1"}]));
    let domain = plane.route("srv_2", "shop.example.com").await.expect("and answers on its custom domain");
    assert_eq!(domain["spread_from"], "srv_1");
    let home = plane.route("srv_1", "shop-1757ems0.weft.test").await.unwrap();
    assert!(home.get("spread_from").is_none(), "{home}");
    let servers = [("srv_1", "203.0.113.1"), ("srv_2", "203.0.113.2")];
    assert!(passed_among(&plane.app, &servers).await >= 4, "each knows the other, from the start");
    let starting = json!([{"id": "srv_2", "address": "203.0.113.2"}]);
    assert_eq!(home["servers"], starting, "running nothing while it starts: believed, never sent to");

    plane.says("srv_2", "waking").await;
    assert_eq!(plane.phase().await, Some(SpreadPhase::Starting), "not yet up");
    plane.says("srv_2", "running").await;
    assert_eq!(plane.phase().await, Some(SpreadPhase::Serving));
    let home = plane.route("srv_1", "shop-1757ems0.weft.test").await.unwrap();
    let named = json!([{"id": "srv_2", "address": "203.0.113.2", "runs": [plane.revision]}]);
    assert_eq!(home["servers"], named, "its router may send on to srv_2 now");
    let (table, _) = plane.table("srv_1").await;
    let routers: Vec<_> = table["routers"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect();
    assert_eq!(routers, [json!("srv_2")], "with srv_2's key, for the channel between them");

    plane.says("srv_1", "running").await;
    let spread = plane.route("srv_2", "shop-1757ems0.weft.test").await.unwrap();
    assert_eq!(spread["servers"][0]["runs"], json!([plane.revision]), "what srv_1's agent said");
    assert_eq!(plane.others("srv_2").await, ["srv_1"], "never itself");
}

#[tokio::test]
async fn a_held_claim_is_answered_at_once_when_a_spread_starts_serving() {
    let plane = plane().await;
    plane.spread().await;
    let (_, etag) = plane.table("srv_1").await;
    // Keep the server's public address: a held claim that omits it clears the record, which would change
    // `addresses` in the routing table (decision 0210) and answer `changed` at once instead of holding.
    let (app, hello) = (
        plane.app.clone(),
        json!({"server": "srv_1", "address": "203.0.113.1", "wait_seconds": 20, "routes": etag}),
    );
    let held = tokio::spawn(async move {
        let limit = Limit::of(Duration::from_secs(10));
        let (_, answer) = call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(AGENT_TOKEN)).await;
        (answer, limit)
    });
    while plane.state.changes.held(&TeamId::first()) == 0 {
        tokio::task::yield_now().await;
    }
    plane.says("srv_2", "running").await;
    let (answer, limit) = held.await.unwrap();
    assert_eq!(answer["changed"], true, "{answer}");
    assert!(
        !limit.is_over(),
        "answered when the spread served, not when the hold ran out: {:?}",
        limit.ran()
    );
}

/// Nobody announces that a server went quiet. The agent of another, whose hold ran out, claims again with the table it
/// has, unread (`HeldClaim.tla`, `ClaimAgain`): the first look of that claim finds it.
#[tokio::test]
async fn a_server_gone_quiet_since_the_last_claim_is_found_by_the_next_ones_first_look() {
    let mut plane = plane().await;
    plane.spread().await;
    plane.says("srv_2", "running").await;
    assert_eq!(plane.others("srv_1").await, ["srv_2"]);
    let (_, etag) = plane.table("srv_1").await;
    let hello = |hold: u64| json!({"server": "srv_1", "address": "203.0.113.1", "wait_seconds": hold, "routes": etag});
    let (_, ran_out) = agent(&plane.app, "/v1/agent/claim", hello(1)).await;
    assert_eq!(ran_out, json!({}));
    plane.state.clock = Arc::new(ManualClock::at(NOW + failover::FAIL_AFTER.as_millis() as u64 + 1));
    plane.app = router(plane.state.clone());
    let limit = Limit::of(Duration::from_secs(10));
    let (_, answer) = agent(&plane.app, "/v1/agent/claim", hello(20)).await;
    assert_eq!(answer, json!({"changed": true}));
    assert!(!limit.is_over(), "found as the hold ran out: {:?}", limit.ran());
    let home = plane.route("srv_1", "shop-1757ems0.weft.test").await.unwrap();
    assert!(home.get("servers").is_none(), "{home}");
}

#[tokio::test]
async fn a_spread_of_a_production_made_private_since_runs_nowhere_but_its_home() {
    let plane = plane().await;
    plane.spread().await;
    let removed =
        authed(&plane.app, Method::DELETE, "/v1/projects/shop/domains/shop.example.com", None).await;
    assert_eq!(removed.0, StatusCode::OK, "{}", removed.1);
    let (status, made) =
        authed(&plane.app, Method::PUT, "/v1/projects/shop/access/private", Some(json!({"private": "on"})))
            .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let (table, _) = plane.table("srv_2").await;
    assert_eq!(table.get("private"), None, "its callers reach it at one server: {table}");
    assert_eq!(plane.route("srv_2", "shop-1757ems0.weft.test").await, None);
    plane.says("srv_2", "running").await;
    let (home, _) = plane.table("srv_1").await;
    let private = &home["private"].as_array().unwrap()[0];
    assert!(private.get("servers").is_none(), "{private}");
}

#[tokio::test]
async fn production_says_every_one_of_its_servers_that_has_yet_to_build_it() {
    let plane = plane().await;
    let (_, started) = authed(&plane.app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&plane.app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let job = claimed["job"]["id"].as_str().unwrap();
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "d".repeat(40)});
    agent(&plane.app, &format!("/v1/agent/jobs/{job}/report"), built).await;
    let newest = started["id"].as_str().unwrap();
    let production = async || {
        let (_, list) = authed(&plane.app, Method::GET, "/v1/projects/shop/deployments", None).await;
        assert_eq!((&list[0]["id"], &list[0]["production"]), (&started["id"], &json!(true)), "{list}");
        (list[0].get("moving_over").cloned(), list[0].get("also_moving_over").cloned())
    };
    let behind = |server: &str| json!({"server": server, "serves": plane.revision});
    plane.is_behind("srv_1", newest).await;
    assert_eq!(production().await, (Some(behind("srv_1")), None), "it runs on its home alone");

    plane.spread().await;
    assert_eq!(production().await, (Some(behind("srv_1")), None), "srv_2 has said nothing");
    plane.is_behind("srv_2", newest).await;
    assert_eq!(
        production().await,
        (Some(behind("srv_1")), Some(json!([behind("srv_2")]))),
        "both are behind"
    );

    let project = ProjectId::parse(&plane.project).unwrap();
    let srv_2 = ServerId::parse("srv_2").unwrap();
    assert!(plane.state.servers.advance_spread(&project, &srv_2, SpreadEvent::End).await.unwrap());
    assert_eq!(production().await, (Some(behind("srv_1")), None), "srv_2's last word outlives its spread");
}

#[tokio::test]
async fn a_spread_is_listed_under_its_server_and_on_production_as_it_starts_serves_and_leaves() {
    let plane = plane().await;
    let listed = |server: &str, servers: &Value| -> (Vec<String>, u64) {
        let server = servers.as_array().unwrap().iter().find(|s| s["id"] == server).unwrap();
        let apps = server.get("apps").and_then(Value::as_array).cloned().unwrap_or_default();
        let apps = apps.iter().map(|a| a.as_str().unwrap().to_owned()).collect();
        (apps, server["reserved_mb"].as_u64().unwrap())
    };
    let runs_on = |deployments: &Value| deployments[0].get("runs_on").cloned();
    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    assert_eq!(listed("srv_2", &servers), (Vec::new(), 0), "nothing on srv_2 yet");
    let (_, deployments) = authed(&plane.app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(runs_on(&deployments), None, "it runs on its home alone");

    plane.spread().await;
    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    let starting = vec!["shop (spread from srv_1, starting)".to_owned()];
    assert_eq!(listed("srv_2", &servers), (starting, 512), "holding its room as it starts");
    assert_eq!(listed("srv_1", &servers).0, ["shop"], "its home");
    let (_, deployments) = authed(&plane.app, Method::GET, "/v1/projects/shop/deployments", None).await;
    let on = json!([{"server": "srv_1", "runs_as": "home"}, {"server": "srv_2", "runs_as": "starting"}]);
    assert_eq!(runs_on(&deployments), Some(on));

    plane.says("srv_2", "running").await;
    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    assert_eq!(listed("srv_2", &servers).0, ["shop (spread from srv_1)"]);
    let (_, deployments) = authed(&plane.app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(runs_on(&deployments).unwrap()[1]["runs_as"], "serving");
    plane.says("srv_2", "stopped").await;
    let (_, deployments) = authed(&plane.app, Method::GET, "/v1/projects/shop/deployments", None).await;
    let stopped = runs_on(&deployments).unwrap();
    assert_eq!(stopped[1]["runs_as"], "sending on", "its server stopped it for filling the disk: {stopped}");

    let project = ProjectId::parse(&plane.project).unwrap();
    let srv_2 = ServerId::parse("srv_2").unwrap();
    assert!(plane.state.servers.advance_spread(&project, &srv_2, SpreadEvent::End).await.unwrap());
    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    assert_eq!(listed("srv_2", &servers), (vec!["shop (spread from srv_1, leaving)".to_owned()], 512));
    let at = plane.state.clock.now();
    assert!(plane.state.servers.names_left(&project, &srv_2, at).await.unwrap(), "its names left it");
    assert!(plane.state.servers.advance_spread(&project, &srv_2, SpreadEvent::Gone).await.unwrap());
    let (_, servers) = authed(&plane.app, Method::GET, "/v1/servers", None).await;
    assert_eq!(listed("srv_2", &servers), (Vec::new(), 0), "gone, and its room with it");
    let (_, deployments) = authed(&plane.app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(runs_on(&deployments), None);
}

/// The failover makes srv_2, which holds the only copy left, the home between the two reads its table is built from: the
/// table names shop there all the same, where its agent would otherwise stop it (`specs/tla/SpreadTable.tla`).
#[tokio::test]
async fn a_table_read_as_a_failover_lands_names_the_app_on_the_server_left_running_it() {
    let plane = plane().await;
    plane.spread().await;
    plane.says("srv_2", "running").await;
    let servers = &plane.state.servers;
    let (srv_2, quiet) = (ServerId::parse("srv_2").unwrap(), plane.state.clock.now());
    let later = quiet.plus(Duration::from_secs(1));
    let calls =
        AgentReport { address: Some("203.0.113.2".parse().unwrap()), ..AgentReport::new("0.1.0", None) };
    servers.seen(&srv_2, &TeamId::first(), &calls, later).await.unwrap();
    let home = servers.placements().await.unwrap().remove(0);
    servers.after_the_next_read(move |servers| {
        let failing = pin!(servers.fail_over(&home, &srv_2, home.memory_mb, quiet, later, "srv_1 failed"));
        // The fake answers at once.
        let done = failing.poll(&mut Context::from_waker(Waker::noop()));
        assert!(matches!(done, Poll::Ready(Ok(true))), "shop starts again on srv_2");
    });

    let route = plane.route("srv_2", "shop-1757ems0.weft.test").await.expect("srv_2 still runs shop");
    assert_eq!((route.get("spread_from"), route.get("servers")), (None, None), "as its home, alone");
    assert_eq!(route["memory_mb"], 512, "with what is set aside for it there");
    assert_eq!(plane.phase().await, None, "its spread went with the failover");
}

/// A private production runs on its home alone, and nothing of one taken down runs: its spread goes with it, rather than
/// hold memory on srv_2 until both servers are quiet.
#[tokio::test]
async fn a_production_made_private_or_taken_down_gives_back_the_room_its_spread_held() {
    let plane = plane().await;
    plane.spread().await;
    plane.says("srv_2", "running").await;
    crate::moving::step_every_team(&plane.state).await;
    assert_eq!(plane.phase().await, Some(SpreadPhase::Serving), "an open production keeps its spread");
    authed(&plane.app, Method::DELETE, "/v1/projects/shop/domains/shop.example.com", None).await;
    let access = "/v1/projects/shop/access/private";
    let (status, shown) = authed(&plane.app, Method::PUT, access, Some(json!({"private": "on"}))).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert_eq!(plane.phase().await, Some(SpreadPhase::Leaving), "ended with the change");

    let plane = self::plane().await;
    plane.spread().await;
    plane.says("srv_2", "running").await;
    let takedown = Some(json!({"reason": "a report"}));
    let (status, down) = authed(&plane.app, Method::POST, "/v1/abuse/takedowns/shop", takedown).await;
    assert_eq!(status, StatusCode::OK, "{down}");
    crate::moving::step_every_team(&plane.state).await;
    assert_eq!(plane.phase().await, Some(SpreadPhase::Leaving), "ended by the loop's next turn");
}

/// A spread the autoscaler makes as the policy changes is missed by the change itself.
#[tokio::test]
async fn the_loop_ends_a_spread_made_as_its_production_became_private() {
    let plane = plane().await;
    let project = ProjectId::parse(&plane.project).unwrap();
    let private = AccessPolicy { private: true, ..AccessPolicy::default() };
    assert!(weft_testkit::with_access(&*plane.state.projects, &project, &private).await.unwrap());
    plane.spread().await;
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!(turns, [(TeamId::first(), Ok(true))]);
    assert_eq!(plane.phase().await, None, "one still starting goes at once");
}

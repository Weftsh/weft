//! Held claims while a build waits that their server cannot take (decision 0043): what a claim that looks asks first, and
//! that it is handed the build as soon as something makes it its server's. A build that nothing hands out ends as any
//! server of the team asks (`specs/tla/PreviewRemovalQueue.tla`, decision 0087).

use std::collections::BTreeSet;
use std::sync::Arc;

use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::{Move, MoveCause, MoveId, MovePhase, ProjectSlug, ServerId};
use weft_ports::{Clock, MoveStore, ServerStore};

use super::super::billing::tests::SECRET;
use super::*;

/// Servers of the first team, each with every label from its first call on.
struct Team {
    state: State,
    app: axum::Router,
}

impl Team {
    async fn with(state: State, servers: &[&str]) -> Self {
        let team = Self { app: router(state.clone()), state };
        for server in servers {
            assert_eq!(team.asks(server).await, json!({}));
        }
        team
    }

    /// What a member is answered who does something at `path`.
    async fn does(&self, method: Method, path: &str, body: Value) -> Value {
        let (status, answer) = call(&self.app, method, &format!("/v1/{path}"), Some(body), Some(TOKEN)).await;
        assert!(status.is_success(), "{path}: {answer}");
        answer
    }

    async fn labels(&self, server: &str, labels: &str) {
        self.does(Method::PUT, &format!("servers/{server}/labels"), json!({"labels": labels})).await;
    }

    async fn has(&self, name: &str) {
        self.does(Method::POST, "projects", json!({"name": name, "repo": format!("acme/{name}")})).await;
    }

    async fn deploys(&self, name: &str, branch: &str) {
        self.does(Method::POST, &format!("projects/{name}/deployments"), json!({"branch": branch})).await;
    }

    /// The status of `name`'s newest deployment, and why it ended as it did.
    async fn newest(&self, name: &str) -> (Value, Value) {
        let path = format!("/v1/projects/{name}/deployments");
        let (_, list) = call(&self.app, Method::GET, &path, None, Some(TOKEN)).await;
        (list[0]["status"].clone(), list[0]["error"].clone())
    }

    /// What `server`'s agent is answered at `path`, where it says `more` too.
    async fn says(&self, server: &str, path: &str, more: Value) -> (StatusCode, Value) {
        let mut body = json!({"server": server, "memory_mb": 4096, "arch": "x86_64"});
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let key = key_of(&self.state, "team_default", server);
        call(&self.app, Method::POST, &format!("/v1/agent/{path}"), Some(body), Some(&key)).await
    }

    /// What `server` is given as it asks, not held.
    async fn asks(&self, server: &str) -> Value {
        self.says(server, "claim", json!({})).await.1
    }

    /// `server` builds what it is given next: the repository it is of.
    async fn builds(&self, server: &str) -> Value {
        let given = self.asks(server).await;
        let id = given["job"]["id"].as_str().unwrap_or_else(|| panic!("{server} was given nothing: {given}"));
        let (status, said) =
            self.says(server, &format!("jobs/{id}/report"), json!({"succeeded": true})).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        given["job"]["work"]["repo"].clone()
    }

    /// `server`'s claim, held, which says `more` too: it has looked and found nothing.
    async fn holds(&self, server: &str, more: Value) -> tokio::task::JoinHandle<(Value, Duration)> {
        let key = key_of(&self.state, "team_default", server);
        let (etag, _) = routes_of(&self.app, &key, server).await;
        let mut hello = json!({"server": server, "memory_mb": 4096, "arch": "x86_64", "wait_seconds": 20,
            "routes": etag});
        hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let held = claim_as(&self.app, &key, hello);
        subscribed(&self.state, "team_default").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!held.is_finished(), "there is nothing for {server} yet");
        held
    }
}

/// The repository of the build a held claim was given, and at once.
async fn given(held: tokio::task::JoinHandle<(Value, Duration)>) -> String {
    let (answer, took) = held.await.unwrap();
    assert!(took < Duration::from_secs(5), "given at once, not as its hold ran out: {took:?}");
    answer["job"]["work"]["repo"].as_str().unwrap_or_else(|| panic!("{answer}")).to_owned()
}

/// Shop has a preview that waits, as srv_1, the team's only server, takes production alone.
async fn a_preview_waits() -> Team {
    let team = Team::with(state(), &["srv_1"]).await;
    team.labels("srv_1", "prod,build").await;
    team.has("shop").await;
    team.deploys("shop", "feature/login").await;
    team
}

#[tokio::test]
async fn a_preview_that_waits_is_given_to_a_held_claim_as_its_server_gets_the_label() {
    let team = a_preview_waits().await;
    let held = team.holds("srv_1", json!({})).await;
    team.labels("srv_1", "prod,preview,build").await;
    assert_eq!(given(held).await, "acme/shop");
}

#[tokio::test]
async fn a_preview_that_waits_is_given_to_a_new_server_with_the_label_by_its_first_claim() {
    let team = a_preview_waits().await;
    let held = team.holds("srv_1", json!({})).await;
    assert_eq!(team.asks("srv_2").await["job"]["work"]["repo"], "acme/shop");
    assert!(!held.is_finished(), "it is none of srv_1's");
}

/// Shop's deploy waits for srv_1, which is at work on blog's and claims nothing until it ends: the job it is at.
async fn shop_waits_for_srv_1_at_work(shop_is_live: bool) -> (Team, String) {
    let team = Team::with(state(), &["srv_1", "srv_2"]).await;
    // Only srv_1 can be given an app until both have their place there.
    team.labels("srv_2", "preview").await;
    team.has("shop").await;
    team.has("blog").await;
    team.deploys("shop", "main").await;
    let first = team.asks("srv_1").await;
    let report = format!("jobs/{}/report", first["job"]["id"].as_str().unwrap());
    let ended =
        json!({"succeeded": shop_is_live, "commit": "c".repeat(40), "detail": "npm run build exited with 1"});
    assert_eq!(team.says("srv_1", &report, ended).await.0, StatusCode::OK);
    team.deploys("blog", "main").await;
    let job = team.asks("srv_1").await;
    assert_eq!(job["job"]["work"]["repo"], "acme/blog", "{job}");
    team.deploys("shop", "main").await;
    team.labels("srv_2", "prod,preview").await;
    (team, job["job"]["id"].as_str().unwrap().to_owned())
}

/// Of an app with nothing live, the server it moves to builds the first deploy, so that the move can go on.
#[tokio::test]
async fn an_apps_first_deploy_is_given_to_a_held_claim_as_a_move_to_its_server_is_booked() {
    let (team, _) = shop_waits_for_srv_1_at_work(false).await;
    let held = team.holds("srv_2", json!({})).await;
    let drained = team.does(Method::POST, "servers/srv_1/drain", json!({})).await;
    assert_eq!(drained["moving"]["app"], "shop", "{drained}");
    assert_eq!(given(held).await, "acme/shop");
}

/// Of a live one that moves for memory, neither server is given a deploy before the switch.
#[tokio::test]
async fn a_deploy_of_an_app_that_moves_for_memory_is_given_to_no_held_claim_of_either_server() {
    let team = Team::with(state(), &["srv_1"]).await;
    team.has("shop").await;
    team.deploys("shop", "main").await;
    assert_eq!(team.builds("srv_1").await, "acme/shop");
    let takes_memory = json!({"takes_memory": true});
    assert_eq!(team.says("srv_2", "claim", takes_memory.clone()).await.1, json!({}));
    let placed = team.state.servers.placements().await.unwrap().remove(0);
    let now = team.state.clock.now();
    let moving = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: placed.project,
        environment: placed.environment,
        from: placed.server,
        to: ServerId::parse("srv_2").unwrap(),
        memory_mb: 2048,
        phase: MovePhase::Booked,
        cause: MoveCause::Memory,
        booked_at: now,
        changed_at: now,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(team.state.servers.book(moving).await.unwrap());
    let held = [team.holds("srv_1", takes_memory.clone()).await, team.holds("srv_2", takes_memory).await];
    team.deploys("shop", "main").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(held.iter().all(|held| !held.is_finished()), "both looked, and wait on");
    assert_eq!(team.newest("shop").await.0, "building", "it waits for the switch");
}

/// Of a live one, the server it leaves builds until the switch, and the one it moved to from then on.
#[tokio::test]
async fn an_apps_deploy_is_given_to_a_held_claim_as_its_move_to_that_server_is_made() {
    let (team, job) = shop_waits_for_srv_1_at_work(true).await;
    let drained = team.does(Method::POST, "servers/srv_1/drain", json!({})).await;
    assert_eq!(drained["moving"]["app"], "shop", "{drained}");
    let reached = |step: &str| json!({"moves": [{"id": drained["moving"]["id"], "reached": step}]});
    assert_eq!(team.says("srv_2", "claim", reached("staged")).await.1, json!({}));
    let held = team.holds("srv_2", json!({})).await;
    let (status, said) = team.says("srv_1", &format!("jobs/{job}/renew"), reached("stopped")).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(given(held).await, "acme/shop");
}

#[tokio::test]
async fn a_deploy_that_waits_and_was_removed_ends_with_the_claim_of_a_server_that_could_not_build_it() {
    let team = a_preview_waits().await;
    assert_eq!(team.asks("srv_1").await, json!({}));
    assert_eq!(team.newest("shop").await.0, "building", "it waits");
    team.does(Method::POST, "projects/shop/previews/remove", json!({"branch": "feature/login"})).await;
    assert_eq!(team.newest("shop").await.0, "building", "nobody has asked since");
    assert_eq!(team.asks("srv_1").await, json!({}));
    assert_eq!(team.newest("shop").await.0, "skipped");
}

/// `OldEnds` of `specs/tla/ProjectStop.tla`: the server it would be for may be away, or there may be none.
#[tokio::test]
async fn a_deploy_from_before_its_project_was_stopped_ends_with_the_claim_of_a_server_that_could_not_build_it()
 {
    let team = a_preview_waits().await;
    assert_eq!(team.asks("srv_1").await, json!({}));
    let (id, shop) = (TeamId::first(), ProjectSlug::parse("shop").unwrap());
    team.state.projects.stop_project(&id, &shop, "octocat", team.state.clock.now(), BTreeSet::new());
    assert_eq!(team.newest("shop").await.0, "building", "nobody has asked since");
    assert_eq!(team.asks("srv_1").await, json!({}));
    let (status, why) = team.newest("shop").await;
    assert_eq!(status, "failed");
    assert!(why.as_str().is_some_and(|why| why.starts_with("shop was stopped after this deploy")), "{why}");
}

#[tokio::test]
async fn a_deploy_that_the_plan_holds_back_ends_with_the_claim_of_a_server_that_could_not_build_it() {
    let billed = state().with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    let team = Team::with(billed, &["srv_1", "srv_2"]).await;
    team.labels("srv_2", "preview").await;
    for name in ["shop", "blog"] {
        team.has(name).await;
        team.deploys(name, "main").await;
    }
    assert_eq!(team.asks("srv_2").await, json!({}));
    assert_eq!(team.newest("blog").await.0, "building", "nothing is live yet, so both go on");
    assert_eq!(team.builds("srv_1").await, "acme/shop");
    assert_eq!(team.asks("srv_2").await, json!({}));
    let (status, why) = team.newest("blog").await;
    assert_eq!(status, "failed");
    assert!(why.as_str().is_some_and(|why| why.starts_with("Your first app is live.")), "{why}");
}

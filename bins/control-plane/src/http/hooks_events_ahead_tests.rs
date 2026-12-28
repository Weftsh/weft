//! What a team's webhooks are told of a deploy, whichever server is handed its build first (decision 0236): its app's own,
//! or a build server that makes it ahead (decision 0094). `deploy.started` first and once, then one end.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeBuckets, ManualClock};
use weft_domain::{BuildSetting, EnvName, ProjectId, ServerId, ServerLabel, TeamId, WebhookEndpointId};
use weft_ports::{EnvStore as _, ServerStore as _};

use super::hooks_events_tests::{POLICY, report};
use super::tests::{State, agent, authed, state};

/// The server shop and blog run on, and the one that builds for others.
const APP: &str = "srv_app";
const BUILDS: &str = "srv_build";

struct Team {
    app: Router,
    state: State,
    clock: Arc<ManualClock>,
    hook: WebhookEndpointId,
}

impl Team {
    /// A team with a bucket, whose shop is built on `first`, and a webhook told of everything deploys do.
    async fn building_on(first: &str) -> Self {
        let buckets = Arc::new(FakeBuckets::default());
        buckets.make("acme-weft", "AKIAACME", "s3cr3t-acme");
        let clock = Arc::new(ManualClock::at(1_000_000));
        let mut state = state().with_buckets(buckets);
        (state.clock, state.build_policy) = (clock.clone(), POLICY);
        let app = super::router(state.clone());
        let bucket = json!({"endpoint": "https://s3.eu-central-1.amazonaws.com", "region": "eu-central-1",
            "bucket": "acme-weft", "access_key_id": "AKIAACME", "secret_access_key": "s3cr3t-acme"});
        let hook = json!({"url": "https://hooks.example.com/weft",
            "events": ["deploy.started", "deploy.succeeded", "deploy.failed"]});
        let calls = [
            (Method::PUT, "/v1/storage", bucket),
            (Method::POST, "/v1/hooks", hook),
            (Method::POST, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})),
            (Method::POST, "/v1/projects", json!({"name": "blog", "repo": "acme/blog"})),
        ];
        for (method, path, body) in calls {
            let (status, said) = authed(&app, method, path, Some(body)).await;
            assert!(status.is_success(), "{path}: {said}");
        }
        let hook = state.hooks().list(&TeamId::first()).await.unwrap().remove(0).id;
        let team = Self { app, state, clock, hook };
        let own = if first == APP { "prod,preview,build" } else { "prod,preview" };
        for (server, labels) in [(APP, own), (BUILDS, "build")] {
            assert_eq!(team.asks(server).await, json!({}));
            let (id, labels) = (ServerId::parse(server).unwrap(), ServerLabel::parse_set(labels).unwrap());
            assert!(team.state.servers.label(&TeamId::first(), &id, labels).await.unwrap());
        }
        team
    }

    /// A new deploy of `project`, by its id.
    async fn deploys(&self, project: &str) -> String {
        let path = format!("/v1/projects/{project}/deployments");
        let (status, made) = authed(&self.app, Method::POST, &path, None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{made}");
        made["id"].as_str().unwrap().to_owned()
    }

    async fn asks(&self, server: &str) -> Value {
        self.asks_saying(server, json!({})).await
    }

    /// What `server` is given as it asks for work and says `more` of itself.
    async fn asks_saying(&self, server: &str, more: Value) -> Value {
        let mut hello = json!({"server": server, "memory_mb": 4096, "arch": "x86_64", "builds_ahead": true,
            "runs": true, "takes_folders": true, "folder": "folder_1"});
        hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let (status, given) = agent(&self.app, "/v1/agent/claim", hello).await;
        assert_eq!(status, StatusCode::OK, "{given}");
        given
    }

    /// What `first` is given for the deploy that waits. The app's server hands it over by asking before a build server.
    async fn hands(&self, first: &str, more: Value) -> Value {
        if first == BUILDS {
            assert_eq!(self.asks(APP).await, json!({}), "its job waits for the build made ahead");
        }
        self.asks_saying(first, more).await
    }

    /// The build of the deploy that waits, handed to `first`: its job's id.
    async fn begins(&self, first: &str) -> String {
        let given = self.hands(first, json!({})).await;
        assert_eq!(given["job"]["work"]["ahead"] == true, first == BUILDS, "{given}");
        id_of(&given)
    }

    async fn ends(&self, server: &str, job: &str, succeeded: bool) {
        assert_eq!(report(&self.app, job, server, succeeded).await, StatusCode::OK);
    }

    /// The bodies the webhook was queued of `deployment`, oldest first.
    async fn bodies(&self, deployment: &str) -> Vec<Value> {
        let rows = self.state.hooks().deliveries(&TeamId::first(), &self.hook).await.unwrap();
        let bodies = rows.iter().rev().map(|row| serde_json::from_str(&row.payload).unwrap());
        bodies.filter(|body: &Value| body["data"]["deployment"] == deployment).collect()
    }

    async fn told(&self, deployment: &str) -> Vec<String> {
        let bodies = self.bodies(deployment).await;
        bodies.iter().map(|body| body["type"].as_str().unwrap().to_owned()).collect()
    }
}

fn id_of(given: &Value) -> String {
    given["job"]["id"].as_str().unwrap_or_else(|| panic!("nothing was given: {given}")).to_owned()
}

#[tokio::test]
async fn a_deploy_is_told_started_as_the_first_server_is_handed_it_and_not_again() {
    for first in [APP, BUILDS] {
        let team = Team::building_on(first).await;
        let deployment = team.deploys("shop").await;
        assert!(team.told(&deployment).await.is_empty(), "nobody has it yet");
        let mut job = team.begins(first).await;
        let data = json!({"project": "shop", "deployment": deployment, "branch": "main", "environment": "production"});
        let bodies = team.bodies(&deployment).await;
        assert_eq!(bodies.len(), 1, "{first}: told before the build ends: {bodies:?}");
        assert_eq!((&bodies[0]["type"], &bodies[0]["data"]), (&json!("deploy.started"), &data), "{first}");
        if first == BUILDS {
            team.ends(BUILDS, &job, true).await;
            let own = team.asks(APP).await;
            assert_eq!(own["job"]["work"]["built_ahead"], true, "{own}");
            assert_eq!(team.told(&deployment).await, ["deploy.started"], "the app's server has it now");
            job = id_of(&own);
        }
        team.ends(APP, &job, true).await;
        assert_eq!(team.told(&deployment).await, ["deploy.started", "deploy.succeeded"], "{first}");
    }
}

/// A build made ahead that failed gave `deploy.failed` alone: the app's server never takes that deploy's job.
#[tokio::test]
async fn a_deploy_whose_build_fails_is_told_started_and_failed() {
    for first in [APP, BUILDS] {
        let team = Team::building_on(first).await;
        let deployment = team.deploys("shop").await;
        let job = team.begins(first).await;
        team.ends(first, &job, false).await;
        assert_eq!(team.asks(APP).await, json!({}), "{first}: it is over");
        assert_eq!(team.told(&deployment).await, ["deploy.started", "deploy.failed"], "{first}");
    }
}

#[tokio::test]
async fn a_deploy_whose_build_runs_past_its_time_limit_is_told_started_and_failed() {
    for first in [APP, BUILDS] {
        let team = Team::building_on(first).await;
        let deployment = team.deploys("shop").await;
        let renew = format!("/v1/agent/jobs/{}/renew", team.begins(first).await);
        for _ in 0..=POLICY.max_renewals {
            assert_eq!(team.told(&deployment).await, ["deploy.started"], "{first}");
            team.clock.advance(Duration::from_secs(10));
            agent(&team.app, &renew, json!({"server": first})).await;
        }
        assert_eq!(team.asks(APP).await, json!({}), "{first}: it is over");
        assert_eq!(team.told(&deployment).await, ["deploy.started", "deploy.failed"], "{first}");
    }
}

#[tokio::test]
async fn a_deploy_whose_server_goes_quiet_on_every_attempt_is_told_started_and_failed() {
    for first in [APP, BUILDS] {
        let team = Team::building_on(first).await;
        let deployment = team.deploys("shop").await;
        for _ in 0..POLICY.max_attempts {
            team.begins(first).await;
            assert_eq!(team.told(&deployment).await, ["deploy.started"], "{first}");
            team.clock.advance(Duration::from_secs(31));
        }
        assert_eq!(team.asks(APP).await, json!({}), "{first}: it is over");
        assert_eq!(team.told(&deployment).await, ["deploy.started", "deploy.failed"], "{first}");
    }
}

/// shop's server is at work on blog, so an idle one begins shop. That one goes quiet, and shop's server builds it.
#[tokio::test]
async fn a_deploy_its_own_server_builds_after_a_build_server_went_quiet_is_told_started_once() {
    let team = Team::building_on(APP).await;
    team.deploys("shop").await;
    let placed = team.begins(APP).await;
    team.ends(APP, &placed, true).await;
    team.deploys("blog").await;
    let blog = id_of(&team.asks(APP).await);
    let deployment = team.deploys("shop").await;
    let ahead = team.asks(BUILDS).await;
    assert_eq!(ahead["job"]["work"]["ahead"], true, "{ahead}");
    assert_eq!(team.told(&deployment).await, ["deploy.started"]);
    team.ends(APP, &blog, true).await;
    team.clock.advance(Duration::from_secs(31));
    let own = team.asks(APP).await;
    assert_eq!(
        (&own["job"]["work"]["ahead"], &own["job"]["work"]["repo"]),
        (&Value::Null, &json!("acme/shop"))
    );
    assert_eq!(team.told(&deployment).await, ["deploy.started"]);
    team.ends(APP, &id_of(&own), true).await;
    assert_eq!(team.told(&deployment).await, ["deploy.started", "deploy.succeeded"]);
}

/// Its variables do not open, sealed for another name, or its Dockerfile is one the agent is too old to know of.
#[tokio::test]
async fn a_build_refused_as_it_is_claimed_is_told_failed_and_never_started() {
    for (first, too_old) in [(APP, false), (BUILDS, false), (APP, true), (BUILDS, true)] {
        let team = Team::building_on(first).await;
        if too_old {
            let dockerfile = [(BuildSetting::Dockerfile, "ci/Dockerfile")];
            team.state.projects().set_build(&TeamId::first(), "shop", &dockerfile).await.unwrap();
        } else {
            let hello = Some(json!({"value": "hello"}));
            authed(&team.app, Method::PUT, "/v1/projects/shop/env/GREETING", hello).await;
            let shop: ProjectId = team.state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
            let mut moved = team.state.env.list(&shop).await.unwrap().remove(0);
            moved.name = EnvName::parse("OTHER").unwrap();
            team.state.env.set(&shop, moved).await.unwrap();
        }
        let deployment = team.deploys("shop").await;
        let given = team.hands(first, json!({"version": "0.1.1"})).await;
        assert_eq!(given, json!({}), "{first}, too old: {too_old}");
        assert_eq!(team.asks(APP).await, json!({}), "it is over");
        assert_eq!(team.told(&deployment).await, ["deploy.failed"], "{first}, too old: {too_old}");
    }
}

#[tokio::test]
async fn a_build_made_again_and_a_run_tell_nothing() {
    for first in [APP, BUILDS] {
        let team = Team::building_on(first).await;
        let deployment = team.deploys("shop").await;
        let mut job = team.begins(first).await;
        if first == BUILDS {
            team.ends(BUILDS, &job, true).await;
            job = id_of(&team.asks(APP).await);
        }
        team.ends(APP, &job, true).await;

        let shop = team.state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
        let missing = json!({"missing": [{"project": shop.as_str(), "revision": deployment}]});
        let again = team.asks_saying(APP, missing).await;
        assert_eq!(again["job"]["work"]["again"], true, "{again}");
        team.ends(APP, &id_of(&again), true).await;

        let command = Some(json!({"command": "node migrate.js"}));
        let (status, made) = authed(&team.app, Method::POST, "/v1/projects/shop/runs", command).await;
        assert_eq!(status, StatusCode::OK, "{made}");
        let run = team.asks(APP).await;
        assert_eq!(run["job"]["work"]["kind"], "run", "{run}");
        team.ends(APP, &id_of(&run), true).await;

        let rows = team.state.hooks().deliveries(&TeamId::first(), &team.hook).await.unwrap();
        assert_eq!(rows.len(), 2, "{first}: the deploy's own two: {rows:?}");
    }
}

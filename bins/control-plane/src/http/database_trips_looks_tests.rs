//! What a claim for work looks at (decision 0043), on a real Postgres, whose one statement says it all: held to
//! `specs/tla/HeldClaim.tla` where something changes after the look, and to `specs/tla/Deploys.tla` where a build's
//! own server is gone.

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_domain::{CustomDomain, Project, RevisionId, RevisionStatus, ServerId, TeamId};
use weft_ports::DomainStore as _;
use weft_testkit::time_that_ran::Limit;

use super::super::session_tests::send;
use super::deliveries::{GATE, OPEN, looking};
use super::relay::{Relay, Trip, new_database, run};
use super::teams;
use crate::http::router;
use crate::state::{AppState, Postgres};

#[path = "database_trips_looks_waits_tests.rs"]
mod waits;

/// How the relay names the statement of a look, by its first words and the last table it reads.
const LOOK: [&str; 2] = ["SELECT (SELECT json_agg(", " FROM storage_connections "];

/// A server of `login`'s, as its agent calls in.
struct Agent<'a> {
    state: &'a AppState<Postgres>,
    app: Router,
    server: String,
    key: String,
}

impl<'a> Agent<'a> {
    fn of(state: &'a AppState<Postgres>, login: &str, i: usize) -> Self {
        let server = format!("srv_{login}_{i}");
        let keys = ServerKeys { auth: state.server_keys.as_ref() };
        let key = format!("Bearer {}", keys.issue(&team(login), &ServerId::parse(&server).unwrap()));
        Self { state, app: router(state.clone()), server, key }
    }

    /// The `ETag` of the table it is sent, once it has called in: what it says of itself is in the table too.
    async fn table(&self) -> String {
        assert_eq!(self.claims().await, json!({}));
        let headers = [(header::AUTHORIZATION, self.key.as_str())];
        let sent = send(&self.app, Method::GET, "/v1/agent/routes", &headers, None).await;
        sent.headers[header::ETAG].to_str().unwrap().to_owned()
    }

    async fn asks(&self, held: Option<(u64, &str)>) -> (StatusCode, Value) {
        let mut hello = json!({"server": self.server, "memory_mb": 4096, "arch": "x86_64"});
        if let Some((seconds, etag)) = held {
            hello["wait_seconds"] = json!(seconds);
            hello["routes"] = json!(etag);
        }
        let headers = [(header::AUTHORIZATION, self.key.as_str())];
        let sent = send(&self.app, Method::POST, "/v1/agent/claim", &headers, Some(hello)).await;
        (sent.status, serde_json::from_slice(&sent.body).unwrap())
    }

    /// What it is answered at once.
    async fn claims(&self) -> Value {
        let (status, answer) = self.asks(None).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        answer
    }

    async fn deploys(&self, project: &Project) {
        self.state.builds().deploy(project, "main", None).await.unwrap();
    }
}

fn team(login: &str) -> TeamId {
    TeamId::parse(&format!("team_{login}")).unwrap()
}

/// `login`'s project whose production is on its first server.
async fn project(state: &AppState<Postgres>, login: &str) -> Project {
    state.projects().get(&team(login), teams::PROJECT).await.unwrap()
}

/// Two teams of `size`, with nothing in the queue.
async fn two_teams(name: &str, size: usize) -> (String, AppState<Postgres>) {
    let database = new_database(name).await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, size).await;
    run(&database, "DELETE FROM jobs").await;
    (database, state)
}

/// `NeverSleepsOnNews`: a claim that subscribed after it looked would sleep through both changes
/// (`HeldClaimMC.must-fail-unordered.cfg`), as nothing tells of them again.
#[tokio::test]
async fn a_change_after_a_claim_looked_and_before_it_waits_wakes_it() {
    for change in ["a deploy", "a domain"] {
        let (database, state) = two_teams("looks_between", 1).await;
        let agent = Agent::of(&state, "octocat", 0);
        let (etag, its) = (agent.table().await, project(&state, "octocat").await);
        run(&database, GATE).await;
        let changes = async {
            looking(&database, 1).await;
            if change == "a deploy" {
                agent.deploys(&its).await;
            } else {
                let domain = CustomDomain::parse("late.example", &[]).unwrap();
                state.custom_domains.add(&its.id, &domain).await.unwrap();
            }
            state.changes.announce(Some(&team("octocat"))).await;
            run(&database, OPEN).await;
        };
        let limit = Limit::of(Duration::from_secs(10));
        let ((status, answer), ()) = tokio::join!(agent.asks(Some((20, &etag))), changes);
        assert_eq!(status, StatusCode::OK, "{change}: {answer}");
        let told = if change == "a deploy" { answer["job"].is_object() } else { answer["changed"] == true };
        assert!(told, "{change}: {answer}");
        assert!(!limit.is_over(), "{change}: only as its hold ran out");
    }
}

/// The statements that `relay` passed on until one of them was a look, and that one.
async fn until_a_look(relay: &Relay) -> Vec<String> {
    let (mut ran, limit) = (Vec::new(), Limit::of(Duration::from_secs(10)));
    while !ran.iter().any(|words: &String| LOOK.iter().all(|part| words.contains(part))) {
        assert!(!limit.is_over(), "no look: {ran:?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
        ran.extend(relay.take().trips.into_iter().filter_map(|trip| match trip {
            Trip::Ran(words) => Some(words),
            _ => None,
        }));
    }
    ran
}

#[tokio::test]
async fn a_claim_woken_by_another_servers_change_looks_again_with_one_statement() {
    let (database, _) = two_teams("looks_woken", 2).await;
    let relay = Relay::to(&database).await;
    let state = teams::plane(&relay.url).await;
    let agent = Agent::of(&state, "octocat", 0);
    let etag = agent.table().await;
    relay.take();
    let wakes = async {
        until_a_look(&relay).await;
        let mut again = Vec::new();
        for _ in 0..3 {
            state.changes.announce(Some(&team("octocat"))).await;
            again.extend(until_a_look(&relay).await);
        }
        again
    };
    let ((status, answer), mut again) = tokio::join!(agent.asks(Some((2, &etag))), wakes);
    assert_eq!((status, answer), (StatusCode::OK, json!({})));
    // Telling the other control planes is the change's own.
    again.retain(|words| !words.contains("pg_notify"));
    assert_eq!(again.len(), 3, "a look each: {again:?}");
}

#[tokio::test]
async fn a_look_that_fails_is_answered_503_and_hands_out_nothing() {
    let (database, state) = two_teams("looks_fail", 1).await;
    let agent = Agent::of(&state, "octocat", 0);
    let etag = agent.table().await;
    agent.deploys(&project(&state, "octocat").await).await;
    // What only the table is made of, and what only the queue is asked.
    for (table, column) in
        [("takedowns", "reason"), ("jobs", "untold_since"), ("storage_connections", "team")]
    {
        run(&database, &format!("ALTER TABLE {table} RENAME COLUMN {column} TO gone")).await;
        let (status, answer) = agent.asks(Some((20, &etag))).await;
        assert_eq!((status, answer.get("job")), (StatusCode::SERVICE_UNAVAILABLE, None), "{table}: {answer}");
        run(&database, &format!("ALTER TABLE {table} RENAME COLUMN gone TO {column}")).await;
    }
    run(&database, "DO $$ BEGIN ASSERT (SELECT attempts FROM jobs) = 0; END $$").await;
    assert!(agent.claims().await["job"].is_object(), "it waited all along");
}

/// How the deployment that `job` builds stands, which is of hubot's.
async fn stands(state: &AppState<Postgres>, job: &Value) -> RevisionStatus {
    let project = project(state, "hubot").await.id;
    let revision = RevisionId::parse(job["work"]["revision"].as_str().unwrap()).unwrap();
    state.deployments().get(&project, &revision).await.unwrap().unwrap().status
}

#[tokio::test]
async fn a_lease_that_ran_out_is_found_by_the_next_claim_of_any_team_or_handed_on_to_its_own() {
    let (database, state) = two_teams("looks_lapsed", 1).await;
    let (ours, theirs) = (Agent::of(&state, "octocat", 0), Agent::of(&state, "hubot", 0));
    theirs.deploys(&project(&state, "hubot").await).await;
    let first = theirs.claims().await["job"].clone();
    assert_eq!(stands(&state, &first).await, RevisionStatus::Building);
    // Their server is gone, with attempts left: the build is no other team's.
    run(&database, "UPDATE jobs SET lease_until = 1").await;
    assert_eq!(ours.claims().await, json!({}));
    assert_eq!(theirs.claims().await["job"]["id"], first["id"], "handed on");
    assert_eq!(stands(&state, &first).await, RevisionStatus::Building);
    // And with none left: whoever asks next ends it.
    run(&database, "UPDATE jobs SET lease_until = 1, attempts = max_attempts").await;
    assert_eq!(ours.claims().await, json!({}));
    assert_eq!(stands(&state, &first).await, RevisionStatus::Failed);
}

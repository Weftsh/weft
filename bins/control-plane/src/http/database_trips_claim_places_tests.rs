//! Agents' claims have their share of the connections and no more (decision 1412, `specs/tla/ClaimPlaces.tla`): with all
//! of it taken a page is answered, and no claim keeps a place while it waits for anything but the database.

use std::collections::BTreeSet;
use std::future::pending;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::{JoinSet, yield_now};
use tokio::time::{sleep, timeout};
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_adapter_postgres::{Shares, in_places};
use weft_domain::{
    AccountKind, BucketPlace, Installation, InstallationAccount, ObjectKey, RepoRef, RepoToken, TeamId,
};
use weft_ports::{
    BillingStore as _, Buckets as _, GitHubApp, GitHubError, InstallationStore, InstalledRepo,
    ObjectStore as _, ProjectStore as _,
};

use super::super::billing::tests::SECRET;
use super::super::session_tests::send;
use super::super::tests::{AGENT_TOKEN, TOKEN};
use super::agents::{SERVER, body};
use super::relay::{Relay, new_database, rows, run};
use super::teams::{key_of, plane_sharing, two_teams};
use crate::buckets::Opener;
use crate::http::router;
use crate::state::{AppState, Postgres};

const WORK: &str = "/v1/agent/claim";
const DELIVERIES: &str = "/v1/agent/deliveries/claim";
/// Longer than anything here takes on a busy machine, and shorter than a lock or a connection is waited for.
const SOON: Duration = Duration::from_secs(8);

/// One place for claims, and one alone.
fn fewest() -> Shares {
    Shares::of(Shares::FEWEST).unwrap()
}

/// `two_teams`, with nothing for a claim to be handed.
async fn idle_teams(database: &str, state: &AppState<Postgres>, size: usize) -> String {
    let jar = two_teams(state, size).await;
    run(database, "DELETE FROM jobs; DELETE FROM background_jobs").await;
    jar
}

/// Two claims, for work and for deliveries, of each of `octocat`'s `servers`.
fn claims_of(state: &AppState<Postgres>, servers: Range<usize>) -> JoinSet<(StatusCode, Value)> {
    let mut claims = JoinSet::new();
    for i in servers {
        let server = format!("srv_octocat_{i}");
        for (path, claim) in
            [(WORK, json!({"server": server})), (DELIVERIES, json!({"server": server, "most": 4}))]
        {
            let (app, key) = (router(state.clone()), key_of(state, &server));
            claims.spawn(async move {
                let sent =
                    send(&app, Method::POST, path, &[(header::AUTHORIZATION, &key)], Some(claim)).await;
                (sent.status, serde_json::from_slice(&sent.body).unwrap())
            });
        }
    }
    claims
}

async fn all_answered(claims: JoinSet<(StatusCode, Value)>) {
    for (status, answer) in timeout(SOON, claims.join_all()).await.expect("a claim was not answered") {
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert!(answer == json!({}) || answer == json!({"deliveries": []}), "{answer}");
    }
}

/// Asks as the first team's operator, or as an agent of its.
async fn ask(app: &Router, path: &str, body: Value) -> Value {
    let token = if path.starts_with("/v1/agent/") { AGENT_TOKEN } else { TOKEN };
    let bearer = format!("Bearer {token}");
    let sent = send(app, Method::POST, path, &[(header::AUTHORIZATION, bearer.as_str())], Some(body)).await;
    assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
    serde_json::from_slice(&sent.body).unwrap()
}

/// Until `count`, of the database at `url`, is `number`.
async fn until(url: &str, count: &str, number: usize) {
    let counted = async {
        while rows(url, count).await != [[number.to_string()]] {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(SOON, counted).await.unwrap_or_else(|_| panic!("not {number}: {count}"));
}

/// Until 27 December 2026 the claims had every connection, and the page waited until one of them was done.
#[tokio::test]
async fn a_page_is_answered_while_claims_have_all_of_their_share() {
    let database = new_database("claims_full").await;
    let state = plane_sharing(&database, Shares::default()).await;
    let jar = idle_teams(&database, &state, 10).await;
    // Whoever calls in is written down, which waits for this; what a page reads does not.
    let url = database.clone();
    let holds = tokio::spawn(async move {
        run(&url, "BEGIN; LOCK TABLE servers IN SHARE MODE; SELECT pg_sleep(4)").await;
    });
    let locks = |granted| {
        format!("SELECT count(*) FROM pg_locks WHERE relation = 'servers'::regclass AND granted = {granted}")
    };
    until(&database, &locks(true), 1).await;
    let claims = claims_of(&state, 0..10);
    until(&database, &locks(false), Shares::default().claims() as usize).await;
    let app = router(state.clone());
    for path in ["/v1/servers", "/v1/projects"] {
        let sent = send(&app, Method::GET, path, &[(header::COOKIE, &jar)], None).await;
        assert_eq!(sent.status, StatusCode::OK, "{path}");
    }
    assert!(!holds.is_finished(), "the claims went on before the pages were answered: nothing was shown");
    assert_eq!((claims.len(), state.database.claim_places.free.available_permits()), (20, 0));
    holds.await.unwrap();
    all_answered(claims).await;
}

/// Each connection counts until its last ping is answered.
#[tokio::test]
async fn claims_have_no_more_connections_at_once_than_their_share() {
    let database = new_database("claims_most").await;
    let before = plane_sharing(&database, Shares::default()).await;
    let jar = idle_teams(&database, &before, 10).await;
    let relay = Relay::slow(&database, Duration::from_millis(10)).await;
    let state = plane_sharing(&relay.url, Shares::default()).await;
    all_answered(claims_of(&state, 0..10)).await;
    assert_eq!(relay.most_out(), Shares::default().claims() as usize);
    let sent = send(&router(state), Method::GET, "/v1/servers", &[(header::COOKIE, &jar)], None).await;
    assert_eq!(sent.status, StatusCode::OK);
}

/// Both claims of one server wait for a change, with the one place there is free for another's.
#[tokio::test]
async fn claims_that_are_held_keep_no_place() {
    let database = new_database("claims_held").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 2).await;
    let (app, key) = (router(state.clone()), key_of(&state, SERVER));
    let as_agent = [(header::AUTHORIZATION, key.as_str())];
    // What a server says of itself is in its table: the one it has is read once it has said it.
    let first = body(&state, "", WORK, "another").await;
    assert_eq!(send(&app, Method::POST, WORK, &as_agent, first).await.status, StatusCode::OK);
    let table = send(&app, Method::GET, "/v1/agent/routes", &as_agent, None).await;
    let routes = table.headers[header::ETAG].to_str().unwrap();
    let [mut work, mut deliveries] =
        [body(&state, "", WORK, routes).await.unwrap(), body(&state, "", DELIVERIES, routes).await.unwrap()];
    for claim in [&mut work, &mut deliveries] {
        claim["wait_seconds"] = json!(20);
    }
    let held = async {
        tokio::join!(
            send(&app, Method::POST, WORK, &as_agent, Some(work)),
            send(&app, Method::POST, DELIVERIES, &as_agent, Some(deliveries))
        )
    };
    let others = async {
        // Each subscribes with the place it looks in, so both are done with it before another has it.
        let team = TeamId::parse("team_octocat").unwrap();
        let both = async {
            while state.changes.held(&team) < 2 {
                yield_now().await;
            }
        };
        timeout(SOON, both).await.expect("both claims subscribe");
        all_answered(claims_of(&state, 1..2)).await;
    };
    tokio::select! {
        (work, deliveries) = held => panic!("not held: {:?} {:?}", work.body, deliveries.body),
        () = others => {}
    }
}

/// A GitHub that says it was asked for a token, and never answers.
#[derive(Default, Clone)]
struct Silent(Arc<Notify>);

impl GitHubApp for Silent {
    fn install_url(&self) -> String {
        String::new()
    }
    async fn account(&self, _: u64) -> Result<InstallationAccount, GitHubError> {
        pending().await
    }
    async fn repositories(&self, _: u64) -> Result<Vec<InstalledRepo>, GitHubError> {
        pending().await
    }
    async fn repo_token(&self, _: u64, _: &RepoRef) -> Result<RepoToken, GitHubError> {
        self.0.notify_one();
        pending().await
    }
    async fn comment_token(&self, _: u64, _: &RepoRef) -> Result<RepoToken, GitHubError> {
        pending().await
    }
    async fn events(&self) -> Result<BTreeSet<String>, GitHubError> {
        pending().await
    }
}

#[tokio::test]
async fn a_build_whose_token_github_does_not_give_keeps_no_other_servers_claim_waiting() {
    let database = new_database("claims_github").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 1).await;
    let installation = Installation {
        id: 1,
        account: "acme".into(),
        kind: AccountKind::Organization,
        team: TeamId::first(),
    };
    state.servers.link(&installation).await.unwrap();
    // Asked for the repository's default branch as the project is made, it would not answer either.
    let app = router(state.clone());
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    ask(&app, "/v1/projects/shop/deployments", json!({})).await;
    let (github, installations) = (Silent::default(), (*state.servers).clone());
    let state = state.with_github_app(github.clone(), installations);
    let app = router(state.clone());
    let build =
        tokio::spawn(async move { ask(&app, WORK, json!({"server": "srv_1", "memory_mb": 65536})).await });
    timeout(SOON, github.0.notified()).await.expect("GitHub was not asked for a token");
    all_answered(claims_of(&state, 0..1)).await;
    assert!(!build.is_finished());
    build.abort();
}

/// A claim that finds a deploy ended has the folder it came from removed.
#[tokio::test]
async fn a_bucket_that_does_not_answer_is_waited_for_without_a_place() {
    let state = plane_sharing(&new_database("claims_bucket").await, fewest()).await;
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", silent.local_addr().unwrap());
    let at = BucketPlace::parse(&at, "eu", "builds", None).unwrap();
    let bucket = Opener::s3(true).open(&TeamId::first(), &at, "key", "secret").unwrap();
    let (key, places) = (ObjectKey::parse("uploads/one").unwrap(), &state.database.claim_places);
    let removes = in_places(&places.places, async {
        state.projects.list(&TeamId::first()).await.unwrap();
        assert_eq!(places.free.available_permits(), 0);
        bucket.delete(&key).await
    });
    let looks = async {
        let asked = silent.accept().await.unwrap();
        drop(places.free.acquire().await.unwrap());
        drop(asked);
    };
    tokio::select! {
        removed = removes => panic!("nobody answered, and it is {removed:?}"),
        looked = timeout(SOON, looks) => looked.expect("the claim has its place still"),
    }
}

/// The team's lock is held as by a checkout that waits for Stripe.
#[tokio::test]
async fn a_claim_that_waits_for_its_teams_lock_keeps_no_other_servers_waiting() {
    let database = new_database("claims_lock").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 1).await;
    let state = state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    let app = router(state.clone());
    let hello = json!({"server": "srv_1", "memory_mb": 65536});
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    // Both are taken while nothing is live, and with no plan one app may be: the second is held back in the team's lock.
    ask(&app, "/v1/projects/shop/deployments", json!({})).await;
    ask(&app, "/v1/projects/shop/deployments", json!({"branch": "feature"})).await;
    let given = ask(&app, WORK, hello.clone()).await;
    let report = format!("/v1/agent/jobs/{}/report", given["job"]["id"].as_str().unwrap());
    ask(&app, &report, json!({"server": "srv_1", "succeeded": true})).await;

    // Another control plane has it.
    let other = plane_sharing(&database, fewest()).await;
    let lock = other.billing.lock_billing(&TeamId::first()).await.unwrap();
    let held_back = tokio::spawn(async move { ask(&app, WORK, hello).await });
    until(&database, "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted", 1).await;
    all_answered(claims_of(&state, 0..1)).await;
    assert!(!held_back.is_finished());
    other.billing.unlock_billing(lock).await;
    assert_eq!(timeout(SOON, held_back).await.unwrap().unwrap(), json!({}));
}

#[tokio::test]
async fn a_control_plane_that_stops_answers_the_claims_that_wait_for_a_place() {
    let database = new_database("claims_stop").await;
    let state = plane_sharing(&database, fewest()).await;
    idle_teams(&database, &state, 3).await;
    let places = state.database.claim_places.free.clone();
    let taken = places.acquire().await.unwrap();
    let mut claims = claims_of(&state, 0..3);
    // Each has asked for its place once it was polled.
    sleep(Duration::from_millis(200)).await;
    yield_now().await;
    assert!(claims.try_join_next().is_none(), "a claim was answered without a place");
    state.answer_claims();
    all_answered(claims).await;
    drop(taken);
}

//! A deploy on a control plane that was just started, and what its server then says and asks: once the idle connections
//! have been prepared for them (`AT_REST` in `crates/adapters/postgres/src/prepared_at_rest.rs`), each makes its number,
//! and none to prepare a statement.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, Method, StatusCode, header};
use serde_json::{Value, json};
use tokio::time::sleep;
use weft_adapter_fakes::{FakeBuckets, FakeGitHubApp, FakeStripe, PLAN_PRICE};
use weft_adapter_postgres::{PgChangeFeed, PgStores, Shares};
use weft_adapter_system::RandomIds;
use weft_domain::{GitHubLogin, TeamId};
use weft_ports::{ChangeFeed, ChangeFeedError, Heard, Listening};
use weft_testkit::time_that_ran::Limit;

use super::super::super::billing::tests::SECRET;
use super::super::relay::{Counted, Relay, Trip, new_database, run};
use super::super::{teams, verdict_in};
use super::{CLAIM, DEPLOY, HANDED, RENEW, REPORT, SERVER, WRITES, World, agents, goes_live};
use crate::changes::Changes;
use crate::database_settings;
use crate::http::router;
use crate::http::session_tests::send;
use crate::secret_keys::SecretKeys;
use crate::state::{AppState, Postgres};

/// The most trips the step makes on a connection before a caller can have it, the ping it gives it back with among them.
const MOST_IN_A_ROW: usize = 10;

/// The most connections the step has at once: half of the five of `shares`, rounded up, so that a caller finds another.
const MOST_AT_ONCE: usize = 3;

/// What tells the other control planes of a change.
pub(super) const ANNOUNCED: &str = "SELECT pg_notify($1, $2)";

/// What is prepared last on each connection.
const LAST: &str = "DELETE FROM app_states WHERE server = $1";

/// The fewest connections, all of them there from the start: none is opened meanwhile that would still have to be
/// prepared as a deploy is counted.
fn shares() -> Shares {
    Shares::of(Shares::FEWEST).unwrap().all_kept()
}

/// Stores through `relay`, their address with `more` said, once every connection was prepared.
async fn rested(relay: &Relay, more: &str) -> PgStores {
    let stores = PgStores::connect_sharing(&format!("{}{more}", relay.url), shares()).await.unwrap();
    let stores = stores.prepares_at_rest();
    all_prepared(relay, shares().kept()).await;
    stores
}

/// Waits until `kept` connections were prepared since `relay` was last asked, with nobody asking.
async fn all_prepared(relay: &Relay, kept: u32) {
    let prepared = async {
        let mut have = 0;
        while have < kept as usize {
            sleep(Duration::from_millis(5)).await;
            let last = |trip: &&Trip| matches!(trip, Trip::Prepared(words) if words == LAST);
            have += relay.take().trips.iter().filter(last).count();
        }
    };
    Limit::of(Duration::from_secs(30))
        .wait_for(prepared)
        .await
        .expect("a connection waits for its calls to prepare their statements");
    relay.all_given_back(kept).await;
    relay.take();
}

/// What the hosted control plane runs on a claim beside what `WRITES` counts, which is made by one that has neither a
/// secret key nor Weft's GitHub App: which key the server called with, the key its app is given, and where a token for
/// its repository comes from.
const KEYED_WITH_AN_APP: [&str; 4] = [
    "UPDATE servers SET keyed = $2 WHERE id = $1",
    "SELECT app_key FROM revisions WHERE id = $2 AND project = $1",
    "UPDATE revisions SET app_key = $3 WHERE id = $2 AND project = $1",
    "SELECT id, account, kind, team FROM github_installations WHERE team = $1 ORDER BY id",
];

/// As the program is set up that people use: with a secret key and Weft's GitHub App too. Without them it runs fewer
/// statements, and one that is missing in `AT_REST` is not found.
fn hosted(stores: &PgStores) -> AppState<Postgres> {
    let buckets = FakeBuckets::default();
    buckets.make("builds", "key", "secret");
    let keys = SecretKeys::from_env(Some(&"1".repeat(64)), |_| None).unwrap().unwrap();
    let plane = teams::as_hosted(teams::plane_of(stores, RandomIds));
    // What `World` wrote is sealed with it.
    let sealer = Arc::clone(&plane.sealer);
    let mut plane = plane
        .with_buckets(Arc::new(buckets))
        .with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE)
        .with_secret_keys(keys)
        .with_github_app(FakeGitHubApp::default(), stores.clone());
    plane.sealer = sealer;
    plane
}

/// The change feed, but for the connection that listens for as long as the program runs: the relay waits until every one
/// is given back, so this one goes past it.
pub(super) struct Feed {
    pub(super) tells: PgChangeFeed,
    pub(super) listens: PgChangeFeed,
}

impl ChangeFeed for Feed {
    async fn announce(&self, team: Option<&TeamId>) -> Result<(), ChangeFeedError> {
        self.tells.announce(team).await
    }

    async fn listen(&self, deliver: Arc<dyn Fn(Heard) + Send + Sync>) -> Result<Listening, ChangeFeedError> {
        self.listens.listen(deliver).await
    }
}

/// What a deploy costs `app`, made with `headers`, with the other control planes told of it through its `changes`: they are
/// told beside the answer.
async fn deploy(app: &Router, changes: &Changes, relay: &Relay, headers: &[(HeaderName, &str)]) -> Counted {
    let path = format!("/v1/projects/{}/deployments", teams::PROJECT);
    let sent = send(app, Method::POST, &path, headers, Some(json!({"branch": "main"}))).await;
    assert_eq!(sent.status, StatusCode::ACCEPTED, "{}", String::from_utf8_lossy(&sent.body));
    changes.all_told().await;
    relay.all_given_back(shares().kept()).await;
    relay.take()
}

#[tokio::test]
async fn the_program_has_its_idle_connections_prepared_with_nobody_asking() {
    let relay = Relay::to(&new_database("rested").await).await;
    let _stores = database_settings::connect(&relay.url, |_| None).await.unwrap();
    all_prepared(&relay, Shares::default().kept()).await;
}

#[tokio::test]
async fn the_first_deploy_after_a_start_makes_its_number_and_prepares_nothing() {
    let world = World::of(1).await;
    let relay = Relay::to(&world.database).await;
    let stores = rested(&relay, "").await;
    assert_eq!(relay.most_out(), MOST_AT_ONCE, "the most connections that were prepared at once");
    assert!(relay.longest() <= MOST_IN_A_ROW, "{} trips in a row", relay.longest());

    let state = hosted(&stores);
    let (changes, app) = (state.changes.clone(), router(state));
    let headers = [(header::COOKIE, world.keys[0].as_str()), (header::ORIGIN, teams::HERE)];
    let made = deploy(&app, &changes, &relay, &headers).await;
    let (_, _, number, _) = *WRITES.iter().find(|row| row.0 == DEPLOY).unwrap();
    let counted = ("trips to the database", made.trips.len(), number);
    let wrong = verdict_in("WRITES", &format!("{DEPLOY}, the first after a start,"), counted, &made);
    assert!(wrong.is_none(), "{}", wrong.unwrap_or_default());
    assert!(!made.prepares(), "{made:?}");
}

/// As `weft deploy` sends it to the hosted control plane, which tells the others.
#[tokio::test]
async fn the_first_deploy_with_a_token_prepares_nothing_either() {
    let world = World::of(1).await;
    let (team, person) = (TeamId::parse("team_octocat").unwrap(), GitHubLogin::parse("octocat").unwrap());
    let person = weft_testkit::github_account(&person);
    let token = world.state.accounts().issue_token(&team, &person).await.unwrap().token;
    let token = format!("Bearer {token}");
    let relay = Relay::to(&world.database).await;
    let stores = rested(&relay, "").await;

    let feed = Feed { tells: stores.change_feed(), listens: world.state.projects.change_feed() };
    let changes = Changes::shared(feed).await.unwrap();
    let app = router(hosted(&stores).with_changes(changes.clone()));
    let headers = [(header::AUTHORIZATION, token.as_str())];
    let first = deploy(&app, &changes, &relay, &headers).await;
    assert!(!first.prepares(), "{first:?}");
    assert!(first.trips.contains(&Trip::Ran(ANNOUNCED.to_owned())), "{first:?}");
    let mut later = first.clone();
    for _ in 0..5 {
        later = deploy(&app, &changes, &relay, &headers).await;
    }
    assert_eq!(first.trips.len(), later.trips.len(), "{first:?}, and later {later:?}");
}

/// The first lines of a build, its report as it goes live, and the routing table its server is then given.
#[tokio::test]
async fn the_first_build_after_a_start_is_logged_reported_and_routed_with_nothing_prepared() {
    let mut world = World::of(1).await;
    // Builds that no server takes wait since `two_teams`.
    run(&world.database, "DELETE FROM jobs").await;
    let (new, job) = world.builds().await;
    let line = json!({"project": world.project.as_str(), "revision": new, "process": "build",
        "at": teams::NOW, "text": "Cloning"});
    let (_, (_, report), number, _) = *WRITES.iter().find(|row| row.0 == REPORT).unwrap();
    let calls = [
        (Method::POST, "/v1/agent/logs", Some(json!({"server": SERVER, "lines": [line]}))),
        (Method::POST, &*report.replace("{id}", &job), Some(goes_live())),
        (Method::GET, "/v1/agent/routes", None),
    ];
    let relay = Relay::to(&world.database).await;
    let stores = rested(&relay, "").await;
    let state = hosted(&stores);
    let key = teams::key_of(&state, SERVER);
    let (app, headers) = (router(state), [(header::AUTHORIZATION, key.as_str())]);
    let mut made = Vec::new();
    for (method, path, body) in calls {
        let sent = send(&app, method, path, &headers, body).await;
        assert_eq!(sent.status, StatusCode::OK, "{path}: {}", String::from_utf8_lossy(&sent.body));
        relay.all_given_back(shares().kept()).await;
        made.push(relay.take());
        assert!(!made.last().unwrap().prepares(), "{path}: {made:?}");
    }
    world.serves(&new, REPORT).await;
    let goes =
        |trip: &&Trip| matches!(trip, Trip::Ran(words) if words.starts_with("DELETE FROM build_log_lines"));
    let gone = made[0].trips.iter().filter(goes).count();
    assert_eq!(gone, 2, "not kept as the first lines of a build, which have the oldest builds go: {made:?}");
    let counted = ("trips to the database", made[1].trips.len(), number);
    let wrong = verdict_in("WRITES", &format!("{REPORT}, the first after a start,"), counted, &made[1]);
    assert!(wrong.is_none(), "{}", wrong.unwrap_or_default());
}

/// A build that waits is handed to its server, which then renews its lease.
#[tokio::test]
async fn the_first_claim_after_a_start_is_handed_a_build_and_renews_it_with_nothing_prepared() {
    let mut world = World::of(1).await;
    // Builds that no server takes wait since `two_teams`.
    run(&world.database, "DELETE FROM jobs").await;
    // The server's first claim of all has the release that goes out written down.
    world.deploys().await;
    let deployed = world.ask(DEPLOY, "", Some(json!({"branch": "main"}))).await;
    let hello = agents::body(&world.state, HANDED, CLAIM.1, "").await;
    let relay = Relay::to(&world.database).await;
    let stores = rested(&relay, "").await;
    let state = hosted(&stores);
    let key = teams::key_of(&state, SERVER);
    let (app, headers) = (router(state), [(header::AUTHORIZATION, key.as_str())]);
    let mut job = String::new();
    for call in [HANDED, RENEW] {
        let (_, (_, path), number, _) = *WRITES.iter().find(|row| row.0 == call).unwrap();
        let sent = send(&app, Method::POST, &path.replace("{id}", &job), &headers, hello.clone()).await;
        assert_eq!(sent.status, StatusCode::OK, "{call}: {}", String::from_utf8_lossy(&sent.body));
        relay.all_given_back(shares().kept()).await;
        let mut made = relay.take();
        let said: Value = serde_json::from_slice(&sent.body).unwrap();
        if call == HANDED {
            assert_eq!(said["job"]["work"]["revision"], deployed["id"], "{said}");
            said["job"]["id"].as_str().unwrap().clone_into(&mut job);
        } else {
            assert_eq!(said, json!({"renewed": true}));
        }
        assert!(!made.prepares(), "{call}: {made:?}");
        let beside = KEYED_WITH_AN_APP.map(|sql| Trip::Ran(sql.to_owned()));
        if call == HANDED {
            assert!(beside.iter().all(|trip| made.trips.contains(trip)), "{made:?}");
        }
        made.trips.retain(|trip| !beside.contains(trip));
        let counted = ("trips to the database", made.trips.len(), number);
        let wrong = verdict_in("WRITES", &format!("{call}, the first after a start,"), counted, &made);
        assert!(wrong.is_none(), "{}", wrong.unwrap_or_default());
    }
}

/// What its apps do, which the server says beside a build once a minute or when it changed: the build is not over before
/// that is answered, and a build that waits is claimed after it.
#[tokio::test]
async fn the_first_word_on_the_apps_after_a_start_prepares_nothing() {
    let world = World::of(1).await;
    let path = weft_contracts::APPS_ROUTE.1;
    let body = agents::body(&world.state, "the apps' states", path, "").await;
    let relay = Relay::to(&world.database).await;
    let stores = rested(&relay, "").await;
    let state = hosted(&stores);
    let key = teams::key_of(&state, SERVER);
    let headers = [(header::AUTHORIZATION, key.as_str())];
    let sent = send(&router(state), Method::POST, path, &headers, body).await;
    assert_eq!(sent.status, StatusCode::OK, "{}", String::from_utf8_lossy(&sent.body));
    let said: Value = serde_json::from_slice(&sent.body).unwrap();
    assert_eq!(said, json!({"kept": 1}));
    relay.all_given_back(shares().kept()).await;
    let made = relay.take();
    assert!(!made.prepares(), "{made:?}");
}

/// Each statement then takes one trip more: the connection forgets another for it.
#[tokio::test]
async fn a_connection_that_is_full_is_kept_from_callers_no_longer() {
    let world = World::of(1).await;
    let relay = Relay::to(&world.database).await;
    // Room for what is prepared and nothing else.
    let stores = rested(&relay, "&statement-cache-capacity=73").await;
    let app = router(hosted(&stores));
    let headers = [(header::COOKIE, world.keys[0].as_str())];
    let calls = ["clouds", "edge", "storage", "members", "tokens"].map(str::to_owned);
    let of_a_project =
        ["env", "domains", "jobs", "uptime"].map(|call| format!("projects/{}/{call}", teams::PROJECT));
    let calls = [&calls[..], &of_a_project[..]].concat();
    // Another is left out each time, or a connection would be handed out for the same few again and again.
    for left_out in 0..calls.len() {
        for call in calls.iter().enumerate().filter(|(at, _)| *at != left_out).map(|(_, call)| call) {
            let sent = send(&app, Method::GET, &format!("/v1/{call}"), &headers, None).await;
            assert_eq!(sent.status, StatusCode::OK, "{call}: {}", String::from_utf8_lossy(&sent.body));
        }
    }
    // Its turns are over once the last statement, which it forgot, is there again.
    all_prepared(&relay, 1).await;
    assert!(relay.longest() <= MOST_IN_A_ROW, "{} trips in a row", relay.longest());
}

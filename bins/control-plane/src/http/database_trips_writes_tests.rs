//! What each call that writes costs the database, held to its numbers as the calls that read are (`CALLS`,
//! `AGENT_CALLS`): a deploy, a promote and a rollback, what a server asks and says about a job, and what an app does
//! with its own key. Its statements run one after another, so each one more is a trip that a person or a build waits
//! for. An operation that writes has a row here, or a reason to need none.

#[path = "database_trips_writes_fresh_tests.rs"]
mod fresh;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderName, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeBuckets, FakeStripe, MemoryStore, PLAN_PRICE};
use weft_adapter_postgres::Shares;
use weft_application::AppKeys;
use weft_contracts::{IDEMPOTENCY_KEY_HEADER, Method, OPERATIONS, Operation};
use weft_domain::{
    AppKey, BlobPath, BuildEnd, EnvTarget, PlanStanding, ProjectId, RevisionId, TeamBilling, TeamId,
};
use weft_ports::ObjectStore as _;

use super::super::billing::tests::SECRET;
use super::super::session_tests::send;
use super::agents::{self, CLAIM, Route, SERVER};
use super::relay::{Counted, Relay, Trip, new_database, run};
use super::{teams, verdict_in};
use crate::http::router;
use crate::state::{AppState, Postgres};

/// A call by what it is, its route, and the statements it makes for a small team and for a large one.
type Write = (&'static str, Route, usize, usize);

const DEPLOY: &str = "a deploy of the production branch";
const PROMOTE: &str = "a promote of an earlier production deployment";
const KEYED: &str = "what an Idempotency-Key adds to that promote";
const PROMOTE_PREVIEW: &str = "a promote of a preview";
const ROLLBACK: &str = "a rollback";
const HANDED: &str = "a claim that is handed a build";
const RENEW: &str = "a job's lease renewed";
const REPORT: &str = "a report of a build that goes live";
const ENQUEUE: &str = "a background job queued by its app";
const UPLOAD: &str = "a blob's upload signed for its app";
const REMOVE: &str = "a blob removed by its app";

/// Each write that has numbers, with what it costs for a team of 1 server and 1 project, and of 50 and 50, where the
/// control plane bills and the team's plan is on. The line above each row keeps two changes to neighbours apart for git.
pub(super) const WRITES: &[Write] = &[
    // `weft deploy`, the dashboard's button, or CI.
    (DEPLOY, (Method::Post, "/v1/projects/{name}/deployments"), 19, 19),
    // Production moves to a build that is there.
    (PROMOTE, (Method::Post, "/v1/projects/{name}/deployments/{id}/promote"), 5, 5),
    // Beside the promote's own: the key taken, and the answer kept under it.
    (KEYED, (Method::Post, "/v1/projects/{name}/deployments/{id}/promote"), 3, 3),
    // Its commit is built again as production's (decision 0248), so this queues a build.
    (PROMOTE_PREVIEW, (Method::Post, "/v1/projects/{name}/deployments/{id}/promote"), 16, 16),
    // Production moves back to what it served before.
    (ROLLBACK, (Method::Post, "/v1/projects/{name}/rollback"), 5, 5),
    // The build waits already as the server asks: a claim that finds none is in `AGENT_CALLS`.
    (HANDED, CLAIM, 52, 55),
    // Each third of a lease, for as long as the job runs.
    (RENEW, (Method::Post, "/v1/agent/jobs/{id}/renew"), 6, 6),
    // Once a build, as it ends: production serves it from here on.
    (REPORT, (Method::Post, "/v1/agent/jobs/{id}/report"), 27, 27),
    // An app's own code makes this and the next two, as often as it likes, while its visitor waits.
    (ENQUEUE, (Method::Post, "/v1/projects/{name}/jobs"), 9, 9),
    // The file itself goes straight to the bucket.
    (UPLOAD, (Method::Post, "/v1/projects/{name}/blobs"), 4, 4),
    // The bucket is asked too, which is no trip to the database.
    (REMOVE, (Method::Delete, "/v1/projects/{name}/blobs"), 4, 4),
];

/// The operations that write and need no number, by why.
const NEED_NONE: &[(&str, &[&str])] = &[
    (
        "a setting, changed now and then",
        &[
            "access.allow",
            "access.deny",
            "access.private",
            "access.protect_production",
            "alerts.add",
            "alerts.remove",
            "alerts.settings.update",
            "app_key.rotate",
            "clouds.limit",
            "clouds.scaling",
            "clouds.size",
            "domains.add",
            "domains.remove",
            "edge.disable",
            "edge.enable",
            "env.copy_from",
            "env.set",
            "env.unset",
            "firewall.allow",
            "firewall.block",
            "firewall.cloudflare",
            "firewall.limit",
            "firewall.remove",
            "members.add",
            "members.remove",
            "networks.add",
            "networks.create",
            "networks.delete",
            "networks.previews_reach_production",
            "networks.remove",
            "projects.update",
            "servers.label",
            "servers.weft_logs",
            "webhooks.create",
            "webhooks.delete",
            "webhooks.rotate",
            "webhooks.update",
        ],
    ),
    (
        "made once a project, a server, a bucket or a cloud account, as it comes or goes",
        &[
            "clouds.connect",
            "clouds.disconnect",
            "clouds.sizes_for_token",
            "import.vercel",
            "projects.create",
            "projects.delete",
            "servers.connect",
            "servers.create",
            "servers.destroy",
            "servers.install",
            "servers.remove",
            "storage.connect",
            "storage.disconnect",
        ],
    ),
    (
        "asked for now and then, one at a time",
        &[
            "billing.checkout",
            "billing.portal",
            "bypass.create",
            "bypass.revoke",
            "env.export",
            "previews.remove",
            "referrals.copied",
            "runs.create",
            "servers.drain",
            "servers.revoke_key",
            "servers.rotate_key",
            "servers.undrain",
            "share.create",
            "share_links.revoke",
            "tokens.create",
            "tokens.revoke",
            "webhooks.test",
        ],
    ),
    ("made once a deploy of a folder, whose upload takes far longer", &["uploads.create"]),
    (
        "the marketplace provisions nothing yet",
        &[
            "marketplace.backup",
            "marketplace.backup_config",
            "marketplace.delete",
            "marketplace.link",
            "marketplace.provision",
            "marketplace.restore",
            "marketplace.unlink",
        ],
    ),
    (
        "the operator's own, for an emergency",
        &["abuse.dismiss", "abuse.restore", "abuse.takedown", "agents.halt"],
    ),
];

/// How many rounds of every call are made, the last of which is held to the numbers: what only a control plane's first
/// calls read is read by then.
const ROUNDS: usize = 3;

#[tokio::test]
async fn each_call_that_writes_makes_its_number_of_trips_for_a_team_of_one() {
    hold(1, |(_, _, one, _)| one).await;
}

#[tokio::test]
async fn each_call_that_writes_makes_its_number_of_trips_for_a_team_of_fifty() {
    hold(50, |(_, _, _, fifty)| fifty).await;
}

/// Counts every call for a team of `size`, and says all that is wrong at once.
async fn hold(size: usize, number: fn(Write) -> usize) {
    let mut world = World::of(size).await;
    let preview = world.preview().await;
    for round in 0..ROUNDS {
        world.round(round, preview.as_str()).await;
    }
    let mut wrong = String::new();
    println!("a team of {size}: statements of each call that writes");
    for row in WRITES {
        let (call, number) = (row.0, number(*row));
        let made = world.made.get(call).unwrap_or_else(|| panic!("{call} was never made"));
        println!("{call:>46} {:>3}", made.trips.len());
        let counted = ("trips to the database", made.trips.len(), number);
        wrong.extend(verdict_in("WRITES", &format!("{call}, of a team of {size},"), counted, made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// One control plane set up as the hosted one, with all it does going through one relay: another on the same database
/// would give out the same ids again.
struct World {
    state: AppState<Postgres>,
    app: Router,
    relay: Relay,
    /// The database past the relay.
    database: String,
    kept: u32,
    /// The team's own.
    bucket: Arc<MemoryStore>,
    project: ProjectId,
    /// A member's session, a server's key and an app's.
    keys: [String; 3],
    /// What each call cost as it was last made.
    made: BTreeMap<&'static str, Counted>,
    /// The `Idempotency-Key` that calls are made with, if any.
    key: Option<String>,
}

impl World {
    async fn of(size: usize) -> Self {
        let database = new_database(&format!("writes_{size}")).await;
        let relay = Relay::to(&database).await;
        let shares = Shares::default().all_kept();
        let buckets = FakeBuckets::default();
        let bucket = buckets.make("builds", "key", "secret");
        let state = teams::hosted(&relay.url, shares).await.with_buckets(Arc::new(buckets));
        let jar = teams::two_teams(&state, size).await;
        let team = TeamId::parse("team_octocat").unwrap();
        let plan = TeamBilling { standing: PlanStanding::Active, ..TeamBilling::new(team.clone()) };
        weft_testkit::billing_store::save(&*state.billing, &plan).await;
        let state = state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
        let project = state.projects().get(&team, teams::PROJECT).await.unwrap();
        let environment = EnvTarget::Production;
        let app_key = AppKey { team, project: project.name, environment, generation: 0 };
        let app_key = AppKeys { auth: state.app_keys.as_ref() }.issue(&app_key);
        Self {
            app: router(state.clone()),
            project: project.id,
            keys: [jar, teams::key_of(&state, SERVER), format!("Bearer {app_key}")],
            kept: shares.kept(),
            bucket,
            made: BTreeMap::new(),
            key: None,
            state,
            relay,
            database,
        }
    }

    /// A preview of `teams::PROJECT` that stands ready, with the commit a promote builds again.
    async fn preview(&self) -> RevisionId {
        let project = self.state.projects().by_id(&self.project).await.unwrap().unwrap();
        let commit = Some("b".repeat(40));
        let (preview, _) = self.state.builds().deploy(&project, "feature/ready", commit).await.unwrap();
        let deployments = self.state.deployments();
        deployments.finish(&self.project, &preview.id, BuildEnd::Ready, vec![], None, None).await.unwrap();
        preview.id
    }

    /// Every call once, each held to have done its work: one that was refused it costs less.
    async fn round(&mut self, round: usize, preview: &str) {
        // Builds that no server takes wait since `two_teams`, and the last round's promoted preview.
        run(&self.database, "DELETE FROM jobs").await;
        let before = self.state.deployments().list(&self.project).await.unwrap().production.unwrap();
        let new = self.deploys().await;
        self.moves(round, before.as_str(), &new).await;
        let promoted = self.ask(PROMOTE_PREVIEW, preview, None).await;
        let of = (&promoted["promoted_from"], &promoted["status"]);
        assert_eq!(of, (&json!(preview), &json!("building")), "{promoted}");
        self.calls_of_its_app().await;
    }

    /// A deploy, until it is live: which it is.
    async fn deploys(&mut self) -> String {
        let deployed = self.ask(DEPLOY, "", Some(json!({"branch": "main"}))).await;
        let new = deployed["id"].as_str().unwrap();
        let hello = agents::body(&self.state, HANDED, CLAIM.1, "").await;
        let given = self.ask(HANDED, "", hello.clone()).await;
        assert_eq!(given["job"]["work"]["revision"], new, "{given}");
        let job = given["job"]["id"].as_str().unwrap();
        assert_eq!(self.ask(RENEW, job, hello).await, json!({"renewed": true}));
        let report = json!({"server": SERVER, "succeeded": true, "commit": "a".repeat(40),
            "commit_message": "Sell shoes", "running": {"site": {"kind": "server", "command": "npm start"}}});
        self.ask(REPORT, job, Some(report)).await;
        self.serves(new, REPORT).await;
        new.to_owned()
    }

    /// Production, which serves `new`, moved to `before` and back, and there again with a key.
    async fn moves(&mut self, round: usize, before: &str, new: &str) {
        self.ask(PROMOTE, before, None).await;
        self.serves(before, PROMOTE).await;
        self.ask(ROLLBACK, "", None).await;
        self.serves(new, ROLLBACK).await;
        self.key = Some(format!("round-{round}"));
        self.ask(KEYED, before, None).await;
        self.key = None;
        self.serves(before, KEYED).await;
        let keyed = beside(&self.made[PROMOTE], &self.made[KEYED]);
        self.made.insert(KEYED, keyed);
    }

    async fn calls_of_its_app(&mut self) {
        let queued = self.ask(ENQUEUE, "", Some(json!({"path": "/work"}))).await;
        assert!(queued["id"].is_string(), "{queued}");
        let signed = self.ask(UPLOAD, "", Some(json!({"path": "shoes.png"}))).await;
        assert!(signed["url"].is_string(), "{signed}");
        let blob = BlobPath::parse("shoes.png").unwrap().key(&self.project);
        self.bucket.put(&blob, b"png".to_vec()).await.unwrap();
        self.ask(REMOVE, "", None).await;
        assert_eq!(self.bucket.get(&blob).await.unwrap(), None, "the blob is still there");
    }

    /// Holds production of `teams::PROJECT` to serve `id` after `call`.
    async fn serves(&self, id: &str, call: &str) {
        let production = self.state.deployments().list(&self.project).await.unwrap().production;
        assert_eq!(production.unwrap().as_str(), id, "after {call}");
    }

    /// The answer to `call`, about `teams::PROJECT` and `id`, whose cost is kept: but for the statements a connection
    /// prepares as it first runs them, since which one has seen which is chance.
    async fn ask(&mut self, call: &'static str, id: &str, body: Option<Value>) -> Value {
        let (_, (method, path), ..) = WRITES.iter().find(|row| row.0 == call).unwrap();
        let [jar, server, app] = &self.keys;
        let mut headers = match call {
            HANDED | RENEW | REPORT => vec![(header::AUTHORIZATION, server.as_str())],
            ENQUEUE | UPLOAD | REMOVE => vec![(header::AUTHORIZATION, app.as_str())],
            _ => vec![(header::COOKIE, jar.as_str()), (header::ORIGIN, teams::HERE)],
        };
        headers.extend(self.key.as_deref().map(|key| (HeaderName::from_static(IDEMPOTENCY_KEY_HEADER), key)));
        let mut path = path.replace("{name}", teams::PROJECT).replace("{id}", id);
        if call == REMOVE {
            path.push_str("?path=shoes.png");
        }
        self.relay.all_given_back(self.kept).await;
        self.relay.take();
        let sent = send(&self.app, method.as_str().parse().unwrap(), &path, &headers, body).await;
        self.relay.all_given_back(self.kept).await;
        let mut made = self.relay.take();
        assert!(sent.status.is_success(), "{call}: {}", String::from_utf8_lossy(&sent.body));
        made.trips.retain(|trip| !matches!(trip, Trip::Prepared(_)));
        self.made.insert(call, made);
        serde_json::from_slice(&sent.body).unwrap()
    }
}

/// What `more` made beside all that `call` did.
fn beside(call: &Counted, more: &Counted) -> Counted {
    let mut left = more.clone();
    for trip in &call.trips {
        let at = left.trips.iter().position(|one| one == trip);
        left.trips.remove(at.unwrap_or_else(|| panic!("made without {trip:?}: {more:?}")));
    }
    left
}

/// What is wrong with where `operations` stand: one that writes is in `WRITES` or once in `NEED_NONE`, and nothing else
/// is there.
fn misplaced(operations: &[Operation]) -> Vec<String> {
    let excused = || NEED_NONE.iter().flat_map(|(_, ids)| *ids);
    let places = |op: &Operation| {
        let numbered = WRITES.iter().any(|(_, route, ..)| *route == (op.method, op.path));
        usize::from(numbered) + excused().filter(|id| **id == op.id).count()
    };
    let writes = || operations.iter().filter(|op| op.method != Method::Get);
    let wrong = writes()
        .filter(|op| places(op) != 1)
        .map(|op| format!("{} is to have a row in WRITES or a reason in NEED_NONE, and not both", op.id));
    let gone = excused().filter(|id| !writes().any(|op| op.id == **id));
    wrong
        .chain(gone.map(|id| format!("no operation that writes is {id}: take it out of NEED_NONE")))
        .collect()
}

#[test]
fn every_operation_that_writes_has_its_number_or_a_reason_to_need_none() {
    let wrong = misplaced(OPERATIONS);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn an_operation_with_neither_is_named_and_so_is_a_reason_for_one_that_is_gone() {
    let made_up = Operation { id: "weather.set", path: "/v1/weather", ..OPERATIONS[1] };
    let kept = OPERATIONS.iter().filter(|op| op.id != "env.set").copied();
    let wrong = misplaced(&kept.chain([Operation { method: Method::Put, ..made_up }]).collect::<Vec<_>>());
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert!(wrong[0].starts_with("weather.set is to have a row in WRITES"), "{wrong:?}");
    assert!(wrong[1].starts_with("no operation that writes is env.set"), "{wrong:?}");
}

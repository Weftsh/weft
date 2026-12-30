//! What a server's claim for background jobs sees and is handed (decision 0057), on a real Postgres as with the stores in
//! memory, and held to `specs/tla/BackgroundJobs.tla`.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_adapter_postgres::DeliveryLook;
use weft_application::ServerKeys;
use weft_contracts::MOST_DELIVERING;
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::background_job::BACKOFF;
use weft_domain::{
    BackgroundJob, BackgroundJobId, DELIVERY_LEASE, EnvTarget, JobRequest, Outcome, Placement,
    ProductionAlias, Project, ProjectId, RevisionId, ServerId, Stop, TeamId, Timestamp,
};
use weft_ports::{AbuseStore, BackgroundJobStore, DeploymentStore, ProjectStore, ServerStore};
use weft_testkit::project_store::project;
use weft_testkit::stopped_project;

use super::super::session_tests::send;
use super::super::tests;
use super::relay::{new_database, run};
use super::teams;
use crate::http::router;
use crate::state::{AppState, Postgres, Stores};

const NOW: Timestamp = Timestamp::from_millis(teams::NOW);
const AN_INSTANT: Duration = Duration::from_millis(1);

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// A control plane whose clock the test moves, and `login`'s team on it.
struct Plane<'a, S: Stores> {
    state: &'a AppState<S>,
    app: Router,
    login: &'a str,
}

impl<'a, S: Stores> Plane<'a, S> {
    fn of(state: &'a AppState<S>, login: &'a str) -> Self {
        Self { state, app: router(state.clone()), login }
    }

    fn team(&self) -> TeamId {
        TeamId::parse(&format!("team_{}", self.login)).unwrap()
    }

    /// The team's project `name`, with its `environment` placed on the server `on` and something live in production.
    async fn has(&self, name: &str, environment: EnvTarget, on: &str) -> ProjectId {
        self.has_one(name, environment, on, None).await
    }

    /// The same, stopped by the team if there is a `stopped`.
    async fn has_one(
        &self,
        name: &str,
        environment: EnvTarget,
        on: &str,
        stopped: Option<Stop>,
    ) -> ProjectId {
        let id = self.has_not_live(name, environment, on, stopped).await;
        self.goes_live(&id).await;
        id
    }

    /// The same with nothing live yet, as when its only deployment failed: it was placed as that was handed out.
    async fn has_not_live(
        &self,
        name: &str,
        environment: EnvTarget,
        on: &str,
        stopped: Option<Stop>,
    ) -> ProjectId {
        let made = project(&format!("prj_{}_{name}", self.login), self.team().as_str(), name);
        let made = Project { stopped, ..made };
        let id = made.id.clone();
        self.state.projects.create(made).await.unwrap();
        let placed =
            Placement { project: id.clone(), environment, server: server(on), memory_mb: 1, placed_at: NOW };
        assert!(self.state.servers.place(placed).await.unwrap().is_some());
        id
    }

    async fn goes_live(&self, project: &ProjectId) {
        let serves = RevisionId::parse(&project.as_str().replace("prj_", "rev_")).unwrap();
        let alias = ProductionAlias::from_parts(Some(serves), Vec::new(), 1, 1, false);
        self.state.deployments.save_alias(project, &alias, 0).await.unwrap();
    }

    /// Queues a job of `project`'s at `at`, with three attempts.
    async fn queues(&self, project: &ProjectId, at: Timestamp) -> BackgroundJobId {
        let id = BackgroundJobId::parse(&format!("{project}_{}", at.as_millis()).replace("prj_", "bjob_"));
        let request = JobRequest::new("/", String::new(), None, Some(3)).unwrap();
        let job = BackgroundJob::new(id.unwrap(), self.team(), project.clone(), request, at);
        self.state.background_jobs.enqueue(job, 100).await.unwrap().id
    }

    /// Hands `project`'s job to srv_1 at `at`.
    async fn hands_out(&self, project: &ProjectId, at: Timestamp) {
        let of = std::slice::from_ref(project);
        let handed = self.state.background_jobs.claim(of, &server("srv_1"), at, 1).await.unwrap();
        assert_eq!(handed.len(), 1);
    }

    /// A job of `project`'s has had its first delivery, which ended in `outcome`.
    async fn answers(&self, project: &ProjectId, outcome: Outcome) {
        let job = self.queues(project, NOW).await;
        self.hands_out(project, NOW).await;
        self.state.background_jobs.report(&job, &server("srv_1"), 1, outcome, NOW).await.unwrap();
    }

    /// The project `name`, stopped, whose production is on srv_1.
    async fn has_stopped(&self, name: &str) -> ProjectId {
        self.has_one(name, EnvTarget::Production, "srv_1", stopped_project().stopped).await
    }

    /// Jobs due long before, of a production on srv_2, of a preview, and of a project taken down and one stopped.
    async fn has_jobs_srv_1_does_not_deliver(&self) {
        let elsewhere = self.has("elsewhere", EnvTarget::Production, "srv_2").await;
        let preview = self.has("preview", EnvTarget::Preview, "srv_1").await;
        let down = self.has("down", EnvTarget::Production, "srv_1").await;
        let (by, reason) = (TakenDownBy::Operator, "a report".to_owned());
        let takedown = Takedown { project: down.clone(), by, reason, at: NOW };
        self.state.reports.take_down(&takedown).await.unwrap();
        let stopped = self.has_stopped("stopped").await;
        for project in [&elsewhere, &preview, &down, &stopped] {
            self.queues(project, Timestamp::from_millis(1)).await;
        }
    }

    async fn look(&self) -> DeliveryLook {
        S::delivery_look(self.state, &self.team(), &server("srv_1")).await.unwrap()
    }

    /// What `on`'s agent is answered, held for as many seconds as `wait` says.
    async fn asks(&self, on: &str, wait: Option<u64>) -> (StatusCode, Value) {
        let keys = ServerKeys { auth: self.state.server_keys.as_ref() };
        let key = format!("Bearer {}", keys.issue(&self.team(), &server(on)));
        let claim = json!({"server": on, "most": 8, "wait_seconds": wait});
        let headers = [(header::AUTHORIZATION, key.as_str())];
        let path = "/v1/agent/deliveries/claim";
        let sent = send(&self.app, Method::POST, path, &headers, Some(claim)).await;
        (sent.status, serde_json::from_slice(&sent.body).unwrap())
    }

    /// The jobs `on` is handed, each with the number of its attempt.
    async fn claims(&self, on: &str, wait: Option<u64>) -> Vec<(String, u64)> {
        let (status, answer) = self.asks(on, wait).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        let handed = answer["deliveries"].as_array().unwrap().iter();
        handed
            .map(|job| (job["job"].as_str().unwrap().to_owned(), job["attempt"].as_u64().unwrap()))
            .collect()
    }
}

/// What srv_1 of octocat's sees as one job after another is there, and what it is handed in the end. Another team has a
/// server of the same name, and a job that is due.
async fn seen<S: Stores>(state: &AppState<S>) -> (Vec<DeliveryLook>, Vec<(String, u64)>) {
    let hubot = Plane::of(state, "hubot");
    let theirs = hubot.has("theirs", EnvTarget::Production, "srv_1").await;
    hubot.queues(&theirs, Timestamp::from_millis(1)).await;

    let ours = Plane::of(state, "octocat");
    let mut looks = vec![ours.look().await];
    let production = EnvTarget::Production;
    let [backoff, ended, lapsed, due] =
        ["backoff", "ended", "lapsed", "due"].map(|name| ours.has(name, production, "srv_1"));
    let (backoff, ended, lapsed, due) = (backoff.await, ended.await, lapsed.await, due.await);
    ours.has_jobs_srv_1_does_not_deliver().await;
    looks.push(ours.look().await);

    ours.answers(&ended, Outcome::Answered(200)).await;
    looks.push(ours.look().await);
    ours.answers(&backoff, Outcome::Answered(500)).await;
    looks.push(ours.look().await);
    let handed_out = NOW.minus(DELIVERY_LEASE);
    ours.queues(&lapsed, handed_out).await;
    ours.hands_out(&lapsed, handed_out).await;
    looks.push(ours.look().await);
    ours.queues(&due, Timestamp::from_millis(5)).await;
    looks.push(ours.look().await);
    (looks, ours.claims("srv_1", None).await)
}

#[tokio::test]
async fn a_look_says_the_same_on_postgres_as_in_memory_and_counts_only_what_this_server_delivers() {
    let mut memory = tests::state();
    memory.clock = Arc::new(ManualClock::at(teams::NOW));
    let expected = seen(&memory).await;
    let kept = teams::plane(&new_database("deliveries_seen").await).await;
    assert_eq!(seen(&kept).await, expected);

    let (looks, handed) = expected;
    let told = looks.iter().map(|look| (look.projects.len(), look.due(NOW), look.next));
    let told: Vec<(usize, bool, Option<Timestamp>)> = told.collect();
    let nothing = (4, false, None);
    let waits = (4, false, Some(NOW.plus(BACKOFF[0])));
    let due = (4, true, Some(Timestamp::from_millis(5)));
    assert_eq!(told, [(0, false, None), nothing, nothing, waits, (4, true, Some(NOW)), due]);
    let names: Vec<&str> = looks[1].projects.iter().map(|project| project.name.as_str()).collect();
    assert_eq!(names, ["backoff", "due", "ended", "lapsed"]);
    assert_eq!(handed, [("bjob_octocat_due_5".to_owned(), 1)], "the lapsed one waits out its backoff first");
}

/// `specs/tla/BackgroundJobs.tla` through the look: `NeverEarly` (`BackgroundJobsMC.must-fail-early.cfg` hands a job out
/// before its backoff has passed) and `EveryJobSettles`, for a job whose three attempts end in an answer that is not
/// 2xx, in a lease that runs out with no report, and in no answer.
async fn from_queued_to_dead<S: Stores>(mut state: AppState<S>) {
    let clock = Arc::new(ManualClock::at(teams::NOW));
    state.clock = clock.clone();
    let plane = Plane::of(&state, "octocat");
    let shop = plane.has("shop", EnvTarget::Production, "srv_1").await;
    let job = plane.queues(&shop, NOW).await;
    let handed = |attempt: u64| vec![(job.to_string(), attempt)];
    // Nothing until `wait` has passed, to the millisecond.
    let not_before = async |wait: Duration| {
        assert_eq!(plane.claims("srv_1", None).await, []);
        clock.advance(wait - AN_INSTANT);
        assert_eq!(plane.claims("srv_1", None).await, [], "an instant before {wait:?}");
        clock.advance(AN_INSTANT);
    };
    let fails = async |attempt: u32, outcome: Outcome| {
        let now = state.clock.now();
        state.background_jobs.report(&job, &server("srv_1"), attempt, outcome, now).await.unwrap()
    };
    assert_eq!(plane.claims("srv_1", None).await, handed(1));
    fails(1, Outcome::Answered(500)).await;
    not_before(BACKOFF[0]).await;
    assert_eq!(plane.claims("srv_1", None).await, handed(2));
    not_before(DELIVERY_LEASE).await;
    not_before(BACKOFF[1]).await;
    assert_eq!(plane.claims("srv_1", None).await, handed(3));
    let ended = fails(3, Outcome::Unanswered("no answer".to_owned())).await;
    assert_eq!(ended.delivery.state.word(), "dead");
    clock.advance(DELIVERY_LEASE + BACKOFF[2]);
    assert_eq!((plane.look().await.next, plane.claims("srv_1", None).await), (None, Vec::new()));
}

#[tokio::test]
async fn a_job_is_never_handed_out_early_and_is_dead_in_the_end_whose_attempts_all_fail() {
    from_queued_to_dead(tests::state()).await;
    from_queued_to_dead(teams::plane(&new_database("deliveries_settle").await).await).await;
}

/// `BackgroundJobs.tla` hands out no job of an app that `ProjectStop.tla` runs nowhere: one queued and one that waits out
/// its backoff as the team stops the app are owed until it starts again, each with the attempts it had.
async fn from_stopped_to_started<S: Stores>(mut state: AppState<S>) {
    let clock = Arc::new(ManualClock::at(teams::NOW));
    state.clock = clock.clone();
    let plane = Plane::of(&state, "octocat");
    let (shop, blog) =
        (plane.has_stopped("shop").await, plane.has("blog", EnvTarget::Production, "srv_1").await);
    plane.answers(&shop, Outcome::Answered(500)).await;
    let tried = format!("bjob_octocat_shop_{}", teams::NOW);
    let queued = plane.queues(&shop, Timestamp::from_millis(5)).await;
    for _ in 0..3 {
        assert_eq!((plane.look().await.next, plane.claims("srv_1", None).await), (None, Vec::new()));
        clock.advance(BACKOFF[0]);
    }
    let of_blog = plane.queues(&blog, NOW).await;
    assert_eq!(plane.claims("srv_1", None).await, [(of_blog.to_string(), 1)], "the team's other app's");

    assert!(state.projects.start(&shop).await.unwrap());
    let mut handed = plane.claims("srv_1", None).await;
    handed.sort_by_key(|(_, attempt)| *attempt);
    assert_eq!(handed, [(queued.to_string(), 1), (tried, 2)]);
}

#[tokio::test]
async fn the_jobs_of_a_stopped_app_wait_with_every_attempt_they_had_and_are_delivered_once_it_starts() {
    from_stopped_to_started(tests::state()).await;
    from_stopped_to_started(teams::plane(&new_database("deliveries_stopped").await).await).await;
}

/// The routing tables name no app that has nothing live, so a server handed its jobs could only wait in vain, in the
/// places of the jobs of the team's other apps.
async fn from_not_live_to_live<S: Stores>(mut state: AppState<S>) {
    state.clock = Arc::new(ManualClock::at(teams::NOW));
    let plane = Plane::of(&state, "octocat");
    let failed = plane.has_not_live("failed", EnvTarget::Production, "srv_1", None).await;
    let shop = plane.has("shop", EnvTarget::Production, "srv_1").await;
    let mut owed = Vec::new();
    for at in 1..=u64::try_from(MOST_DELIVERING).unwrap() {
        owed.push((plane.queues(&failed, Timestamp::from_millis(at)).await.to_string(), 1));
    }
    assert_eq!((plane.look().await.next, plane.claims("srv_1", None).await), (None, Vec::new()));
    let of_shop = plane.queues(&shop, NOW).await;
    assert_eq!(plane.claims("srv_1", None).await, [(of_shop.to_string(), 1)], "past every older one");

    plane.goes_live(&failed).await;
    let mut handed = plane.claims("srv_1", None).await;
    handed.sort();
    assert_eq!(handed, owed, "each with its first attempt");
}

#[tokio::test]
async fn the_jobs_of_an_app_that_is_not_live_yet_hold_up_no_other_and_are_delivered_once_it_is() {
    from_not_live_to_live(tests::state()).await;
    from_not_live_to_live(teams::plane(&new_database("deliveries_not_live").await).await).await;
}

/// From here on every look at the database has begun, and sees what was there then, and waits until `OPEN`.
pub(super) const GATE: &str = "CREATE TABLE gate (open boolean); CREATE SEQUENCE looks; SELECT nextval('looks'); \
    CREATE FUNCTION passes() RETURNS boolean LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('looks'); \
    WHILE NOT EXISTS (SELECT 1 FROM gate) LOOP PERFORM pg_sleep(0.01); END LOOP; RETURN true; END $$; \
    ALTER TABLE takedowns RENAME TO takedowns_kept; \
    CREATE VIEW takedowns AS SELECT * FROM takedowns_kept WHERE (SELECT passes())";
pub(super) const OPEN: &str = "INSERT INTO gate VALUES (true)";

/// Returns once `count` looks wait at the gate.
pub(super) async fn looking(database: &str, count: usize) {
    let wait =
        "DO $$ BEGIN WHILE (SELECT last_value FROM looks) <= # LOOP PERFORM pg_sleep(0.01); END LOOP; END $$";
    run(database, &wait.replace('#', &count.to_string())).await;
}

/// `shop` of octocat's on srv_1, with every look held at the gate.
async fn gated(name: &str) -> (String, AppState<Postgres>, ProjectId) {
    let database = new_database(name).await;
    let state = teams::plane(&database).await;
    let shop = Plane::of(&state, "octocat").has("shop", EnvTarget::Production, "srv_1").await;
    run(&database, GATE).await;
    (database, state, shop)
}

#[tokio::test]
async fn a_job_queued_after_a_claim_looked_and_before_it_waits_wakes_it() {
    let (database, state, shop) = gated("deliveries_between").await;
    let plane = Plane::of(&state, "octocat");
    let queued = async {
        looking(&database, 1).await;
        let job = plane.queues(&shop, NOW).await;
        state.changes.announce(Some(&plane.team())).await;
        run(&database, OPEN).await;
        job
    };
    let (handed, job) = tokio::join!(plane.claims("srv_1", Some(20)), queued);
    assert_eq!(handed, [(job.to_string(), 1)]);
}

/// Production moves from srv_1 to srv_2 after the first has looked, so both saw its job due.
#[tokio::test]
async fn of_two_servers_that_saw_one_job_due_one_is_handed_it_and_the_other_holds_on() {
    let (database, state, shop) = gated("deliveries_two").await;
    let plane = Plane::of(&state, "octocat");
    let job = plane.queues(&shop, NOW).await;
    let moves = async {
        looking(&database, 1).await;
        run(&database, "UPDATE placements SET server = 'srv_2'").await;
    };
    let second = async {
        moves.await;
        let opens = async {
            looking(&database, 2).await;
            run(&database, OPEN).await;
        };
        tokio::join!(plane.claims("srv_2", Some(2)), opens).0
    };
    let began = std::time::Instant::now();
    let (first, second) = tokio::join!(plane.claims("srv_1", Some(2)), second);
    assert_eq!([first, second].concat(), [(job.to_string(), 1)], "one delivery between them");
    // ast-grep-ignore: test-limit-counts-a-halt (a real time: how long it is held)
    let two_seconds = began.elapsed() >= Duration::from_secs(2);
    assert!(two_seconds, "the other was held");
}

#[tokio::test]
async fn a_look_that_fails_is_answered_503_and_hands_out_nothing() {
    let database = new_database("deliveries_fail").await;
    let state = teams::plane(&database).await;
    let plane = Plane::of(&state, "octocat");
    let shop = plane.has("shop", EnvTarget::Production, "srv_1").await;
    let job = plane.queues(&shop, NOW).await;
    run(&database, "ALTER TABLE takedowns RENAME COLUMN reason TO gone").await;
    let (status, answer) = plane.asks("srv_1", Some(20)).await;
    assert_eq!((status, answer.get("deliveries")), (StatusCode::SERVICE_UNAVAILABLE, None), "{answer}");
    run(&database, "ALTER TABLE takedowns RENAME COLUMN gone TO reason").await;
    assert_eq!(plane.claims("srv_1", None).await, [(job.to_string(), 1)], "its first attempt still");
}

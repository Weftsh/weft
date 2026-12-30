//! Background jobs' deliveries over the agent API (decision 0057): a due job goes to the one server production
//! runs on, once at a time, with the app's own key, and its report settles it.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, RecordingControlPlaneLog};
use weft_application::ServerKeys;
use weft_domain::background_job::BACKOFF;
use weft_domain::{DELIVERY_LEASE, ProjectId, ServerId, TeamId, Timestamp};
use weft_ports::ProjectStore;
use weft_testkit::time_that_ran::Limit;

use super::app_key_tests::{claimed_env_in, key_in};
use super::held_claim_tests::moment_of;
use super::standing_in_tests::points_at;
use super::tests::{State, TOKEN, call, state};
use crate::changes::HeldFor;
use crate::posthog_logs::send_on;
use crate::telemetry::subscriber;

const JOBS: &str = "/v1/projects/shop/jobs";
const DEPLOYMENTS: &str = "/v1/projects/shop/deployments";
const CLAIM: &str = "/v1/agent/deliveries/claim";

fn server_key(state: &State, server: &str) -> String {
    ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::first(), &ServerId::parse(server).unwrap())
}

/// srv_1 reports that its build `job` succeeded, which makes that live.
async fn built(app: &axum::Router, key: &str, job: &str) {
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "c".repeat(40)});
    let path = format!("/v1/agent/jobs/{job}/report");
    let (status, answer) = call(app, Method::POST, &path, Some(built), Some(key)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

/// `shop` live in production on srv_1: the API, srv_1's key, and the variables its build was given.
async fn live(state: &State) -> (axum::Router, String, Value) {
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    let key = server_key(state, "srv_1");
    built(&app, &key, "job_3").await;
    (app, key, env)
}

/// The same with a job queued for it: the API, srv_1's key, and the app's own key.
async fn queued() -> (State, axum::Router, String, String) {
    let state = state();
    let (app, key, env) = live(&state).await;
    let job = json!({"path": "/api/email", "payload": "{\"to\":\"ada\"}"});
    let (status, queued) = call(&app, Method::POST, JOBS, Some(job), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{queued}");
    (state, app, key, key_in(&env))
}

async fn claim(app: &axum::Router, server: &str, key: &str) -> Value {
    let body = json!({"server": server, "most": 8});
    let (status, claimed) = call(app, Method::POST, CLAIM, Some(body), Some(key)).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    claimed["deliveries"].clone()
}

async fn report(app: &axum::Router, key: &str, job: &str, report: Value) -> (StatusCode, Value) {
    call(app, Method::POST, &format!("/v1/agent/deliveries/{job}/report"), Some(report), Some(key)).await
}

#[tokio::test]
async fn hands_a_due_job_to_the_server_production_runs_on_with_the_apps_own_key() {
    let (state, app, key, app_key) = queued().await;
    let deliveries = claim(&app, "srv_1", &key).await;
    assert_eq!(deliveries.as_array().map(Vec::len), Some(1), "{deliveries}");
    let delivery = &deliveries[0];
    assert_eq!(delivery["host"], "shop-1757ems0.weft.test");
    assert_eq!(delivery["path"], "/api/email");
    assert_eq!(delivery["payload"], r#"{"to":"ada"}"#);
    assert_eq!(delivery["attempt"], 1);
    assert_eq!(
        delivery["key"],
        app_key.as_str(),
        "the key production's app was given, so it knows the call is Weft's"
    );
    assert_eq!(claim(&app, "srv_1", &key).await, json!([]), "one delivery at a time");
    let elsewhere = server_key(&state, "srv_2");
    let job = json!({"path": "/api/report"});
    call(&app, Method::POST, JOBS, Some(job), Some(TOKEN)).await;
    assert_eq!(
        claim(&app, "srv_2", &elsewhere).await,
        json!([]),
        "a server production does not run on gets none"
    );
}

/// `shop`'s preview of `feature`, promoted and built again on srv_1: the API, srv_1's key, what each build was given.
async fn promoted(state: &State) -> (axum::Router, String, Value, Value) {
    let (app, preview) = claimed_env_in(state.clone(), "feature").await;
    let key = server_key(state, "srv_1");
    let (_, listed) = call(&app, Method::GET, DEPLOYMENTS, None, Some(TOKEN)).await;
    let id = listed[0]["id"].as_str().unwrap();
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "c".repeat(40)});
    call(&app, Method::POST, "/v1/agent/jobs/job_3/report", Some(built.clone()), Some(&key)).await;
    let promote = format!("{DEPLOYMENTS}/{id}/promote");
    let (status, building) = call(&app, Method::POST, &promote, None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{building}");
    assert_eq!((&building["status"], &building["production"]), (&json!("building"), &json!(false)));
    assert_eq!(building["promoted_from"], id);
    assert_eq!(building["url"], "https://shop-1757ems0.weft.test", "where it will be served");
    let (_, claimed) =
        call(&app, Method::POST, "/v1/agent/claim", Some(json!({"server": "srv_1"})), Some(&key)).await;
    assert_eq!(claimed["job"]["work"]["revision"], building["id"], "{claimed}");
    let served = "shop-1757ems0.weft.test";
    let urls = json!({"branch": served, "production": served});
    assert_eq!(
        claimed["job"]["work"]["urls"], urls,
        "its branch's address serves the preview, never this build"
    );
    let report = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
    call(&app, Method::POST, &report, Some(built), Some(&key)).await;
    (app, key, preview, claimed["job"]["work"]["env"].clone())
}

#[tokio::test]
async fn hands_out_the_jobs_of_a_promoted_preview_with_the_key_production_holds_and_no_preview_does() {
    let (app, key, preview, production) = promoted(&state()).await;
    let (previews, own) = (key_in(&preview), key_in(&production));
    assert!(own.starts_with("wak1.team_default.shop.production."), "{own}");
    assert_ne!(own, previews);
    let queued = call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(&own)).await;
    assert_eq!(queued.0, StatusCode::OK, "production's app queues its own: {}", queued.1);
    let refused = call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(&previews)).await;
    assert_eq!(refused.0, StatusCode::FORBIDDEN, "{}", refused.1);
    let deliveries = claim(&app, "srv_1", &key).await;
    assert_eq!(deliveries[0]["path"], "/api/email", "srv_1 runs shop's production: {deliveries}");
    assert_eq!(deliveries[0]["key"], own.as_str());
}

#[tokio::test]
async fn a_rotated_key_is_given_to_production_that_serves_a_promoted_preview() {
    let (app, key, _, old) = promoted(&state()).await;
    let app_key = "/v1/projects/shop/app-key";
    let (_, shown) = call(&app, Method::GET, app_key, None, Some(TOKEN)).await;
    assert_eq!(shown["production_holds_it"], true, "{shown}");
    let (_, rotated) = call(&app, Method::POST, &format!("{app_key}/rotate"), None, Some(TOKEN)).await;
    assert_eq!(rotated["redeploys"][0]["branch"], "feature", "the code it serves: {rotated}");
    let refused = call(&app, Method::POST, JOBS, Some(json!({"path": "/"})), Some(&key_in(&old))).await;
    assert_eq!(refused.0, StatusCode::UNAUTHORIZED, "{}", refused.1);
    let (_, claimed) =
        call(&app, Method::POST, "/v1/agent/claim", Some(json!({"server": "srv_1"})), Some(&key)).await;
    let new = key_in(&claimed["job"]["work"]["env"]);
    assert!(new.starts_with("wak2.team_default.shop.production.1."), "{new}");
}

/// Promoted before decision 0248: whether the key was rotated before or since, it is the previews' it holds.
#[tokio::test]
async fn production_that_serves_a_preview_itself_is_named_with_it_whatever_was_rotated() {
    let state = state();
    let (app, _) = claimed_env_in(state.clone(), "feature").await;
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "c".repeat(40)});
    let key = server_key(&state, "srv_1");
    call(&app, Method::POST, "/v1/agent/jobs/job_3/report", Some(built), Some(&key)).await;
    let (_, listed) = call(&app, Method::GET, DEPLOYMENTS, None, Some(TOKEN)).await;
    let preview = &listed[0]["id"];
    points_at(&state, "shop", preview.as_str().unwrap()).await;
    let app_key = "/v1/projects/shop/app-key";
    let (_, before) = call(&app, Method::GET, app_key, None, Some(TOKEN)).await;
    let (_, rotated) = call(&app, Method::POST, &format!("{app_key}/rotate"), None, Some(TOKEN)).await;
    let (_, since) = call(&app, Method::GET, app_key, None, Some(TOKEN)).await;
    for (shown, rotations) in [(&before, 0), (&rotated["key"], 1), (&since, 1)] {
        let said = (&shown["rotations"], &shown["production_holds_it"], &shown["production_serves_preview"]);
        assert_eq!(said, (&json!(rotations), &json!(false), preview), "{shown}");
    }
}

#[tokio::test]
async fn settles_a_job_by_the_report_of_the_server_holding_it_and_no_other() {
    let (state, app, key, _) = queued().await;
    let job = claim(&app, "srv_1", &key).await[0]["job"].as_str().unwrap().to_owned();
    let other = server_key(&state, "srv_2");
    let (status, refused) =
        report(&app, &other, &job, json!({"server": "srv_2", "attempt": 1, "status": 200})).await;
    assert_eq!(status, StatusCode::CONFLICT, "srv_2 holds no delivery of it: {refused}");
    let (status, settled) =
        report(&app, &key, &job, json!({"server": "srv_1", "attempt": 1, "status": 200})).await;
    assert_eq!((status, &settled["state"]), (StatusCode::OK, &json!("done")), "{settled}");
    let (status, again) =
        report(&app, &key, &job, json!({"server": "srv_1", "attempt": 1, "status": 500})).await;
    assert_eq!(status, StatusCode::CONFLICT, "a done job takes no second report: {again}");
    let (_, listed) = call(&app, Method::GET, JOBS, None, Some(TOKEN)).await;
    assert_eq!(listed["jobs"][0]["state"], "done");
    assert_eq!(listed["jobs"][0]["last"]["status"], 200);
}

#[tokio::test]
async fn a_failed_attempt_waits_out_its_backoff() {
    let (_, app, key, _) = queued().await;
    let job = claim(&app, "srv_1", &key).await[0]["job"].as_str().unwrap().to_owned();
    let failed = json!({"server": "srv_1", "attempt": 1, "why": "connection refused"});
    let (status, waiting) = report(&app, &key, &job, failed).await;
    assert_eq!((status, &waiting["state"]), (StatusCode::OK, &json!("waiting")), "{waiting}");
    assert_eq!(claim(&app, "srv_1", &key).await, json!([]), "not before its backoff");
    let (_, listed) = call(&app, Method::GET, JOBS, None, Some(TOKEN)).await;
    assert_eq!(listed["jobs"][0]["last"]["why"], "connection refused");
    assert_eq!(listed["jobs"][0]["due"], 1_000 + 10_000, "due again 10 seconds after it failed");
}

#[tokio::test]
async fn a_held_claim_is_answered_when_a_job_is_queued() {
    let state = state();
    let (app, key, _) = live(&state).await;
    let held = {
        let app = app.clone();
        tokio::spawn(async move {
            let body = json!({"server": "srv_1", "most": 8, "wait_seconds": 15});
            call(&app, Method::POST, CLAIM, Some(body), Some(&key)).await
        })
    };
    while state.changes.held(&TeamId::first()) == 0 {
        tokio::task::yield_now().await;
    }
    call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(TOKEN)).await;
    let (status, claimed) =
        Limit::of(std::time::Duration::from_secs(5)).wait_for(held).await.unwrap().unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(claimed["deliveries"][0]["path"], "/api/email", "{claimed}");
}

/// `EveryJobSettles` of `specs/tla/BackgroundJobs.tla` for a claim that is held: nothing tells it that a backoff passed.
#[tokio::test(start_paused = true)]
async fn a_held_claim_is_answered_as_the_next_job_comes_due_and_not_before() {
    let mut state = state();
    // At the server's own moment, so that its hold does not run out before the job comes due.
    let moment = moment_of("srv_1", HeldFor::Deliveries, Timestamp::from_millis(1_000));
    let clock = Arc::new(ManualClock::at(moment.as_millis()));
    state.clock = clock.clone();
    let (app, key, _) = live(&state).await;
    call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(TOKEN)).await;
    let job = claim(&app, "srv_1", &key).await[0]["job"].as_str().unwrap().to_owned();
    report(&app, &key, &job, json!({"server": "srv_1", "attempt": 1, "status": 500})).await;
    let began = tokio::time::Instant::now();
    let body = json!({"server": "srv_1", "most": 8, "wait_seconds": 20});
    let held = call(&app, Method::POST, CLAIM, Some(body), Some(&key));
    // Its first look is over once it waits.
    let passes = async {
        while state.changes.held(&TeamId::first()) == 0 {
            tokio::task::yield_now().await;
        }
        clock.advance(BACKOFF[0]);
    };
    let ((status, claimed), ()) = tokio::join!(held, passes);
    assert_eq!((status, &claimed["deliveries"][0]["attempt"]), (StatusCode::OK, &json!(2)), "{claimed}");
    assert_eq!(began.elapsed().as_secs(), BACKOFF[0].as_secs());
}

#[tokio::test]
async fn hands_another_teams_server_none_of_this_teams_jobs_whatever_it_is_named() {
    let (state, app, _, _) = queued().await;
    let other = TeamId::parse("team_other").unwrap();
    let key =
        ServerKeys { auth: state.server_keys.as_ref() }.issue(&other, &ServerId::parse("srv_1").unwrap());
    assert_eq!(claim(&app, "srv_1", &key).await, json!([]), "a key of another team's, naming shop's server");
}

/// Nothing of a project taken down runs, so a job handed out would be refused by a router with no route for it, and die
/// of it (decision 0089).
#[tokio::test]
async fn a_takedown_holds_a_projects_jobs_until_it_is_restored() {
    const TAKEDOWN: &str = "/v1/abuse/takedowns/shop";
    let (_, app, key, _) = queued().await;
    let why = Some(json!({"reason": "a report"}));
    let (status, down) = call(&app, Method::POST, TAKEDOWN, why, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{down}");
    assert_eq!(claim(&app, "srv_1", &key).await, json!([]), "shop is down");
    let (status, up) = call(&app, Method::DELETE, TAKEDOWN, None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{up}");
    let deliveries = claim(&app, "srv_1", &key).await;
    assert_eq!((&deliveries[0]["path"], &deliveries[0]["attempt"]), (&json!("/api/email"), &json!(1)));
}

/// `shop` and `blog` live on srv_1, each with a job of one attempt that is due: the API, srv_1's key, and the id of each
/// with its job's path, in the order of the ids, which is that of the claim's loop.
async fn two_apps(state: &State) -> (axum::Router, String, [(ProjectId, String); 2]) {
    two_apps_trying(state, 1).await
}

/// The same, each job with so many `attempts`.
async fn two_apps_trying(state: &State, attempts: u32) -> (axum::Router, String, [(ProjectId, String); 2]) {
    let (app, key, _) = live(state).await;
    let blog = json!({"name": "blog", "repo": "acme/blog"});
    call(&app, Method::POST, "/v1/projects", Some(blog), Some(TOKEN)).await;
    let deploy = json!({"branch": "main"});
    call(&app, Method::POST, "/v1/projects/blog/deployments", Some(deploy), Some(TOKEN)).await;
    let work = json!({"server": "srv_1"});
    let (_, claimed) = call(&app, Method::POST, "/v1/agent/claim", Some(work), Some(&key)).await;
    assert_eq!(claimed["job"]["work"]["env"]["WEFT_PROJECT"], "blog", "{claimed}");
    built(&app, &key, claimed["job"]["id"].as_str().unwrap()).await;
    let mut apps = Vec::new();
    for project in state.projects.list(&TeamId::first()).await.unwrap() {
        let path = format!("/{}", project.name);
        let job = json!({"path": path, "attempts": attempts});
        let queue = format!("/v1/projects/{}/jobs", project.name);
        let (status, queued) = call(&app, Method::POST, &queue, Some(job), Some(TOKEN)).await;
        assert_eq!(status, StatusCode::OK, "{queued}");
        apps.push((project.id, path));
    }
    apps.sort();
    (app, key, apps.try_into().unwrap())
}

/// What `claim` handed out: each job's path and the number of its attempt.
fn handed(deliveries: &Value) -> Vec<(&str, u64)> {
    let all = deliveries.as_array().unwrap().iter();
    all.map(|job| (job["path"].as_str().unwrap(), job["attempt"].as_u64().unwrap())).collect()
}

/// A row of `aliases` that a later release wrote may not read back to this one. No job of that app is claimed, as a claim
/// counts an attempt, and the jobs of the others go out in the same call.
#[tokio::test]
async fn an_app_whose_production_does_not_read_back_keeps_its_jobs_and_holds_up_no_other_s() {
    let mut state = state();
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let (app, key, [(first, its), (_, other)]) = two_apps(&state).await;
    state.deployments.unread_alias(&first, true);
    let deliveries = claim(&app, "srv_1", &key).await;
    assert_eq!(handed(&deliveries), [(other.as_str(), 1)]);
    let job = deliveries[0]["job"].as_str().unwrap();
    report(&app, &key, job, json!({"server": "srv_1", "attempt": 1, "status": 200})).await;
    // However long that takes: its one attempt is not spent.
    for _ in 0..3 {
        clock.advance(DELIVERY_LEASE * 2);
        assert_eq!(claim(&app, "srv_1", &key).await, json!([]));
    }
    state.deployments.unread_alias(&first, false);
    assert_eq!(handed(&claim(&app, "srv_1", &key).await), [(its.as_str(), 1)]);
}

#[tokio::test]
async fn a_database_that_does_not_say_what_production_serves_fails_the_claim_and_spends_no_attempt() {
    let state = state();
    let (app, key, [(first, _), _]) = two_apps(&state).await;
    state.deployments.unread_alias(&first, true);
    state.deployments.fail_reads(true);
    let body = json!({"server": "srv_1", "most": 8});
    let (status, refused) = call(&app, Method::POST, CLAIM, Some(body), Some(&key)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{refused}");
    state.deployments.fail_reads(false);
    state.deployments.unread_alias(&first, false);
    let attempts: Vec<u64> = handed(&claim(&app, "srv_1", &key).await).iter().map(|(_, n)| *n).collect();
    assert_eq!(attempts, [1, 1]);
}

/// What `claim` hands out, and what the log says meanwhile.
async fn claim_logged(app: &axum::Router, key: &str) -> (Value, Vec<String>) {
    let (subscriber, _events, switch) = subscriber();
    let kept = switch.on(tracing::Level::WARN).unwrap();
    let here = weft_testkit::heard_while_kept(subscriber);
    let deliveries = claim(app, "srv_1", key).await;
    // The last holds on the lines: `send_on` ends once they are sent.
    drop((here, switch));
    let log = RecordingControlPlaneLog::default();
    send_on(kept, log.clone()).await;
    (deliveries, log.sent().iter().map(|line| format!("{} {:?}", line.message(), line.fields())).collect())
}

/// Two apps have a job each, and what one's key is made from is `unread`: a claim hands out the other's alone, and logs
/// whose it left out and `why`. Its own goes out once that reads and the lease is over.
pub(super) async fn one_app_s_key_does_not_read_back(
    mut state: State,
    why: &str,
    unread: impl Fn(&State, &ProjectId, bool),
) {
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let (app, key, [(first, its), (_, other)]) = two_apps_trying(&state, 2).await;
    unread(&state, &first, true);
    let (deliveries, said) = claim_logged(&app, &key).await;
    assert_eq!(handed(&deliveries), [(other.as_str(), 1)]);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains(first.as_str()) && said[0].contains(why), "{said:?}");
    let job = deliveries[0]["job"].as_str().unwrap();
    report(&app, &key, job, json!({"server": "srv_1", "attempt": 1, "status": 200})).await;
    unread(&state, &first, false);
    assert_eq!(claim(&app, "srv_1", &key).await, json!([]), "its lease is not over");
    clock.advance(DELIVERY_LEASE * 2);
    let (deliveries, said) = claim_logged(&app, &key).await;
    assert_eq!((handed(&deliveries), said), (vec![(its.as_str(), 2)], Vec::new()));
}

/// A row of `app_key_given` that a later release wrote: with a key guessed instead, the app would refuse its own job.
#[tokio::test]
async fn an_app_whose_given_key_does_not_read_back_gets_no_job_and_holds_up_no_other_s() {
    one_app_s_key_does_not_read_back(state(), "app keys are unavailable", |state, project, unread| {
        state.production_keys.unread_given(project, unread);
    })
    .await;
}

//! Background jobs' deliveries over the agent API (decision 0057): a due job goes to the one server production
//! runs on, once at a time, with the app's own key, and its report settles it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::app_key_tests::{claimed_env_in, key_in};
use super::tests::{State, TOKEN, call, state};

const JOBS: &str = "/v1/projects/shop/jobs";
const CLAIM: &str = "/v1/agent/deliveries/claim";

fn server_key(state: &State, server: &str) -> String {
    ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::first(), &ServerId::parse(server).unwrap())
}

/// `shop` live in production on srv_1, with a job queued for it: the API, srv_1's key, and the app's own key.
async fn queued() -> (State, axum::Router, String, String) {
    let state = state();
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    let job = json!({"path": "/api/email", "payload": "{\"to\":\"ada\"}"});
    let (status, queued) = call(&app, Method::POST, JOBS, Some(job), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{queued}");
    let key = server_key(&state, "srv_1");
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

#[tokio::test]
async fn hands_out_the_jobs_of_a_project_whose_first_production_was_a_promoted_preview() {
    let state = state();
    let (app, _) = claimed_env_in(state.clone(), "feature").await;
    let key = server_key(&state, "srv_1");
    let (_, listed) = call(&app, Method::GET, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let preview = listed[0]["id"].as_str().unwrap();
    let built = json!({"server": "srv_1", "succeeded": true, "commit": "c".repeat(40)});
    call(&app, Method::POST, "/v1/agent/jobs/job_3/report", Some(built), Some(&key)).await;
    let promote = format!("/v1/projects/shop/deployments/{preview}/promote");
    let (status, live) = call(&app, Method::POST, &promote, None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{live}");
    call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(TOKEN)).await;
    let deliveries = claim(&app, "srv_1", &key).await;
    assert_eq!(deliveries[0]["path"], "/api/email", "srv_1 runs shop's production: {deliveries}");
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
    let (app, _) = claimed_env_in(state.clone(), "main").await;
    let key = server_key(&state, "srv_1");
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
        tokio::time::timeout(std::time::Duration::from_secs(5), held).await.unwrap().unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(claimed["deliveries"][0]["path"], "/api/email", "{claimed}");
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

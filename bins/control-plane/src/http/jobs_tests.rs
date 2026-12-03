//! `jobs.enqueue` and `jobs.list` over HTTP (decision 0057): who may queue a project's jobs, what is refused
//! and why, and that a list never shows what a job carries.

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::app_key_tests::{claimed_env, claimed_env_in, key_in};
use super::router;
use super::tests::{TOKEN, call, state};

const JOBS: &str = "/v1/projects/shop/jobs";

#[tokio::test]
async fn queues_a_job_for_production_and_lists_it_without_its_payload() {
    let app = router(state());
    let project = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
    let job =
        json!({"path": "/api/email", "payload": {"to": "hunter2@example.com"}, "delay": 60, "attempts": "3"});
    let (status, queued) = call(&app, Method::POST, JOBS, Some(job), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{queued}");
    assert_eq!(queued["path"], "/api/email");
    assert_eq!(queued["state"], "waiting");
    assert_eq!(queued["max_attempts"], 3);
    assert_eq!(queued["size"], r#"{"to":"hunter2@example.com"}"#.len(), "JSON is carried as its text");
    let delay = queued["due"].as_u64().unwrap() - queued["created_at"].as_u64().unwrap();
    assert_eq!(delay, 60_000, "due once its delay has passed");
    let (status, listed) = call(&app, Method::GET, JOBS, None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["project"], "shop");
    assert_eq!(listed["jobs"][0]["id"], queued["id"]);
    assert!(!listed.to_string().contains("hunter2"), "a list never shows a job's payload: {listed}");
    assert!(!queued.to_string().contains("hunter2"), "nor does the answer to queuing one");
}

#[tokio::test]
async fn refuses_a_job_it_cannot_deliver_and_says_why() {
    let app = router(state());
    let project = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
    let too_big = "x".repeat(64 * 1024 + 1);
    for (job, why) in [
        (json!({"path": "api/email"}), "starts with `/`"),
        (json!({"path": "/api/email", "delay": "1m"}), "whole number of seconds"),
        (json!({"path": "/api/email", "delay": 31 * 86_400}), "30 days"),
        (json!({"path": "/api/email", "attempts": 11}), "between 1 and 10"),
        (json!({"path": "/api/email", "payload": too_big}), "64 KiB"),
    ] {
        let (status, refused) = call(&app, Method::POST, JOBS, Some(job.clone()), Some(TOKEN)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{job}: {refused}");
        let message = refused["message"].as_str().unwrap_or_default();
        assert!(message.contains(why), "{job} says why: {refused}");
    }
    let (status, _) =
        call(&app, Method::POST, "/v1/projects/blog/jobs", Some(json!({"path": "/a"})), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a project the team does not have");
}

#[tokio::test]
async fn lets_a_production_apps_own_key_queue_its_projects_jobs_and_nothing_else() {
    let (app, env) = claimed_env("main").await;
    let key = key_in(&env);
    let (status, queued) =
        call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(&key)).await;
    assert_eq!(status, StatusCode::OK, "{queued}");
    let (status, refused) = call(&app, Method::GET, JOBS, None, Some(&key)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "an app queues jobs, it does not read them: {refused}");
}

#[tokio::test]
async fn refuses_an_apps_key_another_projects_jobs() {
    let (app, env) = claimed_env("main").await;
    let blog = json!({"name": "blog", "repo": "acme/blog"});
    call(&app, Method::POST, "/v1/projects", Some(blog), Some(TOKEN)).await;
    let job = Some(json!({"path": "/api/email"}));
    let (status, refused) =
        call(&app, Method::POST, "/v1/projects/blog/jobs", job, Some(&key_in(&env))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert!(refused["message"].as_str().unwrap_or_default().contains("shop's"), "{refused}");
}

#[tokio::test]
async fn refuses_a_previews_key_since_jobs_run_in_production() {
    let (app, env) = claimed_env("feature/login").await;
    let job = Some(json!({"path": "/api/email"}));
    let (status, refused) = call(&app, Method::POST, JOBS, job, Some(&key_in(&env))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert!(refused["message"].as_str().unwrap_or_default().contains("production"), "{refused}");
}

#[tokio::test]
async fn keeps_an_apps_jobs_out_of_the_audit_trail_and_a_persons_in_it() {
    let state = state();
    let activity = std::sync::Arc::clone(&state.activity);
    let (app, env) = claimed_env_in(state, "main").await;
    let key = key_in(&env);
    for _ in 0..3 {
        call(&app, Method::POST, JOBS, Some(json!({"path": "/api/email"})), Some(&key)).await;
    }
    call(&app, Method::POST, JOBS, Some(json!({"path": "/api/report"})), Some(TOKEN)).await;
    let trail =
        weft_ports::ActivityStore::recent(&*activity, &weft_domain::TeamId::first(), 10).await.unwrap();
    let jobs: Vec<&str> =
        trail.iter().map(|e| e.what.as_str()).filter(|what| what.starts_with("jobs.")).collect();
    assert_eq!(jobs, ["jobs.enqueue /v1/projects/shop/jobs"], "the person's, once; the app's traffic, never");
    assert!(trail.iter().all(|e| !e.by.contains("app")), "{trail:?}");
}

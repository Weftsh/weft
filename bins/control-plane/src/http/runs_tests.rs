//! `runs.create`, `runs.get` and a run's report (decision 0083): queued for the server its app runs on, handed only
//! to an agent that takes runs, read back with what it printed, and ended by its server's report alone.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::tests::{agent, authed, project_with_builds};

/// A project whose production is built and placed on srv_1, as its agent claimed and reported it.
async fn deployed() -> (axum::Router, String) {
    let (app, _) = project_with_builds(&[]).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let build = claimed["job"]["id"].as_str().unwrap().to_owned();
    let report = json!({"server": "srv_1", "succeeded": true});
    agent(&app, &format!("/v1/agent/jobs/{build}/report"), report).await;
    (app, started["id"].as_str().unwrap().to_owned())
}

async fn start(app: &axum::Router, body: Value) -> (StatusCode, Value) {
    authed(app, Method::POST, "/v1/projects/shop/runs", Some(body)).await
}

#[tokio::test]
async fn runs_a_command_on_its_apps_server_and_reads_back_what_it_printed_and_its_exit_code() {
    let (app, production) = deployed().await;
    let (status, run) = start(&app, json!({"command": "node migrate.js"})).await;
    assert_eq!(status, StatusCode::OK, "{run}");
    assert_eq!(
        (run["deployment"].as_str(), run["server"].as_str()),
        (Some(production.as_str()), Some("srv_1"))
    );
    assert_eq!((run["state"].as_str(), run["environment"].as_str()), (Some("queued"), Some("production")));
    let id = run["id"].as_str().unwrap();
    let (_, other) = agent(&app, "/v1/agent/claim", json!({"server": "srv_2", "runs": true})).await;
    assert_eq!(other["job"], Value::Null, "another server does not run the app");
    let (_, old) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(old["job"], Value::Null, "an agent from before runs would take it for a build");
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "runs": true})).await;
    let work = &claimed["job"]["work"];
    assert_eq!(claimed["job"]["id"].as_str(), Some(id));
    assert_eq!(
        work,
        &json!({"kind": "run", "project": work["project"], "revision": production, "command": "node migrate.js"})
    );
    let line = |process: String, text: &str| json!({"project": work["project"], "revision": production, "process": process, "at": 1, "text": text});
    let lines = [
        line(format!("run:{id}"), "migrating"),
        line("web".to_owned(), "GET /"),
        line(format!("run:{id}"), "3 tables"),
    ];
    agent(&app, "/v1/agent/logs", json!({"server": "srv_1", "lines": lines})).await;
    let (_, running) = authed(&app, Method::GET, &format!("/v1/projects/shop/runs/{id}"), None).await;
    assert_eq!(running["run"]["state"], "running");
    let texts: Vec<_> =
        running["lines"].as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["migrating", "3 tables"]);
    let report = json!({"server": "srv_1", "succeeded": false, "detail": "the command exited with code 3", "exit_code": 3});
    let (status, _) = agent(&app, &format!("/v1/agent/jobs/{id}/report"), report).await;
    assert_eq!(status, StatusCode::OK);
    let next = running["next"].as_u64().unwrap();
    let (_, ended) =
        authed(&app, Method::GET, &format!("/v1/projects/shop/runs/{id}?after={next}"), None).await;
    assert_eq!(
        (ended["run"]["state"].as_str(), ended["run"]["exit_code"].as_i64()),
        (Some("failed"), Some(3))
    );
    assert_eq!(ended["run"]["detail"], "the command exited with code 3");
    assert_eq!(ended["lines"], json!([]), "read after the last line, nothing is new");
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!((list[0]["status"].as_str(), list[0]["production"].as_bool()), (Some("ready"), Some(true)));
}

#[tokio::test]
async fn a_run_ends_only_by_its_servers_report() {
    let (app, _) = deployed().await;
    let (_, run) = start(&app, json!({"command": "ls"})).await;
    let id = run["id"].as_str().unwrap();
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "runs": true})).await;
    let report = json!({"server": "srv_2", "succeeded": true, "exit_code": 0});
    let (status, _) = agent(&app, &format!("/v1/agent/jobs/{id}/report"), report).await;
    assert_eq!(status, StatusCode::CONFLICT, "srv_2 holds no lease on it");
    let report = json!({"server": "srv_1", "succeeded": false, "detail": "the build of this deployment is not on this server"});
    agent(&app, &format!("/v1/agent/jobs/{id}/report"), report).await;
    let (_, read) = authed(&app, Method::GET, &format!("/v1/projects/shop/runs/{id}"), None).await;
    assert_eq!(read["run"]["exit_code"], Value::Null);
    assert_eq!(read["run"]["detail"], "the build of this deployment is not on this server");
}

#[tokio::test]
async fn refuses_a_run_with_nothing_to_run_it_against_or_nothing_to_run() {
    let (app, _) = project_with_builds(&[]).await;
    let (status, refused) = start(&app, json!({"command": "ls"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("has no deployment in production"), "{refused}");
    let (app, _) = deployed().await;
    let (status, _) = start(&app, json!({"command": "   "})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = start(&app, json!({"command": "ls", "deployment": "rev_nope"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = authed(&app, Method::GET, "/v1/projects/shop/runs/run_nope", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_build_is_not_read_as_a_run() {
    let (app, production) = deployed().await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(list[0]["id"].as_str(), Some(production.as_str()));
    let (_, again) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "runs": true})).await;
    assert_eq!(claimed["job"]["work"]["kind"], "build", "{again}");
    let build = claimed["job"]["id"].as_str().unwrap();
    let (status, _) = authed(&app, Method::GET, &format!("/v1/projects/shop/runs/{build}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

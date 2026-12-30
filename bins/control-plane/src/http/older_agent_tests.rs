//! An agent a release or more behind the control plane: a build that asks what it does not know fails, saying so.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::FakeBuckets;
use weft_domain::{JobState, ServerConnection, ServerId, SshTarget, TeamId, Timestamp};
use weft_ports::{JobQueue, ServerStore};

use super::tests::{AGENT_TOKEN, State, agent, authed, call, project_with_builds, state};
use crate::http::router;

/// shop with `setting` made on it, and a deploy of it waiting.
async fn deploying(setting: Value) -> Router {
    let (app, _) = project_with_builds(&[]).await;
    let (status, shop) = authed(&app, Method::PUT, "/v1/projects/shop", Some(setting)).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    app
}

async fn deployed(app: &Router) -> Value {
    authed(app, Method::GET, "/v1/projects/shop/deployments", None).await.1[0].clone()
}

/// Agents before 0.1.2 read past the project's Dockerfile path: one built the repository without it, found nothing to
/// build, served the source as files and reported the deploy ready.
#[tokio::test]
async fn a_deploy_with_a_dockerfile_path_fails_on_an_agent_that_would_leave_it_out() {
    let app = deploying(json!({"dockerfile_path": "ci_cd/Dockerfile"})).await;
    let hook =
        json!({"url": "https://hooks.example.com/weft", "events": ["deploy.started", "deploy.failed"]});
    let (_, hook) = authed(&app, Method::POST, "/v1/hooks", Some(hook)).await;
    let (status, claimed) =
        agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "version": "0.1.1"})).await;
    assert_eq!((status, claimed), (StatusCode::OK, json!({})), "it is given nothing to build");
    let deploy = deployed(&app).await;
    assert_eq!((deploy["status"].as_str(), deploy["production"].as_bool()), (Some("failed"), Some(false)));
    let why = deploy["error"].as_str().unwrap();
    assert!(
        why.starts_with("srv_1's agent is 0.1.1, and the project's Dockerfile path needs 0.1.2"),
        "{why}"
    );
    let told = format!("/v1/hooks/{}/deliveries", hook["id"].as_str().unwrap());
    let (_, told) = authed(&app, Method::GET, &told, None).await;
    let events: Vec<_> = told.as_array().unwrap().iter().map(|delivery| &delivery["event"]).collect();
    assert_eq!(events, ["deploy.failed"], "it never started");
}

/// Weft installs over SSH alone, so a server it made in a cloud account is not sent to `weft servers install`, which
/// refuses it.
#[tokio::test]
async fn a_deploy_refused_for_an_old_agent_says_what_gets_a_newer_one_by_how_the_server_is_reached() {
    for connected in [false, true] {
        let state = state();
        let app = router(state.clone());
        if connected {
            let connection = ServerConnection {
                id: ServerId::parse("srv_1").unwrap(),
                team: TeamId::first(),
                target: SshTarget::parse("203.0.113.10", None, None).unwrap(),
                key: None,
                host_key: None,
                keep_key: false,
                key_mark: 0,
                created_at: Timestamp::from_millis(5),
            };
            state.servers.connect(connection, None).await.unwrap().unwrap();
        }
        let shop = json!({"name": "shop", "repo": "acme/shop"});
        authed(&app, Method::POST, "/v1/projects", Some(shop)).await;
        let path = json!({"dockerfile_path": "ci_cd/Dockerfile"});
        authed(&app, Method::PUT, "/v1/projects/shop", Some(path)).await;
        authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
        agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "version": "0.1.1"})).await;
        let deploy = deployed(&app).await;
        let why = deploy["error"].as_str().unwrap();
        for (command, for_connected) in [
            ("`weft servers rotate-key srv_1`", true),
            ("`weft servers install srv_1`", true),
            ("`weft servers create <provider>`", false),
            ("`weft servers drain srv_1`", false),
            ("`weft servers destroy srv_1`", false),
        ] {
            assert_eq!(why.contains(command), connected == for_connected, "{command}, {connected}: {why}");
        }
        assert!(why.ends_with("Then deploy again"), "{why}");
    }
}

#[tokio::test]
async fn an_agent_that_knows_what_a_deploy_asks_or_is_asked_nothing_new_builds_it() {
    let path = json!({"dockerfile_path": "ci_cd/Dockerfile"});
    for (setting, version) in [
        (path.clone(), json!("0.1.2")),
        (path.clone(), json!("0.1.10")),
        // One built from source, or that says no release, is not taken for an old one.
        (path.clone(), json!("0.0.0")),
        (path, Value::Null),
        (json!({"build_command": "make"}), json!("0.1.0")),
    ] {
        let app = deploying(setting.clone()).await;
        let hello = json!({"server": "srv_1", "version": version});
        let (_, claimed) = agent(&app, "/v1/agent/claim", hello).await;
        assert_eq!(claimed["job"]["work"]["build"], setting, "{version}");
    }
}

/// shop's production, deployed from a folder and live on srv_1, which has lost its data folder since; the team's bucket
/// is connected or not.
async fn a_folder_lost(with_a_bucket: bool) -> (State, Router) {
    let buckets = Arc::new(FakeBuckets::default());
    buckets.make("acme-weft", "AKIAACME", "s3cr3t-acme");
    let state = state().with_buckets(buckets);
    let app = router(state.clone());
    if with_a_bucket {
        let bucket = json!({"endpoint": "https://s3.eu-central-1.amazonaws.com", "region": "eu-central-1",
            "bucket": "acme-weft", "access_key_id": "AKIAACME", "secret_access_key": "s3cr3t-acme"});
        assert_eq!(authed(&app, Method::PUT, "/v1/storage", Some(bucket)).await.0, StatusCode::OK);
    }
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    // No commit in its report, as for every folder's deploy.
    let report = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
    let (status, said) = agent(&app, &report, json!({"server": "srv_1", "succeeded": true})).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    (state, app)
}

/// What srv_1 is handed as it says that it lacks shop's build, from an agent that `takes_folders` or one from before.
async fn asks_again(app: &Router, takes_folders: bool) -> Value {
    let shop = deployed(app).await;
    let (_, table) = call(app, Method::GET, "/v1/agent/routes?server=srv_1", None, Some(AGENT_TOKEN)).await;
    let route = table["routes"].as_array().unwrap().iter().find(|r| r["revision"] == shop["id"]).unwrap();
    let missing = json!([{"project": route["project"], "revision": shop["id"]}]);
    let mut hello = json!({"server": "srv_1", "version": "0.1.12", "folder": "fld_2", "missing": missing});
    if takes_folders {
        hello["takes_folders"] = json!(true);
    }
    agent(app, "/v1/agent/claim", hello).await.1
}

/// It would clone the branch, and run its tip as the deployment (decision 0096).
#[tokio::test]
async fn an_agent_that_would_clone_the_branch_is_never_handed_a_folders_build_again() {
    let (_, app) = a_folder_lost(true).await;
    assert_eq!(asks_again(&app, false).await, json!({}), "nothing is queued as it asks");
    let handed = asks_again(&app, true).await;
    let work = &handed["job"]["work"];
    assert_eq!((&work["again"], work.get("commit")), (&json!(true), None), "{handed}");
}

/// A server that goes back to the release before (decision 0069) finds the job it had asked for.
#[tokio::test]
async fn a_folders_rebuild_queued_before_its_agent_went_back_a_release_is_refused() {
    let (state, app) = a_folder_lost(true).await;
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let revision = state.deployments().list(&project.id).await.unwrap().production.unwrap();
    let (ours, on) = ([project.clone()], ServerId::parse("srv_1").unwrap());
    let queued =
        state.builds().rebuild(&ours, &project, &revision, &on, "fld_2", true).await.unwrap().unwrap();
    let before = json!({"server": "srv_1", "version": "0.1.12"});
    assert_eq!(agent(&app, "/v1/agent/claim", before).await.1, json!({}), "it is given nothing to clone");
    let job = state.jobs.get(&queued.id).await.unwrap().unwrap();
    let JobState::Failed { reason } = &job.lease.state else { panic!("{job:?}") };
    assert!(reason.starts_with("srv_1's agent is of a release that cannot take the build"), "{reason}");
    assert_eq!(deployed(&app).await["status"], "ready", "the deployment is as it was");
}

#[tokio::test]
async fn without_a_bucket_a_folders_build_is_asked_of_no_agent() {
    let (_, app) = a_folder_lost(false).await;
    assert_eq!(asks_again(&app, true).await, json!({}), "there is nowhere to take it from");
}

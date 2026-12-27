//! What a server is answered as it reports a build whose project went meanwhile.

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::super::tests::{agent, authed, state};

#[tokio::test]
async fn a_report_of_a_build_whose_project_was_deleted_as_it_ran_finds_nothing() {
    let app = super::super::router(state());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let path = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
    let (deleted, _) = authed(&app, Method::DELETE, "/v1/projects/shop", None).await;
    assert!(deleted.is_success(), "{deleted}");
    for succeeded in [true, false] {
        let (status, body) = agent(&app, &path, json!({"server": "srv_1", "succeeded": succeeded})).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    }
}

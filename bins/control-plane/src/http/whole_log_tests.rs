//! `logs.whole` (decision 0085): a link to each server that serves the project, with a grant its routers take.

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_crypto::Ed25519Check;
use weft_contracts::{LogGrant, WHOLE_LOG_GRANT_MS};
use weft_ports::SignatureCheck;

use super::tests::{AGENT_TOKEN, agent, authed, call, project_with_builds};

#[tokio::test]
async fn links_each_server_that_serves_the_project_on_its_production_host_for_five_minutes() {
    let (app, _) = project_with_builds(&[("main", true), ("feature/login", true)]).await;
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let (status, whole) = authed(&app, Method::GET, "/v1/projects/shop/logs/whole", None).await;
    assert_eq!(status, StatusCode::OK, "{whole}");
    let [link] = whole["links"].as_array().unwrap().as_slice() else { panic!("one link: {whole}") };
    assert_eq!(link["server"], "srv_1");
    let url = link["url"].as_str().unwrap();
    let grant = url.strip_prefix("https://shop.weft.test/.weft/logs?grant=").unwrap();
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let key = table["key"].as_str().unwrap().to_owned();
    let grant =
        LogGrant::decode(grant, |json, signature| Ed25519Check.verify(&key, json, signature)).unwrap();
    assert_eq!((grant.project.as_str(), grant.host.as_str()), ("prj_1", "shop.weft.test"));
    assert_eq!(grant.expires_at - grant.issued_at, WHOLE_LOG_GRANT_MS);
    assert_eq!(link["expires_at"], grant.expires_at);
}

#[tokio::test]
async fn links_no_server_before_one_serves_the_project_and_finds_no_project_it_lacks() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, whole) = authed(&app, Method::GET, "/v1/projects/shop/logs/whole", None).await;
    assert_eq!(whole, json!({"links": []}));
    let (status, _) = authed(&app, Method::GET, "/v1/projects/blog/logs/whole", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

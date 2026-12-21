//! `logs.whole` (decision 0085): a link to each server that serves the project, with a grant its routers take.

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_crypto::Ed25519Check;
use weft_contracts::{Kept, ROUTER_GRANT_MS, RouterGrant};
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
    let grant = url.strip_prefix("https://shop-1757ems0.weft.test/.weft/logs?grant=").unwrap();
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let key = table["key"].as_str().unwrap().to_owned();
    let grant =
        RouterGrant::decode(grant, Kept::Logs, |json, signature| Ed25519Check.verify(&key, json, signature))
            .unwrap();
    assert_eq!((grant.project.as_str(), grant.host.as_str()), ("prj_1", "shop-1757ems0.weft.test"));
    assert_eq!(grant.expires_at - grant.issued_at, ROUTER_GRANT_MS);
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

#[tokio::test]
async fn links_full_metrics_with_a_grant_for_metrics_alone() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let (status, full) = authed(&app, Method::GET, "/v1/projects/shop/metrics/full", None).await;
    assert_eq!(status, StatusCode::OK, "{full}");
    let [link] = full["links"].as_array().unwrap().as_slice() else { panic!("one link: {full}") };
    let url = link["url"].as_str().unwrap();
    let grant = url.strip_prefix("https://shop-1757ems0.weft.test/.weft/metrics?grant=").unwrap();
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let key = table["key"].as_str().unwrap().to_owned();
    let check =
        |kept| RouterGrant::decode(grant, kept, |json, signature| Ed25519Check.verify(&key, json, signature));
    assert_eq!(check(Kept::Metrics).map(|grant| grant.project), Some("prj_1".to_owned()));
    assert_eq!(check(Kept::Logs), None, "a metrics grant opens no whole log");
}

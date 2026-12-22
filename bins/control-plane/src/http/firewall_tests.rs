//! Each project's firewall, as the `firewall.*` operations change it and routers are told (decision 0056).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::TeamId;

use super::router;
use super::team_tests::member_of;
use super::tests::{AGENT_TOKEN, authed, call, project_with_builds, state};

#[tokio::test]
async fn hands_routers_a_projects_firewall_once_it_has_one_and_not_after_it_is_open_again() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    assert_eq!(table.get("firewalls"), None, "an open firewall is left out: {table}");
    let block = json!({"range": "198.51.100.7/24"});
    let (status, shown) = authed(&app, Method::POST, "/v1/projects/shop/firewall/block", Some(block)).await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    let limit = json!({"requests": "3", "per": "60"});
    let (_, shown) = authed(&app, Method::PUT, "/v1/projects/shop/firewall/limit", Some(limit)).await;
    let rules = json!([{"range": "198.51.100.0/24", "action": "block"}]);
    assert_eq!(
        shown,
        json!({"project": "shop", "rules": rules, "rate_limit": {"requests": 3, "per_seconds": 60}})
    );
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let firewalls = table["firewalls"].as_array().unwrap();
    assert_eq!(firewalls.len(), 1);
    assert!(firewalls[0]["project"].as_str().unwrap().starts_with("prj_"), "by id, as routes are");
    assert_eq!(firewalls[0]["rules"], rules);
    let gone = json!({"range": "198.51.100.0/24"});
    authed(&app, Method::POST, "/v1/projects/shop/firewall/remove", Some(gone)).await;
    let off = json!({"requests": "off"});
    let (_, shown) = authed(&app, Method::PUT, "/v1/projects/shop/firewall/limit", Some(off)).await;
    assert_eq!(shown, json!({"project": "shop", "rules": []}));
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    assert_eq!(table.get("firewalls"), None, "open again: {table}");
}

#[tokio::test]
async fn refuses_a_range_it_cannot_read_and_another_teams_project() {
    let state = state();
    let app = router(state.clone());
    let ours = member_of(&state, TeamId::first().as_str(), "octocat").await;
    let theirs = member_of(&state, "team_other", "hubot").await;
    let blog = json!({"name": "blog", "repo": "other/blog"});
    let (status, made) = call(&app, Method::POST, "/v1/projects", Some(blog), Some(&theirs)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    for (range, status, code) in [
        ("203.0.113.7/33", StatusCode::BAD_REQUEST, "invalid_input"),
        ("203.0.113.0/24", StatusCode::NOT_FOUND, "not_found"),
    ] {
        let block = json!({"range": range});
        let path = "/v1/projects/blog/firewall/block";
        let (answered, refused) = call(&app, Method::POST, path, Some(block), Some(&ours)).await;
        assert_eq!((answered, refused["code"].as_str()), (status, Some(code)), "{range}: {refused}");
    }
    let path = "/v1/projects/blog/firewall";
    let (status, missing) = call(&app, Method::GET, path, None, Some(&ours)).await;
    assert_eq!((status, missing["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    let (_, shown) = call(&app, Method::GET, path, None, Some(&theirs)).await;
    assert_eq!(shown["rules"], Value::Array(Vec::new()), "nothing changed");
}

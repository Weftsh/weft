//! When each project's apps freeze, as `projects.update` sets it and routers are told (decision 0051).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::tests::{AGENT_TOKEN, authed, call, project_with_builds};

/// Each host in the routing table, with when its app freezes.
fn freezes(table: &Value) -> Vec<(String, Option<u64>)> {
    let routes = table["routes"].as_array().unwrap();
    routes
        .iter()
        .map(|r| (r["host"].as_str().unwrap().to_owned(), r["freeze_after_seconds"].as_u64()))
        .collect()
}

#[tokio::test]
async fn tells_routers_when_each_environment_freezes_and_custom_domains_freeze_with_production() {
    let (app, _) = project_with_builds(&[("main", true), ("feature/login", true)]).await;
    let added = json!({"domain": "shop.example.com"});
    let (status, _) = authed(&app, Method::POST, "/v1/projects/shop/domains", Some(added)).await;
    assert_eq!(status, StatusCode::CREATED);
    let change = json!({"freeze_previews": "never", "freeze_production": "30"});
    let (status, shop) = authed(&app, Method::PUT, "/v1/projects/shop", Some(change)).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(
        shop["freeze"],
        json!({"previews": "never", "production": "30", "production_after_minutes": 30,
               "default_previews_after_minutes": 15})
    );
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let expected = [
        ("shop-1757ems0.weft.test", Some(1800)),
        ("feature-login--shop-1757ems0.preview.test", None),
        // Production's own build, at its branch's preview name: one process, so production's policy holds.
        ("main--shop-1757ems0.preview.test", Some(1800)),
        // A custom domain with no limit would keep production on: the router freezes an app only when every
        // host it answers on lets it.
        ("shop.example.com", Some(1800)),
    ];
    let expected: Vec<(String, Option<u64>)> = expected.iter().map(|(h, s)| ((*h).to_owned(), *s)).collect();
    assert_eq!(freezes(&table), expected);
}

#[tokio::test]
async fn turns_branch_previews_off_and_on_again() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["branch_previews_enabled"], true);

    let (status, shop) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"branch_previews_enabled": "off"}))).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["branch_previews_enabled"], false);

    let (status, refused) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"branch_previews_enabled": "maybe"})))
            .await;
    assert_eq!(
        (status, refused["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_input")),
        "{refused}"
    );
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["branch_previews_enabled"], false, "a bad value leaves it as it was");

    let (status, shop) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"branch_previews_enabled": "on"}))).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["branch_previews_enabled"], true);
}

#[tokio::test]
async fn turns_auto_deploy_off_and_on_again() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["auto_deploy"], true);

    let (status, shop) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"auto_deploy": "off"}))).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["auto_deploy"], false);

    let (status, refused) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"auto_deploy": "maybe"}))).await;
    assert_eq!(
        (status, refused["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_input")),
        "{refused}"
    );
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["auto_deploy"], false, "a bad value leaves it as it was");

    // A deploy someone asks for still starts when auto-deploy is off.
    let (status, started) =
        authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(json!({"branch": "main"}))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    assert_eq!(started["branch"], "main");

    let (status, shop) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"auto_deploy": "on"}))).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["auto_deploy"], true);
}

#[tokio::test]
async fn turns_worker_only_on_and_off_again() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert!(shop.get("worker_only").is_none(), "false is omitted on the wire: {shop}");

    let (status, shop) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"worker_only": "on"}))).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["worker_only"], true);

    let (status, refused) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"worker_only": "maybe"}))).await;
    assert_eq!(
        (status, refused["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_input")),
        "{refused}"
    );

    let (status, shop) =
        authed(&app, Method::PUT, "/v1/projects/shop", Some(json!({"worker_only": "off"}))).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert!(shop.get("worker_only").is_none(), "{shop}");
}

#[tokio::test]
async fn refuses_a_freeze_it_cannot_read_and_moves_nothing() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let change = json!({"root_directory": "web", "freeze_previews": "0"});
    let (status, refused) = authed(&app, Method::PUT, "/v1/projects/shop", Some(change)).await;
    assert_eq!(
        (status, refused["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_input")),
        "{refused}"
    );
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["root_directory"], Value::Null, "the root directory did not move either");
    assert_eq!(shop["freeze"], left_to_weft());
}

/// A project's freeze as it is made: previews after the platform's 15 minutes, production on.
pub(super) fn left_to_weft() -> Value {
    json!({"previews": "default", "production": "default", "previews_after_minutes": 15,
           "default_previews_after_minutes": 15})
}

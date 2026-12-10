//! A team's private networks, as the `networks.*` operations make and change them, and `access.private`
//! (decision 0167).

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_domain::TeamId;

use super::router;
use super::tests::{authed, call, state};

#[tokio::test]
async fn makes_a_network_puts_projects_in_it_and_takes_them_out() {
    let app = router(state());
    for name in ["web", "api"] {
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": name, "repo": "acme/shop"}))).await;
    }
    let (status, made) = authed(&app, Method::POST, "/v1/networks", Some(json!({"name": "shop"}))).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made, json!({"name": "shop", "projects": [], "previews_reach_production": false}));
    for project in ["web", "api"] {
        let (status, _) =
            authed(&app, Method::POST, "/v1/networks/shop/projects", Some(json!({"project": project}))).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (_, shown) = authed(&app, Method::GET, "/v1/networks/shop", None).await;
    assert_eq!(shown["projects"], json!(["api", "web"]), "by name, in order");
    let on = json!({"state": "on"});
    let (_, changed) =
        authed(&app, Method::PUT, "/v1/networks/shop/previews-reach-production", Some(on)).await;
    assert_eq!(changed["previews_reach_production"], true);
    let (status, left) = authed(&app, Method::DELETE, "/v1/networks/shop/projects/web", None).await;
    assert_eq!((status, &left["projects"]), (StatusCode::OK, &json!(["api"])));
    let (_, listed) = authed(&app, Method::GET, "/v1/networks", None).await;
    assert_eq!(listed, json!([{"name": "shop", "projects": ["api"], "previews_reach_production": true}]));
    let (_, gone) = authed(&app, Method::DELETE, "/v1/networks/shop", None).await;
    assert_eq!(gone, json!({"network": "shop", "deleted": true}));
    let (_, again) = authed(&app, Method::DELETE, "/v1/networks/shop", None).await;
    assert_eq!(again, json!({"network": "shop", "deleted": false}));
}

#[tokio::test]
async fn says_what_it_cannot_find_or_make() {
    let app = router(state());
    let (status, refused) = authed(&app, Method::POST, "/v1/networks", Some(json!({"name": "Shop!"}))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_input")));
    authed(&app, Method::POST, "/v1/networks", Some(json!({"name": "shop"}))).await;
    let (status, taken) = authed(&app, Method::POST, "/v1/networks", Some(json!({"name": "shop"}))).await;
    assert_eq!((status, taken["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));
    let blog = json!({"project": "blog"});
    let (status, missing) = authed(&app, Method::POST, "/v1/networks/shop/projects", Some(blog)).await;
    assert_eq!(
        (status, missing["message"].as_str()),
        (StatusCode::NOT_FOUND, Some("the team has no project named blog"))
    );
    let (status, _) = authed(&app, Method::GET, "/v1/networks/cart", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let maybe = json!({"state": "maybe"});
    let (status, _) =
        authed(&app, Method::PUT, "/v1/networks/shop/previews-reach-production", Some(maybe)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// The attack: an agent token, even one for a project the network would hold, changing what reaches what.
#[tokio::test]
async fn refuses_networks_to_an_agent_token() {
    let app = router(state());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "web", "repo": "acme/shop"}))).await;
    let made = json!({"name": "claude", "project": "web"});
    let (_, made) = authed(&app, Method::POST, "/v1/tokens", Some(made)).await;
    let agent = made["token"].as_str().unwrap().to_owned();
    let operations = [
        (Method::GET, "/v1/networks", None),
        (Method::POST, "/v1/networks", Some(json!({"name": "shop"}))),
        (Method::POST, "/v1/networks/shop/projects", Some(json!({"project": "web"}))),
        (Method::DELETE, "/v1/networks/shop", None),
    ];
    for (method, path, body) in operations {
        let (status, refused) = call(&app, method.clone(), path, body, Some(&agent)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {refused}");
    }
    let (_, listed) = authed(&app, Method::GET, "/v1/networks", None).await;
    assert_eq!(listed, json!([]), "nothing made");
}

#[tokio::test]
async fn makes_a_project_private_only_without_custom_domains_and_then_gives_it_none() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "api", "repo": "acme/api"}))).await;
    let domain = json!({"domain": "api.example.com"});
    authed(&app, Method::POST, "/v1/projects/api/domains", Some(domain.clone())).await;
    let on = json!({"private": "on"});
    let (status, refused) =
        authed(&app, Method::PUT, "/v1/projects/api/access/private", Some(on.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(
        refused["message"],
        "api answers on api.example.com: remove its custom domains first, as a private project has no public address"
    );
    authed(&app, Method::DELETE, "/v1/projects/api/domains/api.example.com", None).await;
    let (status, made) = authed(&app, Method::PUT, "/v1/projects/api/access/private", Some(on)).await;
    assert_eq!((status, &made["private"]), (StatusCode::OK, &json!(true)), "{made}");
    let project = state.projects().get(&TeamId::first(), "api").await.unwrap();
    assert!(project.access.private, "kept");
    let (status, refused) = authed(&app, Method::POST, "/v1/projects/api/domains", Some(domain)).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));
    assert_eq!(refused["message"], "api is private: it has no public address, so it can have no domain");
    let off = json!({"private": "off"});
    let (_, open) = authed(&app, Method::PUT, "/v1/projects/api/access/private", Some(off)).await;
    assert_eq!(open["private"], false);
}

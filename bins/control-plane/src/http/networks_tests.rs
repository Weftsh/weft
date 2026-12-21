//! A team's private networks, as the `networks.*` operations make and change them, and `access.private`
//! (decision 0167).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::TeamId;

use super::router;
use super::tests::{AGENT_TOKEN, authed, call, state};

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

/// Two projects, `web` and `api`, each with production built from `main`.
async fn two_live_projects() -> axum::Router {
    let state = state();
    let app = router(state.clone());
    for name in ["web", "api"] {
        let made = json!({"name": name, "repo": format!("acme/{name}")});
        authed(&app, Method::POST, "/v1/projects", Some(made)).await;
        let path = format!("/v1/projects/{name}/deployments");
        let (_, started) = authed(&app, Method::POST, &path, Some(json!({"branch": "main"}))).await;
        let project = state.projects().get(&TeamId::first(), name).await.unwrap();
        let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let ready = weft_domain::BuildEnd::Ready;
        state.deployments().finish(&project.id, &id, ready, Vec::new(), None, None).await.unwrap();
    }
    app
}

fn hosts(routes: &Value) -> Vec<&str> {
    routes
        .as_array()
        .map_or_else(Vec::new, |routes| routes.iter().filter_map(|r| r["host"].as_str()).collect())
}

/// A private project's routes are kept apart, where a router matches no visitor's request, and the team's networks
/// come with the apps in them, for routers to serve calls between them; a team with no network is sent nothing of
/// either.
#[tokio::test]
async fn hands_routers_a_private_projects_routes_apart_with_the_networks_that_reach_it() {
    let app = two_live_projects().await;
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    assert_eq!((table.get("calls"), table.get("private")), (None, None), "{table}");
    authed(&app, Method::POST, "/v1/networks", Some(json!({"name": "shop"}))).await;
    for project in ["web", "api"] {
        authed(&app, Method::POST, "/v1/networks/shop/projects", Some(json!({"project": project}))).await;
    }
    let on = json!({"private": "on"});
    let (status, _) = authed(&app, Method::PUT, "/v1/projects/api/access/private", Some(on)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let routes = hosts(&table["routes"]);
    assert_eq!(routes.len(), 2, "{table}");
    assert!(routes.iter().any(|h| h.starts_with("web-") && h.ends_with(".weft.test")), "{table}");
    assert!(routes.iter().any(|h| h.starts_with("main--web-") && h.ends_with(".preview.test")), "{table}");
    let private = hosts(&table["private"]);
    assert_eq!(private.len(), 2, "{table}");
    assert!(private.iter().any(|h| h.starts_with("api-") && h.ends_with(".weft.test")), "{table}");
    assert!(private.iter().any(|h| h.starts_with("main--api-") && h.ends_with(".preview.test")), "{table}");
    let calls = &table["calls"];
    let mut projects: Vec<&str> =
        calls["projects"].as_array().unwrap().iter().filter_map(|project| project["name"].as_str()).collect();
    projects.sort_unstable();
    assert_eq!(projects, ["api", "web"], "every project, by name, for each app's hosts file");
    assert_eq!(calls["team"], "team_default", "the team, for the router to sign its callers: {calls}");
    assert_eq!(calls["networks"].as_array().unwrap().len(), 1);
    assert_eq!(calls["networks"][0]["projects"].as_array().unwrap().len(), 2, "by id: {calls}");
    let apps: Vec<(&str, &str)> = calls["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|app| (app["name"].as_str().unwrap(), app["host"].as_str().unwrap()))
        .collect();
    assert_eq!(apps.len(), 2, "production's one process each: {calls}");
    assert!(
        apps.iter().any(|(n, h)| *n == "api" && h.starts_with("api-") && h.ends_with(".weft.test"))
            && apps.iter().any(|(n, h)| *n == "web" && h.starts_with("web-") && h.ends_with(".weft.test")),
        "{apps:?}"
    );
}

/// A server whose agent said where it is and its router's key is listed for calls from the team's other servers,
/// once an app in a network runs there.
#[tokio::test]
async fn lists_the_server_an_app_in_a_network_runs_on_with_its_routers_key() {
    let state = state();
    let app = router(state.clone());
    let key = format!("ed25519:{}", "0f".repeat(32));
    let hello = json!({"server": "srv_1", "memory_mb": 4096, "address": "203.0.113.7", "router_key": key});
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "web", "repo": "acme/web"}))).await;
    let deploy = json!({"branch": "main"});
    let (_, started) = authed(&app, Method::POST, "/v1/projects/web/deployments", Some(deploy)).await;
    // The server that claims the build is where the app is placed.
    let (status, claimed) = call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let project = state.projects().get(&TeamId::first(), "web").await.unwrap();
    let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
    let ready = weft_domain::BuildEnd::Ready;
    state.deployments().finish(&project.id, &id, ready, Vec::new(), None, None).await.unwrap();
    authed(&app, Method::POST, "/v1/networks", Some(json!({"name": "shop"}))).await;
    authed(&app, Method::POST, "/v1/networks/shop/projects", Some(json!({"project": "web"}))).await;
    let asked = "/v1/agent/routes?server=srv_1";
    let (_, table) = call(&app, Method::GET, asked, None, Some(AGENT_TOKEN)).await;
    let servers = &table["calls"]["servers"];
    assert_eq!(servers, &json!([{"id": "srv_1", "address": "203.0.113.7", "router_key": key}]), "{table}");
}

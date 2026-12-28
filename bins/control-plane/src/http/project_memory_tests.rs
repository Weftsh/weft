use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::failover::cutoff;
use weft_domain::{ServerId, Spread, SpreadPhase, TeamId};
use weft_ports::{Clock as _, SpreadStore as _};

use super::super::router;
use super::super::tests::{AGENT_TOKEN, State, agent, authed, call, state};

const SHOP: &str = "/v1/projects/shop";

/// `shop` is live on `srv_1`, which has 2048 MB and an agent that takes figures or does not.
async fn shop_is_live(takes_memory: bool) -> (Router, State) {
    let state = state();
    let app = router(state.clone());
    let project = json!({"name": "shop", "repo": "acme/shop"});
    authed(&app, Method::POST, "/v1/projects", Some(project)).await;
    deploy(&app, takes_memory).await;
    (app, state)
}

async fn deploy(app: &Router, takes_memory: bool) {
    authed(app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let hello = json!({"server": "srv_1", "memory_mb": 2048, "takes_memory": takes_memory});
    let (_, claimed) = agent(app, "/v1/agent/claim", hello).await;
    let job = claimed["job"]["id"].as_str().unwrap_or_else(|| panic!("no deploy was handed out: {claimed}"));
    let ready = json!({"server": "srv_1", "succeeded": true, "commit": "a".repeat(40)});
    let (status, _) = agent(app, &format!("/v1/agent/jobs/{job}/report"), ready).await;
    assert_eq!(status, StatusCode::OK);
}

async fn update(app: &Router, change: Value) -> (StatusCode, Value) {
    authed(app, Method::PUT, SHOP, Some(change)).await
}

async fn shown(app: &Router) -> Value {
    let (status, shop) = authed(app, Method::GET, SHOP, None).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    shop
}

/// What is set aside on `srv_1`, and all that its router and agent are told of its apps.
async fn on_the_server(app: &Router) -> (Value, Value) {
    let (_, servers) = authed(app, Method::GET, "/v1/servers", None).await;
    let (status, table) =
        call(app, Method::GET, "/v1/agent/routes?server=srv_1", None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{table}");
    assert!(!table["routes"].as_array().unwrap().is_empty(), "shop is routed: {table}");
    (servers[0].clone(), table)
}

#[tokio::test]
async fn an_update_alone_changes_nothing_that_is_set_aside_and_no_route_and_the_next_deploy_does() {
    let (app, _) = shop_is_live(true).await;
    let before = on_the_server(&app).await;
    let (status, shop) = update(&app, json!({"memory_production": "1024", "memory_previews": "128"})).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    let production = json!({"setting": "1024", "next_deploy_mb": 1024, "now_mb": 512});
    let previews = json!({"setting": "128", "next_deploy_mb": 128});
    assert_eq!(shop["memory"], json!({"production": production, "previews": previews}));
    assert_eq!(on_the_server(&app).await, before);
    deploy(&app, true).await;
    let production = json!({"setting": "1024", "next_deploy_mb": 1024, "now_mb": 1024});
    assert_eq!(shown(&app).await["memory"], json!({"production": production, "previews": previews}));
    assert_ne!(on_the_server(&app).await, before);
}

#[tokio::test]
async fn a_field_names_the_server_whose_agent_holds_the_app_to_the_default() {
    let (app, _) = shop_is_live(false).await;
    let (_, shop) = update(&app, json!({"memory_production": "128"})).await;
    let older = json!({"setting": "128", "next_deploy_mb": 512, "now_mb": 512, "older_agent": "srv_1"});
    assert_eq!(shop["memory"]["production"], older);
}

#[tokio::test]
async fn a_field_names_the_server_a_spread_goes_on_with_more_on_and_another_says_how_much() {
    let (app, state) = shop_is_live(true).await;
    agent(&app, "/v1/agent/claim", json!({"server": "srv_2", "memory_mb": 2048, "takes_memory": false}))
        .await;
    let team = TeamId::first();
    let now = state.clock.now();
    let spread = Spread {
        project: state.projects().get(&team, "shop").await.unwrap().id,
        team,
        server: ServerId::parse("srv_2").unwrap(),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: now,
        left_at: None,
    };
    assert!(state.servers.spread(spread, cutoff(now)).await.unwrap(), "the store refused the spread");
    let (_, shop) = update(&app, json!({"memory_production": "128"})).await;
    let production = |now_mb: u64| {
        json!({"setting": "128", "next_deploy_mb": 128, "now_mb": now_mb, "older_agent": "srv_2",
            "older_agent_mb": 512})
    };
    assert_eq!(shop["memory"]["production"], production(512));
    deploy(&app, true).await;
    assert_eq!(shown(&app).await["memory"]["production"], production(128));
}

#[tokio::test]
async fn what_is_refused_changes_nothing_else_of_the_request() {
    let (app, _) = shop_is_live(true).await;
    let before = shown(&app).await;
    let not_an_amount = |said: &str| {
        format!(
            "`{said}` is not an amount of memory Weft gives an app: a whole number of megabytes from 128 to 65536, or \
             `default`"
        )
    };
    let too_much =
        "8192 MB is more than any of your servers has (the largest, srv_1, has 2048 MB)".to_owned();
    for (field, said, words) in [
        ("memory_production", "64", not_an_amount("64")),
        ("memory_production", "128.5", not_an_amount("128.5")),
        ("memory_previews", "1GB", not_an_amount("1GB")),
        ("memory_production", "8192", too_much.clone()),
        ("memory_previews", "8192", too_much),
    ] {
        let mut change = json!({"root_directory": "web", "production_branch": "release", "freeze_previews": "5",
            "build_command": "make", "auto_deploy": "off", "uptime_alerts_enabled": "off",
            "memory_production": "256", "memory_previews": "256"});
        change[field] = json!(said);
        let (status, refused) = update(&app, change).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
        assert_eq!((&refused["code"], &refused["message"]), (&json!("invalid_input"), &json!(words)));
        assert_eq!(shown(&app).await, before, "{field} {said}");
    }
}

#[tokio::test]
async fn a_project_the_team_does_not_have_is_not_found_whatever_is_asked_of_it() {
    let (app, _) = shop_is_live(true).await;
    let change = json!({"memory_production": "8192"});
    let (status, refused) = authed(&app, Method::PUT, "/v1/projects/nope", Some(change)).await;
    assert_eq!((status, &refused["message"]), (StatusCode::NOT_FOUND, &json!("no project called nope")));
}

#[tokio::test]
async fn the_activity_log_names_both_figures_before_and_after() {
    let (app, _) = shop_is_live(true).await;
    let newest = async || {
        let (_, log) = authed(&app, Method::GET, "/v1/activity", None).await;
        log[0].clone()
    };
    update(&app, json!({"memory_production": "128"})).await;
    let entry = newest().await;
    assert_eq!(entry["what"], "projects.update /v1/projects/shop");
    let words = "memory was production 512 MB (default), previews 256 MB (default); now production 128 MB, previews \
                 256 MB (default)";
    assert_eq!(entry["why"], words);
    update(&app, json!({"memory_production": "128", "freeze_previews": "5"})).await;
    assert_ne!(newest().await["why"], words, "nothing was changed of its memory");
}

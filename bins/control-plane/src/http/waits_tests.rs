//! What a deploy waits behind, as the API says it, and to whom.

use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::{Extension, Router};
use serde_json::{Value, json};
use weft_domain::{Caller, GitHubLogin, Project, Readable, RevisionId, TeamId};

use super::super::scope_attack_tests::agent_token;
use super::super::tests::{TOKEN, agent, authed, call, state};
use super::super::{deployments, router};

const NAMED: &str = "srv_1 is building blog, and this build is next in line";
const UNNAMED: &str = "srv_1 is building another app, and this build is next in line";

/// `srv_1` is building `blog`, and a deploy of `shop` waits for it.
async fn shop_waits_behind_blog() -> (Router, crate::http::tests::State) {
    let state = state();
    let app = router(state.clone());
    for name in ["shop", "blog"] {
        let project = json!({"name": name, "repo": format!("acme/{name}")});
        authed(&app, Method::POST, "/v1/projects", Some(project)).await;
    }
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "memory_mb": 4096})).await;
    authed(&app, Method::POST, "/v1/projects/blog/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "memory_mb": 4096})).await;
    assert_eq!(claimed["job"]["work"]["repo"], "acme/blog", "{claimed}");
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    (app, state)
}

async fn shops(app: &Router, token: &str) -> Value {
    let (status, list) = call(app, Method::GET, "/v1/projects/shop/deployments", None, Some(token)).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    list[0].clone()
}

#[tokio::test]
async fn a_deploy_says_what_it_waits_behind_in_its_list_its_timeline_and_the_list_of_projects() {
    let (app, _) = shop_waits_behind_blog().await;
    let shop = shops(&app, TOKEN).await;
    assert_eq!(shop["waits"], NAMED);
    assert_eq!(shop["timeline"]["steps"][0]["sub_status"], NAMED, "{shop}");
    let (_, projects) = authed(&app, Method::GET, "/v1/projects", None).await;
    let of = |name: &str| projects.as_array().unwrap().iter().find(|p| p["name"] == name).unwrap().clone();
    assert_eq!(of("shop")["newest"]["waits"], NAMED);
    assert_eq!(of("blog")["newest"].get("waits"), None, "it is being built");
}

#[tokio::test]
async fn an_agent_token_that_reaches_one_project_is_not_told_the_name_of_another() {
    let (app, _) = shop_waits_behind_blog().await;
    let token = agent_token(&app, "previews").await;
    let shop = shops(&app, &token).await;
    assert_eq!(shop["waits"], UNNAMED);
    assert!(!shop.to_string().contains("blog"), "{shop}");
}

#[tokio::test]
async fn a_client_let_in_to_read_some_projects_is_not_told_the_name_of_another() {
    let (_, state) = shop_waits_behind_blog().await;
    let team = TeamId::first();
    let shop = state.projects().get(&team, "shop").await.unwrap();
    let blog = state.projects().get(&team, "blog").await.unwrap();
    let said_to = async |reads: Readable| {
        let of = GitHubLogin::parse("octocat").unwrap();
        let caller = Caller::Reader { id: "tok_1".to_owned(), client: "Claude".to_owned(), of, reads };
        let (state, team) = (State(state.clone()), super::super::Team(team.clone()));
        let read = deployments::list(state, team, Extension(caller), Path("shop".to_owned())).await;
        read.ok().unwrap().0.remove(0).waits.unwrap()
    };
    let these = |projects: &[&Project]| Readable::these(projects.iter().map(|p| p.id.clone()).collect());
    assert_eq!(said_to(these(&[&shop]).unwrap()).await, UNNAMED);
    assert_eq!(said_to(these(&[&shop, &blog]).unwrap()).await, NAMED);
    assert_eq!(said_to(Readable::Every).await, NAMED);
}

/// A preview somebody promotes is built for production from the preview's branch: it goes where production does.
#[tokio::test]
async fn a_promoted_preview_waits_for_productions_server() {
    let (app, state) = shop_waits_behind_blog().await;
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let labels = weft_domain::ServerLabel::parse_set("prod").unwrap();
    let server = weft_domain::ServerId::parse("srv_1").unwrap();
    weft_ports::ServerStore::label(&*state.servers, &shop.team, &server, labels).await.unwrap();
    let branch = Some(json!({"branch": "feature/new", "commit": "a".repeat(40)}));
    let (_, preview) = authed(&app, Method::POST, "/v1/projects/shop/deployments", branch).await;
    let waits = shops(&app, TOKEN).await["waits"].clone();
    assert_eq!(waits, "no server has the label `preview`: label a server, or connect one");
    let id = RevisionId::parse(preview["id"].as_str().unwrap()).unwrap();
    let ready = weft_domain::BuildEnd::Ready;
    state.deployments().finish(&shop.id, &id, ready, Vec::new(), None, None).await.unwrap();
    let promote = format!("/v1/projects/shop/deployments/{id}/promote");
    let (status, promoted) = authed(&app, Method::POST, &promote, None).await;
    assert_eq!(status, StatusCode::OK, "{promoted}");
    let words = "srv_1 is building blog, and 1 more build comes before this one";
    assert_eq!(shops(&app, TOKEN).await["waits"], words);
}

#[path = "waits_too_large_tests.rs"]
mod too_large;

/// `shop` is live on `srv_1`, which has 688 MB left beside the 512 it set aside for it, and its project says 2048.
async fn shop_wants_more_than_its_server_has() -> (Router, crate::http::tests::State) {
    shop_wants_more_on(state()).await
}

async fn shop_wants_more_on(state: crate::http::tests::State) -> (Router, crate::http::tests::State) {
    let app = router(state.clone());
    let project = json!({"name": "shop", "repo": "acme/shop"});
    authed(&app, Method::POST, "/v1/projects", Some(project)).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let hello = json!({"server": "srv_1", "memory_mb": 1200, "takes_memory": true});
    let (_, claimed) = agent(&app, "/v1/agent/claim", hello).await;
    let job = claimed["job"]["id"].as_str().unwrap();
    let ready = json!({"server": "srv_1", "succeeded": true, "commit": "a".repeat(40)});
    let (status, _) = agent(&app, &format!("/v1/agent/jobs/{job}/report"), ready).await;
    assert_eq!(status, StatusCode::OK);
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let mut more = |settings: &mut weft_ports::Settings| {
        settings.memory.production = weft_domain::MemoryFigure::parse("2048").unwrap();
        true
    };
    weft_ports::ProjectStore::change_settings(&*state.projects, &shop.id, &mut more).await.unwrap();
    (app, state)
}

#[tokio::test]
async fn a_deploy_its_apps_server_has_no_memory_for_says_so_wherever_waits_is_shown() {
    const SHORT: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB, and no other server takes \
                         it: lower its memory, or connect a server";
    let (app, _) = shop_wants_more_than_its_server_has().await;
    let deploys = "/v1/projects/shop/deployments";
    let (_, plan) = authed(&app, Method::POST, deploys, Some(json!({"dry_run": true}))).await;
    assert_eq!((&plan["waits"], plan.get("server")), (&json!(SHORT), None), "{plan}");
    authed(&app, Method::POST, deploys, None).await;
    let shop = shops(&app, TOKEN).await;
    assert_eq!(shop["waits"], SHORT);
    assert_eq!(shop["timeline"]["steps"][0]["sub_status"], SHORT, "{shop}");
    let (_, projects) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert_eq!(projects[0]["newest"]["waits"], SHORT, "{projects}");
}

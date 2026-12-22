//! The adapter against a stand-in for Vercel's API, answering as its documentation says: no test reaches
//! Vercel.

use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};

use super::*;

fn allowed(headers: &HeaderMap) -> Result<(), StatusCode> {
    match headers.get("authorization").and_then(|v| v.to_str().ok()) {
        Some("Bearer vercel-token") => Ok(()),
        _ => Err(StatusCode::FORBIDDEN),
    }
}

async fn project(headers: HeaderMap, Path(name): Path<String>) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    if name != "storefront" {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({
        "id": "prj_abc", "name": "storefront", "rootDirectory": "apps/web", "framework": null,
        "buildCommand": "pnpm build:web", "installCommand": null,
        "link": { "type": "github", "org": "acme", "repo": "storefront", "repoId": 1 }
    })))
}

async fn env(headers: HeaderMap, Path(name): Path<String>) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    if name != "storefront" {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({ "envs": [
        { "key": "DATABASE_URL", "value": "postgres://db.internal/shop", "target": ["production"], "type": "encrypted" },
        { "key": "API_URL", "value": "https://staging.example.com", "target": ["preview", "development"], "type": "plain" },
        { "key": "STRIPE_KEY", "value": "", "target": ["production", "preview"], "type": "sensitive" },
        { "key": "VERCEL_URL", "value": "x", "target": "production", "type": "system" }
    ]})))
}

async fn domains(headers: HeaderMap, Path(name): Path<String>) -> Result<Json<Value>, StatusCode> {
    allowed(&headers)?;
    if name != "storefront" {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({ "domains": [
        { "name": "storefront.com", "gitBranch": null },
        { "name": "storefront.vercel.app" },
        { "name": "staging.storefront.com", "gitBranch": "staging" }
    ]})))
}

async fn make() -> (VercelApi, ()) {
    let app = Router::new()
        .route("/v9/projects/{name}", get(project))
        .route("/v10/projects/{name}/env", get(env))
        .route("/v9/projects/{name}/domains", get(domains));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (VercelApi::at(&base), ())
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::importer_contract!(async make(), run);

#[test]
fn reads_dashboard_settings_and_branch_domains_and_leaves_out_system_variables() {
    run(async {
        let (api, ()) = make().await;
        let project = api.read("vercel-token", Some("team_x"), "storefront").await.unwrap();
        assert_eq!(project.settings, [("buildCommand".to_owned(), "pnpm build:web".to_owned())]);
        assert_eq!(project.branch_domains, ["staging.storefront.com"]);
        assert!(project.variables.iter().all(|v| v.name != "VERCEL_URL"));
    });
}

#[test]
fn says_vercel_is_unreachable_rather_than_that_the_token_is_wrong() {
    let answer = run(VercelApi::at("http://127.0.0.1:1").read("vercel-token", None, "storefront"));
    assert!(matches!(answer, Err(ImportError::Unavailable(_))), "{answer:?}");
}

#[test]
fn never_follows_a_redirect_off_its_api() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        assert!(VercelApi::at(&vendor.url).read("the-teams-token", None, "shop").await.is_err());
        vendor.assert_nothing_followed();
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        assert!(VercelApi::at(&vendor.url).read("the-teams-token", None, "shop").await.is_err());
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}

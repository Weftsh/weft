//! Each build and app is given a key of its own, `WEFT_TOKEN` (decision 0057), which names its team, project and
//! environment: what it is given, and the attacks its holder could try.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::router;
use super::tests::{TOKEN, call, state};

/// The variables the build of `branch` of `shop` is handed when a server claims it.
pub(super) async fn claimed_env(branch: &str) -> (axum::Router, Value) {
    claimed_env_in(state(), branch).await
}

/// The same, on `state`.
pub(super) async fn claimed_env_in(state: super::tests::State, branch: &str) -> (axum::Router, Value) {
    claimed_env_with(state, branch, &[]).await
}

/// The same, once `shop` has `variables`: each a name, a value and the environments it is for.
pub(super) async fn claimed_env_with(
    state: super::tests::State,
    branch: &str,
    variables: &[(&str, &str, &str)],
) -> (axum::Router, Value) {
    let app = router(state.clone());
    let project = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
    for (name, value, environments) in variables {
        let set = json!({"value": value, "environments": environments});
        let path = format!("/v1/projects/shop/env/{name}");
        let (status, answer) = call(&app, Method::PUT, &path, Some(set), Some(TOKEN)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    let deploy = json!({"branch": branch});
    call(&app, Method::POST, "/v1/projects/shop/deployments", Some(deploy), Some(TOKEN)).await;
    let key = ServerKeys { auth: state.server_keys.as_ref() }
        .issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let claim = json!({"server": "srv_1"});
    let (_, claimed) = call(&app, Method::POST, "/v1/agent/claim", Some(claim), Some(&key)).await;
    (app, claimed["job"]["work"]["env"].clone())
}

pub(super) fn key_in(env: &Value) -> String {
    env["WEFT_TOKEN"].as_str().expect("every build is given WEFT_TOKEN").to_owned()
}

#[tokio::test]
async fn gives_each_build_its_apps_key_where_the_api_is_and_its_projects_name() {
    let (_, production) = claimed_env("main").await;
    assert_eq!(production["WEFT_API_URL"], "http://cp.weft.test", "the control plane's public address");
    assert_eq!(production["WEFT_PROJECT"], "shop");
    let key = key_in(&production);
    assert!(key.starts_with("wak1.team_default.shop.production."), "production's own key: {key}");
    let (_, preview) = claimed_env("feature/login").await;
    assert!(key_in(&preview).starts_with("wak1.team_default.shop.preview."), "a preview's is its own");
}

#[tokio::test]
async fn tells_whoever_holds_an_apps_key_why_it_may_not_do_what_a_persons_token_may() {
    let (app, env) = claimed_env("main").await;
    let key = key_in(&env);
    for (method, path) in [
        (Method::GET, "/v1/me"),
        (Method::GET, "/v1/projects"),
        (Method::GET, "/v1/projects/shop"),
        (Method::POST, "/v1/projects/shop/deployments"),
        (Method::GET, "/v1/projects/shop/env/values/production"),
        (Method::GET, "/v1/tokens"),
    ] {
        let (status, refused) = call(&app, method.clone(), path, None, Some(&key)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {refused}");
        let message = refused["message"].as_str().unwrap_or_default();
        assert!(message.contains("WEFT_TOKEN"), "{method} {path} says why: {refused}");
    }
}

#[tokio::test]
async fn knows_no_apps_key_with_another_team_project_or_environment_written_in() {
    let (app, env) = claimed_env("main").await;
    let key = key_in(&env);
    // Another signature: its last two digits changed, to `00` unless they already were (1 key in 256).
    let other = if key.ends_with("00") { "ff" } else { "00" };
    for forged in [
        key.replace("team_default", "team_other"),
        key.replace(".shop.", ".blog."),
        key.replace(".production.", ".preview."),
        format!("{}{other}", &key[..key.len() - 2]),
    ] {
        assert_ne!(forged, key);
        let (status, _) = call(&app, Method::GET, "/v1/projects", None, Some(&forged)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{forged}");
    }
}

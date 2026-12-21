//! An agent's token asks for more than its scope reaches, in a request that says one thing to the check on its scope
//! and another to the handler behind it (decision 0030).

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::router;
use super::tests::{TOKEN, authed, call, state};

/// Projects `shop` and `blog`, and an agent token that reaches shop's previews.
async fn previews_of_shop() -> (Router, String) {
    let app = router(state());
    for name in ["shop", "blog"] {
        let made = json!({"name": name, "repo": format!("acme/{name}")});
        assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(made)).await.0, StatusCode::CREATED);
    }
    let token = agent_token(&app, "previews").await;
    (app, token)
}

async fn agent_token(app: &Router, reach: &str) -> String {
    let scoped = json!({"name": "claude", "project": "shop", "reach": reach});
    let (status, made) = call(app, Method::POST, "/v1/tokens", Some(scoped), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    made["token"].as_str().unwrap().to_owned()
}

/// What `shop` has for `key`, by environment, read by the operator.
async fn value_of(app: &Router, key: &str, environment: &str) -> Value {
    let path = format!("/v1/projects/shop/env/values/{environment}");
    authed(app, Method::GET, &path, None).await.1["values"][key].clone()
}

#[tokio::test]
async fn a_previews_token_cannot_set_production_by_naming_previews_in_a_field_the_operation_lacks() {
    let (app, token) = previews_of_shop().await;
    let set = json!({"value": "theirs", "environment": "preview"});
    let (status, refused) =
        call(&app, Method::PUT, "/v1/projects/shop/env/API_URL", Some(set), Some(&token)).await;
    assert!(status.is_client_error(), "{status} {refused}");
    assert_eq!(value_of(&app, "API_URL", "production").await, Value::Null, "production was written");
}

#[tokio::test]
async fn a_previews_token_cannot_copy_production_by_naming_previews_in_a_field_the_operation_lacks() {
    let (app, token) = previews_of_shop().await;
    let seed = json!({"value": "live", "environments": "production", "no_redeploy": true});
    authed(&app, Method::PUT, "/v1/projects/blog/env/API_URL", Some(seed)).await;
    let copy = json!({"from": "blog", "environment": "production", "environments": "preview"});
    let path = "/v1/projects/shop/env/copy-from";
    let (status, refused) = call(&app, Method::POST, path, Some(copy), Some(&token)).await;
    assert!(status.is_client_error(), "{status} {refused}");
    assert_eq!(value_of(&app, "API_URL", "production").await, Value::Null, "production was written");
}

/// serde reads a struct from a JSON list too, field by field in the order they are written, where the check on the
/// scope finds no field by name in one.
#[tokio::test]
async fn a_previews_token_cannot_make_a_production_bypass_token_with_a_list_for_a_body() {
    let (app, token) = previews_of_shop().await;
    let path = "/v1/projects/shop/bypass-tokens";
    for scope in ["previews-and-production", "production"] {
        let (status, made) = call(&app, Method::POST, path, Some(json!([scope])), Some(&token)).await;
        assert!(status.is_client_error(), "{status} {made}");
    }
    let (_, listed) = authed(&app, Method::GET, path, None).await;
    assert_eq!(listed["tokens"], json!([]), "a bypass token was made");
}

//! Editing a variable (decision 0200): with no value given each environment keeps its own, production's reaches a
//! preview only by the hand of someone who may read it, and an environment left out of the edit loses its value.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::super::router;
use super::super::scope_attack_tests::agent_token;
use super::super::tests::{authed, call, state};

const KEY: &str = "/v1/projects/shop/env/API_KEY";

/// Project `shop` with `production` and `preview` as API_KEY's values, each left out when empty.
async fn shop_with(production: &str, preview: &str) -> Router {
    let app = router(state());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    for (environment, value) in [("production", production), ("preview", preview)] {
        if !value.is_empty() {
            let set = json!({"value": value, "environments": environment});
            assert_eq!(authed(&app, Method::PUT, KEY, Some(set)).await.0, StatusCode::OK);
        }
    }
    app
}

/// API_KEY's value in production and in previews.
async fn values(app: &Router) -> [Value; 2] {
    let mut found = [Value::Null, Value::Null];
    for (value, environment) in found.iter_mut().zip(["production", "preview"]) {
        let path = format!("/v1/projects/shop/env/values/{environment}");
        *value = authed(app, Method::GET, &path, None).await.1["values"]["API_KEY"].take();
    }
    found
}

#[tokio::test]
async fn an_edit_with_no_value_leaves_each_environment_its_own() {
    let app = shop_with("live", "test").await;
    let (status, edited) = authed(&app, Method::PUT, KEY, Some(json!({"value": ""}))).await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(values(&app).await, [json!("live"), json!("test")]);
    assert_eq!(edited["unchanged"], json!(["production", "preview"]), "{edited}");
    assert!(edited.get("replaced").is_none(), "{edited}");
}

#[tokio::test]
async fn an_edit_that_adds_an_environment_takes_the_value_the_other_has() {
    for (production, preview, kept) in [("live", "", "production"), ("", "test", "preview")] {
        let app = shop_with(production, preview).await;
        let (status, edited) = authed(&app, Method::PUT, KEY, Some(json!({"value": ""}))).await;
        assert_eq!(status, StatusCode::OK, "{edited}");
        let value = json!(format!("{production}{preview}"));
        assert_eq!(values(&app).await, [value.clone(), value]);
        assert_eq!(edited["unchanged"], json!([kept]), "{edited}");
    }
}

#[tokio::test]
async fn a_previews_token_cannot_have_production_s_value_copied_to_previews() {
    let app = shop_with("live", "").await;
    let token = agent_token(&app, "previews").await;
    for dry_run in [true, false] {
        let edit = json!({"value": "", "environments": "preview", "dry_run": dry_run});
        let (status, refused) = call(&app, Method::PUT, KEY, Some(edit), Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "dry run {dry_run}: {refused}");
    }
    assert_eq!(values(&app).await, [json!("live"), Value::Null]);
    let (_, pulled) =
        call(&app, Method::GET, "/v1/projects/shop/env/values/preview", None, Some(&token)).await;
    assert_eq!(pulled["values"], json!({}), "production's value was read");
}

/// Everything a token for previews may ask of variables, one request after another, there and back: whatever it is
/// allowed, no preview comes to hold a value only production was given. (`weft-application` tries more orders.)
#[tokio::test]
async fn no_run_of_a_previews_token_s_requests_brings_a_preview_production_s_value() {
    let mut requests = vec![(Method::DELETE, KEY, None)];
    for environments in [None, Some("preview"), Some(" preview "), Some("production"), Some("both")] {
        for (value, only) in [("", false), ("", true), ("theirs", false), ("theirs", true)] {
            let edit = json!({"value": value, "environments": environments, "only": only});
            requests.push((Method::PUT, KEY, Some(edit)));
        }
    }
    for (from, environment) in [("blog", "preview"), ("blog", "production"), ("shop", "preview")] {
        let copy = json!({"from": from, "environment": environment, "overwrite": true});
        requests.push((Method::POST, "/v1/projects/shop/env/copy-from", Some(copy)));
    }
    let app = shop_with("live", "").await;
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let blog = "/v1/projects/blog/env/API_KEY";
    authed(&app, Method::PUT, blog, Some(json!({"value": "live"}))).await;
    let token = agent_token(&app, "previews").await;
    for (method, path, body) in requests.iter().chain(requests.iter().rev()) {
        call(&app, method.clone(), path, body.clone(), Some(&token)).await;
        let [production, preview] = values(&app).await;
        assert_eq!(production, "live", "production changed by {method} {path} {body:?}");
        assert_ne!(preview, "live", "production's value read by {method} {path} {body:?}");
    }
}

#[tokio::test]
async fn an_edit_for_some_environments_only_takes_the_value_away_from_the_rest() {
    let app = shop_with("live", "test").await;
    let edit = json!({"value": "", "environments": "production", "only": true});
    let mut dry = edit.clone();
    dry["dry_run"] = json!(true);
    let (status, would) = authed(&app, Method::PUT, KEY, Some(dry)).await;
    assert_eq!((status, &would["removed_from"]), (StatusCode::OK, &json!(["preview"])), "{would}");
    assert_eq!(values(&app).await, [json!("live"), json!("test")], "a dry run changed something");
    let (status, edited) = authed(&app, Method::PUT, KEY, Some(edit)).await;
    assert_eq!((status, &edited["removed_from"]), (StatusCode::OK, &json!(["preview"])), "{edited}");
    assert_eq!(values(&app).await, [json!("live"), Value::Null]);
}

#[tokio::test]
async fn a_previews_token_cannot_take_production_s_value_away_by_leaving_it_out() {
    let app = shop_with("live", "test").await;
    let token = agent_token(&app, "previews").await;
    let edit = json!({"value": "theirs", "environments": "preview", "only": true});
    let (status, refused) = call(&app, Method::PUT, KEY, Some(edit), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(values(&app).await, [json!("live"), json!("test")]);
    let production = agent_token(&app, "production").await;
    let edit = json!({"value": "", "environments": "preview", "only": true});
    let (status, edited) = call(&app, Method::PUT, KEY, Some(edit), Some(&production)).await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(values(&app).await, [Value::Null, json!("test")]);
}

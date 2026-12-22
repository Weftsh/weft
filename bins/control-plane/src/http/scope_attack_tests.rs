//! An agent's token asks for more than its scope reaches, in a request that says one thing to the check on its scope
//! and another to the handler behind it (decision 0030).

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_contracts::{Input, OPERATIONS};
use weft_ports::ActivityStore;

use super::router;
use super::tests::{TOKEN, authed, call, method, state};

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

pub(super) async fn agent_token(app: &Router, reach: &str) -> String {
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

/// `env.copy_from` names a second project, which the token's scope is asked about as it is of the path's.
#[tokio::test]
async fn an_agent_token_copies_no_variables_out_of_a_project_it_does_not_reach() {
    let (app, _) = previews_of_shop().await;
    let token = agent_token(&app, "production").await;
    let path = "/v1/projects/shop/env/copy-from";
    for environment in ["production", "preview"] {
        let seed = json!({"value": "blog-secret", "environments": environment, "no_redeploy": true});
        authed(&app, Method::PUT, "/v1/projects/blog/env/API_URL", Some(seed)).await;
        for dry_run in [true, false] {
            let copy = json!({"from": "blog", "environment": environment, "dry_run": dry_run});
            let (status, refused) = call(&app, Method::POST, path, Some(copy), Some(&token)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{environment}, dry run {dry_run}: {refused}");
            assert!(refused["message"].as_str().unwrap().contains("reaches shop only"), "{refused}");
        }
        assert_eq!(value_of(&app, "API_URL", environment).await, Value::Null, "blog's value was read");
    }
}

/// The same of every operation there is, or comes to be, that names a second project.
#[tokio::test]
async fn an_agent_token_is_refused_every_request_that_names_another_project_beside_its_own() {
    let (app, _) = previews_of_shop().await;
    let token = agent_token(&app, "production").await;
    let mut asked = 0;
    for op in OPERATIONS.iter().filter(|op| op.in_path("name")) {
        let beside = |input: &&Input| input.names_a_project() && !op.in_path(input.name);
        for named in op.inputs.iter().filter(beside) {
            let mut said = serde_json::Map::from_iter([(named.name.to_owned(), json!("blog"))]);
            said.extend(op.guard.decided_by().map(|decides| (decides.to_owned(), json!("preview"))));
            let path = op.path.replace("{name}", "shop");
            let (path, body) = if op.uses_query() {
                (format!("{path}?{}=blog", named.name), None)
            } else {
                (path, Some(Value::Object(said)))
            };
            let (status, refused) = call(&app, method(op), &path, body, Some(&token)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{} with `{}`: {refused}", op.id, named.name);
            asked += 1;
        }
    }
    assert!(asked > 0, "`env.copy_from` names one, for a start");
}

#[tokio::test]
async fn the_activity_log_says_which_project_variables_were_copied_from() {
    let state = state();
    let app = router(state.clone());
    for name in ["shop", "blog"] {
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": name, "repo": "acme/x"}))).await;
    }
    let seed = json!({"value": "x", "environments": "preview", "no_redeploy": true});
    authed(&app, Method::PUT, "/v1/projects/blog/env/API_URL", Some(seed)).await;
    for dry_run in [true, false] {
        let copy = json!({"from": "blog", "environment": "preview", "dry_run": dry_run});
        let (status, done) = authed(&app, Method::POST, "/v1/projects/shop/env/copy-from", Some(copy)).await;
        assert_eq!(status, StatusCode::OK, "{done}");
    }
    let trail = state.activity.recent(&weft_domain::TeamId::first(), 10).await.unwrap();
    let copies: Vec<_> = trail.iter().filter(|entry| entry.what.starts_with("env.copy_from ")).collect();
    assert_eq!(copies.len(), 2, "{trail:?}");
    assert!(copies.iter().all(|entry| entry.why.contains("from blog")), "{copies:?}");
}

/// A token held to previews makes room again by taking back one that opens previews, and never one that opens
/// production.
#[tokio::test]
async fn a_previews_token_makes_as_many_bypass_tokens_as_a_project_may_have_and_takes_back_only_those() {
    let (app, token) = previews_of_shop().await;
    let path = "/v1/projects/shop/bypass-tokens";
    let both = Some(json!({"scope": "previews-and-production"}));
    let (_, opens_production) = authed(&app, Method::POST, path, both).await;
    let mut last = Value::Null;
    for _ in 1..weft_domain::MAX_BYPASS_TOKENS {
        let (status, made) = call(&app, Method::POST, path, None, Some(&token)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        last = made;
    }
    let (status, refused) = call(&app, Method::POST, path, None, Some(&token)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("`weft bypass revoke`"), "{refused}");

    let revoke = |id: &Value| format!("{path}/{}", id.as_str().unwrap());
    let of_production = revoke(&opens_production["id"]);
    let (status, refused) = call(&app, Method::DELETE, &of_production, None, Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, revoked) = call(&app, Method::DELETE, &revoke(&last["id"]), None, Some(&token)).await;
    assert_eq!((status, &revoked["revoked"]), (StatusCode::OK, &json!(true)));
    assert_eq!(call(&app, Method::POST, path, None, Some(&token)).await.0, StatusCode::CREATED);
}

//! Who a project's access policy names, as `access.allow` and `access.deny` change it (decision 0019).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{Grantee, TeamId};

use super::tests::{authed, state};

async fn change(app: &axum::Router, how: &str, who: &str) -> (StatusCode, Value) {
    let path = format!("/v1/projects/shop/access/{how}");
    authed(app, Method::POST, &path, Some(json!({"who": who}))).await
}

/// As a later release may have written them, before its operator went back to this one.
#[tokio::test]
async fn takes_off_somebody_named_in_words_this_release_cannot_read_and_never_lets_one_in() {
    let state = state();
    let app = super::router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    let later = Grantee::Unread("group:finance".to_owned());
    state
        .projects()
        .change_access(&TeamId::first(), "shop", |policy| {
            policy.allow(&later);
        })
        .await
        .unwrap();
    let (_, shown) = authed(&app, Method::GET, "/v1/projects/shop/access", None).await;
    assert_eq!(shown["allowed"], json!(["team-members", "group:finance"]));

    for (how, who) in [("deny", "group:legal"), ("deny", "group"), ("allow", "group:finance")] {
        let (status, refused) = change(&app, how, who).await;
        assert_eq!(
            (status, &refused["code"]),
            (StatusCode::BAD_REQUEST, &json!("invalid_input")),
            "{how} {who}"
        );
    }
    let (status, left) = change(&app, "deny", " group:finance ").await;
    assert_eq!((status, &left["allowed"]), (StatusCode::OK, &json!(["team-members"])), "{left}");
    assert_eq!(
        change(&app, "deny", "group:finance").await.0,
        StatusCode::BAD_REQUEST,
        "gone, so named by nothing"
    );
}

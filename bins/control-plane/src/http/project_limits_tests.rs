//! What a project may have no more of (decisions 0009, 0019 and 0186), as whoever asks for one more is told: the list
//! is full, which is a conflict with what is there, and not a word of theirs that is wrong.

use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{AccessPolicy, Grantee, MAX_GRANTEES, MAX_SHARE_LINKS, Project, TeamId};

use super::tests::{State, authed, state};

async fn shop_of(state: &State, app: &axum::Router) -> Project {
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(app, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    state.projects().get(&TeamId::first(), "shop").await.unwrap()
}

async fn access(app: &axum::Router, how: &str, who: &str) -> (StatusCode, Value) {
    let path = format!("/v1/projects/shop/access/{how}");
    authed(app, Method::POST, &path, Some(json!({"who": who}))).await
}

#[tokio::test]
async fn one_more_name_than_a_policy_may_hold_is_a_conflict_until_one_is_taken_off() {
    let state = state();
    let app = super::router(state.clone());
    shop_of(&state, &app).await;
    let projects = state.projects();
    let fill = |policy: &mut AccessPolicy| {
        // `team-members`, which a project starts with, is one of them.
        for n in 1..MAX_GRANTEES {
            policy.allow(&Grantee::User(format!("person-{n}")));
        }
    };
    let full = projects.change_access(&TeamId::first(), "shop", fill).await.unwrap();
    assert_eq!(full.access.grantees().len(), MAX_GRANTEES);
    let (status, refused) = access(&app, "allow", "user:one-more").await;
    assert_eq!((status, &refused["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("`weft access deny`"), "{refused}");
    assert_eq!(
        access(&app, "allow", "group:finance").await.0,
        StatusCode::BAD_REQUEST,
        "that is a wrong word"
    );
    assert_eq!(access(&app, "deny", "user:person-1").await.0, StatusCode::OK);
    assert_eq!(access(&app, "allow", "user:one-more").await.0, StatusCode::OK);
}

#[tokio::test]
async fn one_more_share_link_than_a_project_may_have_is_a_conflict_whatever_is_revoked() {
    let state = state();
    let app = super::router(state.clone());
    let shop = shop_of(&state, &app).await;
    assert_eq!(access(&app, "allow", "share-links").await.0, StatusCode::OK);
    let mut made = Vec::new();
    for _ in 0..MAX_SHARE_LINKS {
        let link = state.share_links().make(&shop.id, "main", "octocat", Duration::from_secs(60)).await;
        made.push(link.unwrap().id);
    }
    let one = format!("/v1/projects/shop/share-links/{}", made[0]);
    assert_eq!(authed(&app, Method::DELETE, &one, None).await.0, StatusCode::OK);
    let (status, refused) = authed(&app, Method::POST, "/v1/projects/shop/share", Some(json!({}))).await;
    assert_eq!((status, &refused["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{refused}");
    let said = refused["message"].as_str().unwrap();
    // The clock reads one second; a link lasts a minute here, and counts for a day after.
    assert!(said.contains("revoking one makes no room"), "{said}");
    assert!(said.contains("the next can be made from 1970-01-02T00:01:01.000Z"), "{said}");
}

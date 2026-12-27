//! Every request acts for its caller's team (decision 0041): these try to reach another team's things.

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_domain::TeamId;

use super::router;
use super::tests::{TOKEN, call, state};
use crate::state::{AppState, InMemory};

/// A personal token of `login`'s, a member of `team` alone.
pub(super) async fn member_of(state: &AppState<InMemory>, team: &str, login: &str) -> String {
    let team = TeamId::parse(team).unwrap();
    let (login, _) = state.accounts().add_member(&team, login).await.unwrap();
    state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token
}

/// A personal token is listed with the moment it runs out, 90 days after it was made (decision 0066).
#[tokio::test]
async fn lists_a_members_own_token_with_the_day_it_runs_out() {
    let state = state();
    let app = router(state.clone());
    member_of(&state, TeamId::first().as_str(), "octocat").await;
    let listed = call(&app, Method::GET, "/v1/tokens", None, Some(TOKEN)).await.1;
    let theirs = listed.as_array().unwrap().iter().find(|t| t["owner"] == "octocat").unwrap().clone();
    let made = theirs["created_at"].as_u64().unwrap();
    assert_eq!(theirs["expires_at"].as_u64(), Some(made + 90 * 86_400_000), "{theirs}");
}

#[tokio::test]
async fn a_member_never_sees_nor_changes_another_teams_projects() {
    let state = state();
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    let theirs = member_of(&state, "team_other", "octocat").await;

    assert_eq!(call(&app, Method::GET, "/v1/projects", None, Some(&theirs)).await.1, json!([]));
    for (method, path, body) in [
        (Method::GET, "/v1/projects/shop", None),
        (Method::GET, "/v1/projects/shop/deployments", None),
        (Method::POST, "/v1/projects/shop/deployments", Some(json!({"branch": "main"}))),
        (Method::PUT, "/v1/projects/shop/env/SECRET", Some(json!({"value": "x"}))),
        (Method::GET, "/v1/projects/shop/env", None),
        (Method::GET, "/v1/projects/shop/domains", None),
        (Method::GET, "/v1/projects/shop/logs", None),
        (Method::GET, "/v1/projects/shop/deployments/rev_1/logs", None),
        (Method::PUT, "/v1/projects/shop", Some(json!({"root_directory": "web", "auto_deploy": "off"}))),
    ] {
        let (status, answer) = call(&app, method.clone(), path, body, Some(&theirs)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {answer}");
    }

    // Free hosts are scoped by project id (decision 0195), so another team may reuse the name.
    let same = json!({"name": "shop", "repo": "other/shop"});
    let (status, answer) = call(&app, Method::POST, "/v1/projects", Some(same), Some(&theirs)).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_ne!(answer["url"], "https://shop-1757ems0.weft.test", "scopes keep hosts apart: {answer}");

    let blog = json!({"name": "blog", "repo": "other/blog"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(blog), Some(&theirs)).await.0,
        StatusCode::CREATED
    );
    let ours = call(&app, Method::GET, "/v1/projects", None, Some(TOKEN)).await.1;
    let names: Vec<&str> = ours.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["shop"], "the other team's project is theirs alone");
}

#[tokio::test]
async fn a_member_lists_and_revokes_only_their_own_teams_tokens_and_members() {
    let state = state();
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let ci = json!({"name": "ci", "project": "shop"});
    let (status, made) = call(&app, Method::POST, "/v1/tokens", Some(ci), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (ours_id, ours_token) = (made["id"].as_str().unwrap(), made["token"].as_str().unwrap());
    member_of(&state, TeamId::first().as_str(), "hubot").await;
    let theirs = member_of(&state, "team_other", "octocat").await;

    let listed = call(&app, Method::GET, "/v1/tokens", None, Some(&theirs)).await.1;
    assert!(listed.as_array().unwrap().iter().all(|t| t["id"] != ours_id), "{listed}");
    let path = format!("/v1/tokens/{ours_id}");
    let (status, answer) = call(&app, Method::DELETE, &path, None, Some(&theirs)).await;
    assert_eq!((status, &answer["revoked"]), (StatusCode::OK, &json!(false)), "{answer}");
    let still = call(&app, Method::GET, "/v1/projects/shop", None, Some(ours_token)).await.0;
    assert_eq!(still, StatusCode::OK, "the agent token another team tried to revoke still works");

    let members = call(&app, Method::GET, "/v1/members", None, Some(&theirs)).await.1;
    assert_eq!(members["members"].as_array().unwrap().len(), 1, "{members}");
    assert_eq!(members["members"][0]["login"], "octocat");
    let (_, removed) = call(&app, Method::DELETE, "/v1/members/hubot", None, Some(&theirs)).await;
    assert_eq!(removed["removed"], json!(false), "another team's member stays");
    let ours = call(&app, Method::GET, "/v1/members", None, Some(TOKEN)).await.1;
    assert_eq!(ours["members"][0]["login"], "hubot");
}

#[tokio::test]
async fn a_member_never_sees_nor_touches_another_teams_servers() {
    let state = state();
    let app = router(state.clone());
    let at = json!({"host": "203.0.113.10", "user": "deploy", "keep_key": false});
    let (status, connected) = call(&app, Method::POST, "/v1/servers", Some(at), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{connected}");
    let id = connected["id"].as_str().unwrap().to_owned();
    let theirs = member_of(&state, "team_other", "octocat").await;

    assert_eq!(call(&app, Method::GET, "/v1/servers", None, Some(&theirs)).await.1, json!([]));
    for (method, path, body) in [
        (Method::GET, format!("/v1/servers/{id}/install-script"), None),
        (Method::POST, format!("/v1/servers/{id}/install"), None),
        (Method::POST, format!("/v1/servers/{id}/install"), Some(json!({"password": "guessed"}))),
        (Method::POST, format!("/v1/servers/{id}/install"), Some(json!({"keep_key": true}))),
        (Method::POST, format!("/v1/servers/{id}/rotate-key"), None),
        (Method::POST, format!("/v1/servers/{id}/revoke-key"), None),
        (Method::PUT, format!("/v1/servers/{id}/labels"), Some(json!({"labels": "preview"}))),
        (Method::PUT, format!("/v1/servers/{id}/weft-logs"), Some(json!({"weft_logs": "off"}))),
    ] {
        let (status, answer) = call(&app, method.clone(), &path, body, Some(&theirs)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {answer}");
    }
    let mine = json!({"host": "198.51.100.7"});
    assert_eq!(
        call(&app, Method::POST, "/v1/servers", Some(mine), Some(&theirs)).await.0,
        StatusCode::CREATED
    );
    let ours = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await.1;
    let ids: Vec<&str> = ours.as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [id.as_str()], "the other team's server is theirs alone");
    assert_eq!(ours[0]["ssh_key"], "held", "their rotate and revoke reached nothing of ours");
    assert_eq!(ours[0]["keeps_ssh_key"], json!(false), "nor did their word to keep its key");
}

#[tokio::test]
async fn a_member_never_sees_nor_touches_another_teams_clouds_or_activity() {
    let hetzner = weft_domain::CloudKind::Hetzner;
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token")
        .offering(hetzner.size(), &["fra1", "nbg1"]);
    let state = state().with_cloud(hetzner, cloud);
    let app = router(state.clone());
    let connect = |region: &str| json!({"provider": "hetzner", "region": region, "max_servers": "2", "token": "provider-token"});
    assert_eq!(
        call(&app, Method::POST, "/v1/clouds", Some(connect("fra1")), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    let (status, made) = call(&app, Method::POST, "/v1/clouds/hetzner/servers", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id = made["id"].as_str().unwrap().to_owned();
    let theirs = member_of(&state, "team_other", "octocat").await;

    assert_eq!(call(&app, Method::GET, "/v1/clouds", None, Some(&theirs)).await.1, json!([]));
    let their_servers = call(&app, Method::GET, "/v1/servers", None, Some(&theirs)).await.1;
    assert!(!their_servers.to_string().contains(&id), "{their_servers}");
    let their_log = call(&app, Method::GET, "/v1/activity", None, Some(&theirs)).await.1;
    assert!(!their_log.to_string().contains("clouds.connect"), "{their_log}");
    for (method, path, body) in [
        (Method::DELETE, format!("/v1/servers/{id}"), None),
        (Method::POST, "/v1/clouds/hetzner/servers".to_owned(), None),
        (Method::PUT, "/v1/clouds/hetzner/scaling".to_owned(), Some(json!({"mode": "off"}))),
        (Method::DELETE, "/v1/clouds/hetzner".to_owned(), None),
    ] {
        let (status, answer) = call(&app, method.clone(), &path, body, Some(&theirs)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {answer}");
    }

    // Their own account with the same provider is theirs; ours is unchanged, with its server.
    let (status, own) = call(&app, Method::POST, "/v1/clouds", Some(connect("nbg1")), Some(&theirs)).await;
    assert_eq!((status, own["servers"].clone()), (StatusCode::CREATED, json!([])), "{own}");
    let ours = call(&app, Method::GET, "/v1/clouds", None, Some(TOKEN)).await.1;
    assert_eq!((ours[0]["region"].as_str(), ours[0]["servers"].clone()), (Some("fra1"), json!([id])));
}

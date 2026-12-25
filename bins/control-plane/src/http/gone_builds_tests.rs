//! `POST /v1/agent/builds/gone` (decision 0258), as a server asks it, and as one would that wants to learn of another
//! team's deployments.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_domain::{ProjectId, Removed, RevisionId, ServerId, TeamId, Timestamp};
use weft_ports::DeploymentStore;

use super::super::router;
use super::super::tests::{State, authed, call, state};

fn key_for(state: &State, team: &str, server: &str) -> String {
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    keys.issue(&TeamId::parse(team).unwrap(), &ServerId::parse(server).unwrap())
}

/// shop with a deployment of `feature/login`, removed, and one of `feature/cart`: the project and the two.
async fn one_removed(state: &State, app: &Router) -> (String, String, String) {
    let (_, shop) =
        authed(app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let deployed = async |branch: &str| {
        let of = Some(json!({"branch": branch}));
        let (status, made) = authed(app, Method::POST, "/v1/projects/shop/deployments", of).await;
        assert!(status.is_success(), "{made}");
        made["id"].as_str().unwrap().to_owned()
    };
    let (login, cart) = (deployed("feature/login").await, deployed("feature/cart").await);
    let project = shop["id"].as_str().unwrap().to_owned();
    let removed = Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
    let of = ProjectId::parse(&project).unwrap();
    let marked = state.deployments.remove_branch(&of, "feature/login", None, removed).await.unwrap();
    assert_eq!(marked, [RevisionId::parse(&login).unwrap()]);
    (project, login, cart)
}

/// What `server`, with `key`, is answered of `builds`.
async fn asks(app: &Router, (key, server): (&str, &str), builds: &[(&str, &str)]) -> (StatusCode, Value) {
    let builds: Vec<Value> =
        builds.iter().map(|(project, revision)| json!({"project": project, "revision": revision})).collect();
    let body = json!({"server": server, "builds": builds, "from_a_later_release": true});
    call(app, Method::POST, "/v1/agent/builds/gone", Some(body), Some(key)).await
}

#[tokio::test]
async fn answers_which_of_a_servers_builds_are_gone_and_leaves_the_rest_out() {
    let state = state();
    let app = router(state.clone());
    let (shop, login, cart) = one_removed(&state, &app).await;
    let own = key_for(&state, "team_default", "srv_1");
    let named = [
        (shop.as_str(), login.as_str()),
        (&shop, &cart),
        (&shop, "rev_none"),
        ("prj_none", &login),
        ("../etc", &login),
        (&shop, "../passwd"),
    ];
    let (status, answer) = asks(&app, (&own, "srv_1"), &named).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, json!({"gone": [{"project": shop, "revision": login}]}));
    assert_eq!(asks(&app, (&own, "srv_1"), &[]).await.1, json!({"gone": []}));
}

/// Asked with the key of another team's server, whichever server it says it is.
#[tokio::test]
async fn another_teams_deployment_is_answered_as_one_that_there_is_not() {
    let state = state();
    let app = router(state.clone());
    let (shop, login, _) = one_removed(&state, &app).await;
    let theirs = key_for(&state, "team_x", "srv_9");
    let of_another = asks(&app, (&theirs, "srv_9"), &[(&shop, &login)]).await;
    let of_none = asks(&app, (&theirs, "srv_9"), &[("prj_none", "rev_none")]).await;
    assert_eq!(of_another, of_none);
    assert_eq!(of_another, (StatusCode::OK, json!({"gone": []})));
    let (status, refused) = asks(&app, (&theirs, "srv_1"), &[(&shop, &login)]).await;
    assert_eq!((status, &refused["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")));
    let (status, _) = asks(&app, ("wsk_forged", "srv_1"), &[(&shop, &login)]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// A server holds more than one question takes, and asks about the rest in the next one.
#[tokio::test]
async fn reads_the_first_hundred_of_a_longer_list() {
    let state = state();
    let app = router(state.clone());
    let (shop, login, _) = one_removed(&state, &app).await;
    let own = key_for(&state, "team_default", "srv_1");
    let others: Vec<String> = (0..100).map(|n| format!("rev_other{n}")).collect();
    let mut named: Vec<(&str, &str)> = others.iter().map(|id| (shop.as_str(), id.as_str())).collect();
    named.push((&shop, &login));
    assert_eq!(asks(&app, (&own, "srv_1"), &named).await.1, json!({"gone": []}));
    named.remove(0);
    let gone = json!({"gone": [{"project": shop, "revision": login}]});
    assert_eq!(asks(&app, (&own, "srv_1"), &named).await.1, gone);
}

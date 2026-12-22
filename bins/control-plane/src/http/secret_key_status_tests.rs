//! `secret_key.status` (decision 0176): a change of the secret key told phase by phase, with what is still under the
//! key before once the control plane has switched, until nothing is and the key before may go.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_crypto::SecretKey;
use weft_domain::TeamId;

use super::router;
use super::secret_key_tests::{NEW, OLD, built, claimed, keys, sealed_under_the_old_key, server_key};
use super::tests::{AGENT_TOKEN, State, TOKEN, call, state};
use crate::rekeying;
use crate::secret_keys::{BEFORE, NEXT};

async fn status(state: &State) -> Value {
    let (code, view) = call(&router(state.clone()), Method::GET, "/v1/secret-key", None, Some(TOKEN)).await;
    assert_eq!(code, StatusCode::OK, "{view}");
    view
}

fn id(hex: &str) -> String {
    SecretKey::parse(hex).unwrap().id().to_string()
}

#[tokio::test]
async fn a_control_plane_without_a_secret_key_has_none_to_change_and_one_on_its_key_has_nothing_left() {
    let none = status(&state()).await;
    assert_eq!((&none["phase"], none.get("key"), &none["may_end"]), (&json!("none"), None, &json!(false)));
    let settled = status(&sealed_under_the_old_key().await).await;
    assert_eq!(
        settled,
        json!({"phase": "settled", "key": id(OLD), "values": [], "servers": [], "deployments": [], "may_end": false})
    );
}

#[tokio::test]
async fn says_what_is_under_the_key_before_once_switched_until_nothing_is_and_it_may_go() {
    let old = sealed_under_the_old_key().await;
    let first = built(&router(old.clone()), &server_key(OLD), "main").await;
    let variables = json!([{"kind": "variables", "leaving": 2, "unopenable": 0}]);

    let accepting = status(&old.clone().with_secret_keys(keys(OLD, &[(NEXT, NEW)]))).await;
    assert_eq!(
        (&accepting["phase"], &accepting["key"], &accepting["next"]),
        (&json!("accepting"), &json!(id(OLD)), &json!(id(NEW)))
    );
    assert_eq!(accepting["values"], variables, "all it seals is sealed again once switched");
    assert_eq!(
        (&accepting["servers"], &accepting["deployments"], &accepting["may_end"]),
        (&json!([]), &json!([]), &json!(false))
    );

    let switched = old.clone().with_secret_keys(keys(NEW, &[(BEFORE, OLD)]));
    let view = status(&switched).await;
    assert_eq!(
        (&view["phase"], &view["key"], &view["before"]),
        (&json!("switched"), &json!(id(NEW)), &json!(id(OLD)))
    );
    assert_eq!(view["values"], variables);
    let team = TeamId::first().to_string();
    assert_eq!(
        view["servers"],
        json!([{"server": "srv_1", "team": team}]),
        "srv_1 last called on the old key"
    );
    assert_eq!(
        view["deployments"][0]["project"], "shop",
        "production was given its app's key under the old key"
    );
    assert_eq!(view["may_end"], false);

    let ring = switched.secret_keys.clone().unwrap();
    rekeying::pass(&switched, &ring.sealer).await;
    assert_eq!(status(&switched).await["values"], json!([]), "the pass sealed every value again");
    let app = router(switched.clone());
    claimed(&app, &server_key(NEW)).await;
    assert_eq!(status(&switched).await["servers"], json!([]), "srv_1 called in on its new key");
    let second = built(&app, &server_key(NEW), "main").await;
    assert_ne!(first, second);
    let view = status(&switched).await;
    assert_eq!((&view["deployments"], &view["may_end"]), (&json!([]), &json!(true)), "{view}");
}

#[tokio::test]
async fn only_the_operators_token_sees_where_a_change_of_the_secret_key_stands() {
    let state = sealed_under_the_old_key().await;
    let app = router(state.clone());
    let scoped = json!({"name": "claude", "project": "shop"});
    let (_, made) = call(&app, Method::POST, "/v1/tokens", Some(scoped), Some(TOKEN)).await;
    let agent = made["token"].as_str().unwrap().to_owned();
    let team = TeamId::first();
    let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
    let member =
        state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token;
    for (who, token) in [("a member", member.as_str()), ("an agent token", &agent)] {
        let (code, refused) = call(&app, Method::GET, "/v1/secret-key", None, Some(token)).await;
        assert_eq!(code, StatusCode::FORBIDDEN, "{who}: {refused}");
        let message = refused["message"].as_str().unwrap_or_default();
        assert!(message.contains("only the control plane's operator"), "{who}: {message}");
    }
    let servers = call(&app, Method::GET, "/v1/secret-key", None, Some(AGENT_TOKEN)).await.0;
    assert_eq!(servers, StatusCode::UNAUTHORIZED, "the servers' own token reaches the agent API alone");
}

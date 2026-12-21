//! Agent updates over HTTP (decision 0069): what a claim is told, and the operator's view and kill switch, which
//! every other token tries and is refused.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::TeamId;

use super::router;
use super::tests::{AGENT_TOKEN, TOKEN, call, state};

fn releasing() -> super::tests::State {
    let mut state = state();
    state.release_version = "1.4.0".to_owned();
    state
}

async fn claim(app: &axum::Router, hello: Value) -> Value {
    let (status, claimed) = call(app, Method::POST, "/v1/agent/claim", Some(hello), Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    claimed
}

#[tokio::test]
async fn tells_a_server_that_updates_itself_to_take_the_release_with_no_job_beside_it() {
    let app = router(releasing());
    let claimed = claim(&app, json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true})).await;
    assert_eq!(
        claimed["update"],
        json!({"action": "take", "version": "1.4.0", "releases": "https://releases.weft.test"})
    );
    assert_eq!(claimed["job"], Value::Null, "it moves while idle");
    let again = claim(&app, json!({"server": "srv_1", "version": "1.4.0", "updates_itself": true})).await;
    assert_eq!(again.get("update"), None, "it runs the release: told nothing");
}

#[tokio::test]
async fn tells_nothing_to_an_agent_that_cannot_update_itself_or_says_no_version() {
    let app = router(releasing());
    let old = claim(&app, json!({"server": "srv_1", "version": "1.3.0"})).await;
    assert_eq!(old.get("update"), None, "{old}");
    let unnamed = claim(&app, json!({"server": "srv_2", "updates_itself": true})).await;
    assert_eq!(unnamed.get("update"), None, "{unnamed}");
    let (_, view) = call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await;
    assert_eq!(
        view["cannot_update"],
        json!([{"server": "srv_1", "team": "team_default", "version": "1.3.0"}])
    );
    assert_eq!(view.get("stage"), None, "nothing has moved: {view}");
}

#[tokio::test]
async fn halts_when_a_server_goes_back_keeping_only_the_start_of_why() {
    let app = router(releasing());
    claim(&app, json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true})).await;
    let why = "x".repeat(10_000);
    let back = json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true,
        "went_back": {"version": "1.4.0", "why": why}});
    assert_eq!(claim(&app, back).await.get("update"), None);
    let (status, view) = call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["halted"], true, "{view}");
    let said = view["halted_because"].as_str().unwrap_or_default();
    assert!(said.contains("did not run 1.4.0: xxx") && said.len() < 400, "{} bytes kept", said.len());
}

/// Every token but the operator's is refused both operations, with why, and the rollout is left as it was.
#[tokio::test]
async fn only_the_operators_token_sees_or_halts_the_rollout() {
    let state = releasing();
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let scoped = json!({"name": "claude", "project": "shop"});
    let (_, made) = call(&app, Method::POST, "/v1/tokens", Some(scoped), Some(TOKEN)).await;
    let agent = made["token"].as_str().unwrap().to_owned();
    let team = TeamId::first();
    let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
    let member =
        state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token;
    let (_, env) = super::app_key_tests::claimed_env_in(state.clone(), "main").await;
    let app_key = super::app_key_tests::key_in(&env);
    for (who, token) in
        [("a member", member.as_str()), ("an agent token", &agent), ("an app's key", &app_key)]
    {
        for (method, path) in [(Method::GET, "/v1/agents/rollout"), (Method::POST, "/v1/agents/rollout/halt")]
        {
            let (status, refused) = call(&app, method.clone(), path, None, Some(token)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{who}: {method} {path}: {refused}");
            let message = refused["message"].as_str().unwrap_or_default();
            assert!(message.contains("only the control plane's operator"), "{who}: {message}");
        }
    }
    let servers = call(&app, Method::POST, "/v1/agents/rollout/halt", None, Some(AGENT_TOKEN)).await.0;
    assert_eq!(servers, StatusCode::UNAUTHORIZED, "the servers' own token reaches the agent API alone");
    let (_, view) = call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await;
    assert_eq!(view["halted"], false, "nobody else halted it: {view}");
    let (status, halted) = call(&app, Method::POST, "/v1/agents/rollout/halt", None, Some(TOKEN)).await;
    assert_eq!((status, &halted["halted"]), (StatusCode::OK, &json!(true)), "{halted}");
    assert_eq!(halted["halted_because"], "halted with `weft agents halt`");
}

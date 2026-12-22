//! A call that waits on a person, or on a build or a command: whose yes counts and for what, and who may ask after a task
//! (decision 0238). Each test here is a try at one that is somebody else's.

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{BuildEnd, GitHubLogin, RateLimit, RevisionId, TeamId};

use super::super::mcp_http::newest_tests::{AUTH, able, newest, shop};
use crate::http::router;
use crate::http::tests::{State, TOKEN, agent, authed, call as api};

async fn call(app: &Router, token: &str, params: Value) -> Value {
    let answered = newest(app, AUTH, Some(token), "tools/call", params, &able()).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    answered.json()["result"].clone()
}

fn delete(project: &str) -> Value {
    json!({"name": "delete_project", "arguments": {"name": project}})
}

/// `params` sent again with yes, and the state the question came with.
fn yes(mut params: Value, state: &Value) -> Value {
    params["inputResponses"] = json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    params["requestState"] = state.clone();
    params
}

/// The state of the question `params` is answered with.
async fn asked(app: &Router, token: &str, params: Value) -> Value {
    let asked = call(app, token, params).await;
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    assert_eq!(asked["inputRequests"]["confirm"]["method"], "elicitation/create");
    asked["requestState"].clone()
}

async fn there(app: &Router, project: &str) -> bool {
    authed(app, Method::GET, &format!("/v1/projects/{project}"), None).await.0 == StatusCode::OK
}

async fn member(state: &State, team: &TeamId, login: &str) -> String {
    let (login, _) = state.accounts().add_member(team, login).await.unwrap();
    state.accounts().issue_token(team, &weft_testkit::github_account(&login)).await.unwrap().token
}

async fn another_token(state: &State, login: &str) -> String {
    let account = weft_testkit::github_account(&GitHubLogin::parse(login).unwrap());
    state.accounts().issue_token(&TeamId::first(), &account).await.unwrap().token
}

/// Asked again rather than done, and the project is still there.
async fn refuses(app: &Router, token: &str, params: Value, what: &str) {
    let answered = call(app, token, params).await;
    assert_eq!(answered["resultType"], "input_required", "{what}: {answered}");
    let message = answered["inputRequests"]["confirm"]["params"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("Your last answer came too late, was used already, or was for another"),
        "{message}"
    );
    assert!(there(app, "shop").await, "{what}");
}

#[tokio::test]
async fn a_yes_is_good_for_the_call_it_was_asked_about_and_once() {
    let (app, _, _) = shop().await;
    let question = asked(&app, TOKEN, delete("shop")).await;
    assert!(there(&app, "shop").await, "asking does nothing");
    let done = call(&app, TOKEN, yes(delete("shop"), &question)).await;
    assert_eq!((&done["resultType"], &done["isError"]), (&json!("complete"), &json!(false)), "{done}");
    assert!(!there(&app, "shop").await);
    // The same yes, sent again once there is a project of that name again, is worth nothing.
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    refuses(&app, TOKEN, yes(delete("shop"), &question), "used twice").await;
}

#[tokio::test]
async fn a_yes_is_good_for_no_other_call_and_no_other_caller() {
    let (app, state, clock) = shop().await;
    let ada = member(&state, &TeamId::first(), "ada").await;
    let adas_other = another_token(&state, "ada").await;
    let bob = member(&state, &TeamId::first(), "bob").await;
    let made = json!({"name": "ci", "project": "shop"});
    let (_, narrow) = api(&app, Method::POST, "/v1/tokens", Some(made), Some(&ada)).await;
    let narrow = narrow["token"].as_str().unwrap();
    let question = asked(&app, &ada, delete("shop")).await;

    let other = asked(&app, &ada, delete("other")).await;
    refuses(&app, &ada, yes(delete("shop"), &other), "a yes to deleting another").await;
    let kept = json!({"name": "delete_project", "arguments": {"name": "shop", "idempotency_key": "k"}});
    refuses(&app, &ada, yes(kept, &question), "with something added").await;
    let rolled = asked(&app, &ada, json!({"name": "rollback", "arguments": {"name": "shop"}})).await;
    refuses(&app, &ada, yes(delete("shop"), &rolled), "a yes to another tool").await;
    for (token, whose) in
        [(bob.as_str(), "bob"), (narrow, "her narrower token"), (adas_other.as_str(), "her other")]
    {
        refuses(&app, token, yes(delete("shop"), &question), whose).await;
    }
    let text = question.as_str().unwrap();
    let (until, rest) = text.split_once('.').unwrap();
    let later = format!("{}.{rest}", until.parse::<u64>().unwrap() + 1);
    let renamed = text.replacen(".ask", ".ask9", 1);
    let cut = &text[..text.len() - 1];
    for forged in [later.as_str(), renamed.as_str(), cut, "", ".", "..", "1.ask.", "9999999999999.ask_1.AAAA"]
    {
        refuses(&app, &ada, yes(delete("shop"), &json!(forged)), forged).await;
    }
    refuses(&app, &ada, yes(delete("shop"), &Value::Null), "a yes nobody was asked for").await;
    clock.advance(Duration::from_secs(10 * 60 + 1));
    refuses(&app, &ada, yes(delete("shop"), &question), "too late").await;
}

/// The yes is the person's word to their own client, never leave to do what the token may not.
#[tokio::test]
async fn a_yes_lets_a_token_do_nothing_it_may_not_and_a_revoked_one_nothing_at_all() {
    let (app, _, _) = shop().await;
    let made = json!({"name": "ci", "project": "shop"});
    let (_, narrow) = authed(&app, Method::POST, "/v1/tokens", Some(made)).await;
    let (id, token) = (narrow["id"].as_str().unwrap(), narrow["token"].as_str().unwrap());
    let question = asked(&app, token, delete("shop")).await;
    let refused = call(&app, token, yes(delete("shop"), &question)).await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(refused["content"][0]["text"].as_str().unwrap().contains("(forbidden)"), "{refused}");
    let next = asked(&app, token, delete("shop")).await;
    authed(&app, Method::DELETE, &format!("/v1/tokens/{id}"), None).await;
    let gone = newest(&app, AUTH, Some(token), "tools/call", yes(delete("shop"), &next), &able()).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    assert!(there(&app, "shop").await);
}

#[tokio::test]
async fn a_no_does_nothing_and_says_so() {
    let (app, _, _) = shop().await;
    let question = asked(&app, TOKEN, delete("shop")).await;
    let off = json!({"confirm": {"action": "accept", "content": {"confirm": false}}});
    for said in [json!({"confirm": {"action": "decline"}}), json!({"confirm": {"action": "cancel"}}), off] {
        let mut params = delete("shop");
        params["inputResponses"] = said;
        params["requestState"] = question.clone();
        let answered = call(&app, TOKEN, params).await;
        assert_eq!((&answered["resultType"], &answered["isError"]), (&json!("complete"), &json!(false)));
        assert!(answered["content"][0]["text"].as_str().unwrap().contains("nothing was done"), "{answered}");
    }
    assert!(there(&app, "shop").await);
}

/// What goes back to the client with a question says nothing of the call, whose secret it may hold.
#[tokio::test]
async fn a_question_carries_no_secret_and_a_page_asks_for_one_in_the_calls_place() {
    let (_, mut state, _) = shop().await;
    state.dashboard = Some("/srv/dashboard".into());
    let app = router(state);
    let set = |value: Option<&str>| {
        let mut params = json!({"name": "set_env", "arguments": {"name": "shop", "key": "STRIPE_KEY"}});
        if let Some(value) = value {
            params["arguments"]["value"] = json!(value);
        }
        params
    };
    let asked = call(&app, TOKEN, set(Some("hunter2"))).await;
    assert_eq!(asked["resultType"], "input_required");
    assert!(!asked.to_string().contains("hunter2"), "{asked}");
    let page = call(&app, TOKEN, set(None)).await;
    let params = &page["inputRequests"]["open_page"]["params"];
    assert_eq!(params["url"], "http://cp.weft.test/project/?name=shop&tab=variables", "{page}");
    let mut opened = set(None);
    opened["inputResponses"] = json!({"open_page": {"action": "accept"}});
    let answered = call(&app, TOKEN, opened).await;
    let said = answered["content"][0]["text"].as_str().unwrap();
    assert!(said.contains("This call did nothing") && said.contains("`list_env`"), "{said}");
}

/// Asking again and again is held to a caller's rate like any other call, and the refusal is one a client reads.
#[tokio::test]
async fn being_asked_counts_as_a_request_of_its_caller() {
    let (_, mut state, clock) = shop().await;
    state.abuse.api.caller = Some(RateLimit::new(3, 60).unwrap());
    let app = router(state.clone());
    let ada = member(&state, &TeamId::first(), "ada").await;
    for _ in 0..3 {
        asked(&app, &ada, delete("shop")).await;
    }
    let held = call(&app, &ada, delete("shop")).await;
    assert_eq!((&held["resultType"], &held["isError"]), (&json!("complete"), &json!(true)), "{held}");
    assert!(held["content"][0]["text"].as_str().unwrap().contains("(rate_limited)"), "{held}");
    clock.advance(Duration::from_secs(61));
    asked(&app, &ada, delete("shop")).await;
}

async fn stands(app: &Router, token: &str, task: &Value) -> Value {
    let answered = newest(app, AUTH, Some(token), "tasks/get", json!({"taskId": task}), &able()).await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    answered.json()
}

async fn deploy(app: &Router, token: &str) -> Value {
    deploy_of(app, token, "main").await
}

async fn deploy_of(app: &Router, token: &str, branch: &str) -> Value {
    let begun =
        call(app, token, json!({"name": "deploy", "arguments": {"name": "shop", "branch": branch}})).await;
    assert_eq!((&begun["resultType"], &begun["status"]), (&json!("task"), &json!("working")), "{begun}");
    begun["taskId"].clone()
}

async fn only_deployment(app: &Router) -> String {
    let (_, all) = authed(app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(all.as_array().unwrap().len(), 1, "one call, one deployment: {all}");
    all[0]["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_deploy_is_a_task_until_its_build_ends_and_then_what_it_answers() {
    let (app, state, _) = shop().await;
    let task = deploy(&app, TOKEN).await;
    let still = stands(&app, TOKEN, &task).await["result"].clone();
    assert_eq!((&still["resultType"], &still["status"]), (&json!("complete"), &json!("working")), "{still}");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let id = RevisionId::parse(only_deployment(&app).await.as_str()).unwrap();
    let failed = BuildEnd::Failed("`npm run build` exited with 1".to_owned());
    state.deployments().finish(&project.id, &id, failed, Vec::new(), None, None).await.unwrap();
    let ended = stands(&app, TOKEN, &task).await["result"].clone();
    assert_eq!(
        (&ended["status"], &ended["result"]["isError"]),
        (&json!("completed"), &json!(true)),
        "{ended}"
    );
    let answer = ended["result"]["content"][0]["text"].as_str().unwrap();
    assert!(answer.contains("exited with 1") && answer.contains(id.as_str()), "{answer}");
}

/// A client that knows no tasks is answered as before, in the newest revision too.
#[tokio::test]
async fn a_deploy_answers_at_once_where_the_client_takes_no_task() {
    let (app, _, _) = shop().await;
    let params = json!({"name": "deploy", "arguments": {"name": "shop"}});
    let answered = newest(&app, AUTH, Some(TOKEN), "tools/call", params, &json!({})).await.json();
    assert_eq!(answered["result"]["resultType"], "complete", "{answered}");
    assert!(answered["result"]["content"][0]["text"].as_str().unwrap().contains("building"));
}

#[tokio::test]
async fn a_command_is_a_task_until_it_ends_and_giving_up_on_it_stops_nothing() {
    let (app, _, _) = shop().await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let report = |id: &Value| format!("/v1/agent/jobs/{}/report", id.as_str().unwrap());
    let done = json!({"server": "srv_1", "succeeded": true});
    agent(&app, &report(&claimed["job"]["id"]), done.clone()).await;
    let run = json!({"name": "run_command", "arguments": {"name": "shop", "command": "node migrate.js"}});
    let question = asked(&app, TOKEN, run.clone()).await;
    let task = call(&app, TOKEN, yes(run, &question)).await["taskId"].clone();
    assert_eq!(stands(&app, TOKEN, &task).await["result"]["statusMessage"], "queued");
    let left = newest(&app, AUTH, Some(TOKEN), "tasks/cancel", json!({"taskId": task}), &able()).await;
    assert_eq!(left.json()["result"]["resultType"], "complete", "{}", left.body);
    let (_, claimed) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "runs": true})).await;
    assert_eq!(claimed["job"]["work"]["command"], "node migrate.js", "it goes on: {claimed}");
    agent(&app, &report(&claimed["job"]["id"]), done).await;
    let ended = stands(&app, TOKEN, &task).await;
    assert_eq!(ended["result"]["result"]["isError"], false, "{ended}");
}

/// A task is its caller's token's alone, read each time as that token may read now: nothing of one is said to another
/// member, to a narrower token of the same person's, of another team, or once its day is over.
#[tokio::test]
async fn a_task_is_nobodys_but_the_tokens_it_was_given_to() {
    let (app, state, clock) = shop().await;
    let ada = member(&state, &TeamId::first(), "ada").await;
    let bob = member(&state, &TeamId::first(), "bob").await;
    let elsewhere = member(&state, &TeamId::parse("team_b").unwrap(), "eve").await;
    let made = json!({"name": "ci", "project": "shop"});
    let (_, narrow) = api(&app, Method::POST, "/v1/tokens", Some(made), Some(&ada)).await;
    let (id, narrow) = (narrow["id"].as_str().unwrap(), narrow["token"].as_str().unwrap());
    let task = deploy(&app, &ada).await;
    let text = task.as_str().unwrap();
    let forged = json!(format!("{}A{}", &text[..4], &text[5..]));
    let mut words = std::collections::BTreeSet::new();
    for (token, task) in [
        (bob.as_str(), &task),
        (elsewhere.as_str(), &task),
        (narrow, &task),
        (TOKEN, &task),
        (ada.as_str(), &forged),
        (ada.as_str(), &json!("rev_1")),
        (ada.as_str(), &json!("")),
    ] {
        words.insert(stands(&app, token, task).await["error"].to_string());
        let params = json!({"taskId": task});
        let left = newest(&app, AUTH, Some(token), "tasks/cancel", params, &able()).await.json();
        words.insert(left["error"].to_string());
    }
    assert_eq!(words.len(), 1, "whose it is, and that it is, is not said: {words:?}");
    assert!(words.first().unwrap().contains("-32602"), "{words:?}");
    assert_eq!(stands(&app, &ada, &task).await["result"]["status"], "working");

    let its_own = deploy_of(&app, narrow, "a-preview").await;
    api(&app, Method::DELETE, &format!("/v1/tokens/{id}"), None, Some(&ada)).await;
    let gone = newest(&app, AUTH, Some(narrow), "tasks/get", json!({"taskId": its_own}), &able()).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    clock.advance(Duration::from_secs(24 * 60 * 60 + 1));
    assert_eq!(stands(&app, &ada, &task).await["error"]["code"], -32602);
}

/// Each word on a task is a request to the API, held to its caller's rate as it is, and one that never comes costs
/// nothing: there is nothing kept to be asked after.
#[tokio::test]
async fn asking_after_a_task_is_held_to_its_callers_rate() {
    let (_, mut state, _) = shop().await;
    state.abuse.api.caller = Some(RateLimit::new(3, 60).unwrap());
    let app = router(state.clone());
    let ada = member(&state, &TeamId::first(), "ada").await;
    let task = deploy(&app, &ada).await;
    for _ in 0..2 {
        assert_eq!(stands(&app, &ada, &task).await["result"]["status"], "working");
    }
    let held = stands(&app, &ada, &task).await;
    assert_eq!(held["error"]["code"], -32603, "{held}");
    assert!(held["error"]["message"].as_str().unwrap().contains("(rate_limited)"), "{held}");
}

/// The key that makes a retry happen once does so for a call its person said yes to, and for one that is a task.
#[tokio::test]
async fn a_retry_with_the_same_key_happens_once() {
    let (app, _, _) = shop().await;
    let keyed = json!({"name": "deploy", "arguments": {"name": "shop", "idempotency_key": "deploy-1"}});
    for _ in 0..2 {
        assert_eq!(call(&app, TOKEN, keyed.clone()).await["resultType"], "task");
    }
    only_deployment(&app).await;
}

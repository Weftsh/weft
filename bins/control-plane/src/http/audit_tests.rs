//! The audit trail's refusals and secret reads (decision 0190): a request refused is written down with why, once a
//! minute for each caller and operation; a read that hands out a secret is written down; no other read is.

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_fakes::{FakeGitHub, ManualClock};
use weft_contracts::OPERATIONS;
use weft_domain::{Activity, TeamId};
use weft_ports::ActivityStore;

use super::super::router;
use super::app_key_tests::{claimed_env_in, key_in};
use super::asked_at_github::tests::{confirmed_at_github, person};
use super::oauth::tests::{browser, let_in, send};
use super::tests::{State, TOKEN, call, state};

const SET: &str = "/v1/projects/shop/env/API_KEY";

/// A control plane on a clock the test moves, with the project `shop`.
async fn with_shop() -> (axum::Router, State, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    (app, state, clock)
}

async fn trail(state: &State, team: &str) -> Vec<Activity> {
    state.activity.recent(&TeamId::parse(team).unwrap(), 50).await.unwrap()
}

async fn agent_token(app: &axum::Router) -> String {
    let made = json!({"name": "claude", "project": "shop"});
    let (_, made) = call(app, Method::POST, "/v1/tokens", Some(made), Some(TOKEN)).await;
    made["token"].as_str().unwrap().to_owned()
}

/// The attack: an agent token sends what it may not, again and again, to push the team's changes out of sight.
#[tokio::test]
async fn writes_down_a_refusal_with_why_once_a_minute_however_often_it_is_sent() {
    let (app, state, clock) = with_shop().await;
    let claude = agent_token(&app).await;
    let secret = json!({"value": "s3cr3t-value"});
    let mut said = String::new();
    for _ in 0..20 {
        let (status, refused) = call(&app, Method::PUT, SET, Some(secret.clone()), Some(&claude)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        said = refused["message"].as_str().unwrap().to_owned();
    }
    let rollback =
        call(&app, Method::POST, "/v1/projects/shop/rollback", Some(json!({})), Some(&claude)).await;
    assert_eq!(rollback.0, StatusCode::FORBIDDEN, "{}", rollback.1);
    let entries = trail(&state, "team_default").await;
    let refused: Vec<&Activity> = entries.iter().filter(|e| e.what.ends_with("(refused)")).collect();
    let what: Vec<&str> = refused.iter().map(|e| e.what.as_str()).collect();
    assert_eq!(
        what,
        ["projects.rollback /v1/projects/shop/rollback (refused)", &format!("env.set {SET} (refused)")],
        "one a minute for each operation: {entries:?}"
    );
    let set = refused[1];
    assert!(set.by.starts_with("agent token claude ("), "{}", set.by);
    assert_eq!((set.why.as_str(), set.done), (said.as_str(), false), "why, as the caller was told");
    assert!(
        entries.iter().any(|e| e.what == "projects.create /v1/projects"),
        "the team's change is in sight"
    );
    assert!(entries.iter().all(|e| !e.what.contains("s3cr3t") && !e.why.contains("s3cr3t")));
    clock.advance(Duration::from_secs(59));
    call(&app, Method::PUT, SET, Some(secret.clone()), Some(&claude)).await;
    assert_eq!(trail(&state, "team_default").await.len(), entries.len(), "still within the minute");
    clock.advance(Duration::from_secs(1));
    call(&app, Method::PUT, SET, Some(secret), Some(&claude)).await;
    let again = trail(&state, "team_default").await;
    assert_eq!(again.len(), entries.len() + 1, "a minute on, it is written again: {again:?}");
}

#[tokio::test]
async fn writes_down_each_caller_refused_apart_and_a_refused_read_too() {
    let (app, state, _) = with_shop().await;
    let claude = agent_token(&app).await;
    let team = TeamId::first();
    let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
    let member =
        state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token;
    for token in [&member, &claude, &member] {
        assert_eq!(call(&app, Method::GET, "/v1/abuse", None, Some(token)).await.0, StatusCode::FORBIDDEN);
    }
    let entries = trail(&state, "team_default").await;
    let by: Vec<&str> =
        entries.iter().filter(|e| e.what == "abuse.list /v1/abuse (refused)").map(|e| &*e.by).collect();
    assert_eq!(by.len(), 2, "the member and the agent token, once each: {entries:?}");
    assert!(by.contains(&"octocat"), "{by:?}");
    let refused = |e: &&Activity| e.what.ends_with("(refused)");
    assert!(entries.iter().filter(refused).all(|e| e.why.contains("operator")), "{entries:?}");
}

#[tokio::test]
async fn writes_down_an_apps_own_key_refused_though_not_what_it_may_do() {
    let state = state();
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    let key = key_in(&env);
    let jobs = "/v1/projects/shop/jobs";
    assert_eq!(
        call(&app, Method::POST, jobs, Some(json!({"path": "/a"})), Some(&key)).await.0,
        StatusCode::OK
    );
    assert_eq!(call(&app, Method::GET, jobs, None, Some(&key)).await.0, StatusCode::FORBIDDEN);
    let entries = trail(&state, "team_default").await;
    let by_the_app: Vec<&str> =
        entries.iter().filter(|e| e.by.contains("'s app")).map(|e| &*e.what).collect();
    assert_eq!(
        by_the_app,
        ["jobs.list /v1/projects/shop/jobs (refused)"],
        "its own traffic is not: {entries:?}"
    );
}

#[tokio::test]
async fn writes_down_a_read_that_hands_out_a_secret_and_no_other_read() {
    let (app, state, _) = with_shop().await;
    call(&app, Method::PUT, SET, Some(json!({"value": "s3cr3t-value"})), Some(TOKEN)).await;
    let (status, pulled) =
        call(&app, Method::GET, "/v1/projects/shop/env/values/production", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{pulled}");
    call(&app, Method::GET, "/v1/projects/shop/env", None, Some(TOKEN)).await;
    call(&app, Method::GET, "/v1/projects/shop", None, Some(TOKEN)).await;
    let entries = trail(&state, "team_default").await;
    let what: Vec<&str> = entries.iter().map(|e| e.what.as_str()).collect();
    assert_eq!(
        what,
        [
            "env.pull /v1/projects/shop/env/values/production",
            &format!("env.set {SET}"),
            "projects.create /v1/projects"
        ]
    );
    assert!(
        entries[0].done && entries[0].by == "the operator's token" && !entries[0].what.contains("s3cr3t")
    );
}

/// The attack: an app that was broken into asks for every operation there is, its own key refused nearly all of them, to
/// push what was changed out of the log a team would look in.
#[tokio::test]
async fn an_app_refused_everything_there_is_leaves_the_team_s_changes_in_sight() {
    let mut state = state();
    state.clock = Arc::new(ManualClock::at(1_000_000));
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    let key = key_in(&env);
    let mut refused = 0;
    for op in OPERATIONS {
        let path = op.path.replace("{name}", "shop").replace(['{', '}'], "");
        let method = Method::from_bytes(op.method.as_str().as_bytes()).unwrap();
        let (status, _) = call(&app, method, &path, None, Some(&key)).await;
        refused += usize::from(status == StatusCode::FORBIDDEN);
    }
    assert!(refused > 100, "the attack asks for what it may not: {refused}");
    let (_, log) = call(&app, Method::GET, "/v1/activity", None, Some(TOKEN)).await;
    let what: Vec<&str> = log.as_array().unwrap().iter().filter_map(|e| e["what"].as_str()).collect();
    assert!(what.contains(&"projects.create /v1/projects"), "{what:?}");
    let refusals = what.iter().filter(|what| what.ends_with("(refused)")).count();
    assert_eq!(refusals, 6, "five, and a word that there were more: {what:?}");
    assert_eq!(what.first(), Some(&"asked for more (refused)"));
}

/// Nor does one that is patient, or one that asks what a change would do and makes none.
#[tokio::test]
async fn neither_an_hour_of_refusals_nor_of_dry_runs_hides_a_change() {
    let (app, state, clock) = with_shop().await;
    let claude = agent_token(&app).await;
    for minute in 0..60 {
        call(&app, Method::PUT, SET, Some(json!({"value": "x"})), Some(&claude)).await;
        let dry = json!({"value": "x", "environments": "preview", "dry_run": true});
        assert_eq!(
            call(&app, Method::PUT, SET, Some(dry), Some(&claude)).await.0,
            StatusCode::OK,
            "{minute}"
        );
        clock.advance(Duration::from_secs(60));
    }
    assert!(trail(&state, "team_default").await.iter().all(|e| !e.done), "the newest 50 are all of those");
    let (_, log) = call(&app, Method::GET, "/v1/activity", None, Some(TOKEN)).await;
    let what: Vec<&str> = log.as_array().unwrap().iter().filter_map(|e| e["what"].as_str()).collect();
    assert!(what.contains(&"projects.create /v1/projects"), "{what:?}");
}

/// A path whose escapes stand for nothing is refused before anything is asked of it, so the log holds no entry a
/// browser cannot read: `decodeURIComponent` throws on each of these.
#[tokio::test]
async fn a_path_that_cannot_be_read_is_refused_and_not_written_down() {
    let state = state();
    let (app, env) = claimed_env_in(state.clone(), "main").await;
    let key = key_in(&env);
    let before = trail(&state, "team_default").await.len();
    for escapes in ["%FF", "%ZZ", "%", "%2", "a%C3", "%u0041"] {
        for (method, path) in [(Method::POST, "/v1/abuse/takedowns/"), (Method::DELETE, "/v1/projects/")] {
            let (status, said) = call(&app, method, &format!("{path}{escapes}"), None, Some(&key)).await;
            assert_eq!(
                (status, &said["code"]),
                (StatusCode::BAD_REQUEST, &json!("invalid_input")),
                "{escapes}: {said}"
            );
        }
    }
    assert_eq!(trail(&state, "team_default").await.len(), before);
    let (status, said) = call(&app, Method::DELETE, "/v1/projects/caf%C3%A9%20%25", None, Some(&key)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "one that can be is judged as any is: {said}");
}

/// An MCP client acts with all that its member may do, so what a planted line of a log had it do must not read as the
/// person's own: the log names the client and its token, and so does the list a person revokes it from.
#[tokio::test]
async fn names_the_mcp_client_that_acted_beside_the_member_it_acted_for() {
    let state = state();
    let app = router(state.clone());
    let client = let_in(&state, &app, "octocat").await;
    let made = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "create_project", "arguments": {"name": "shop", "repo": "acme/shop"}}});
    let bearer = format!("Bearer {client}");
    let made =
        send(&app, Method::POST, "/v1/mcp", &[("authorization", &bearer)], &made.to_string()).await.json();
    assert_eq!(made["result"]["isError"], false, "{made}");
    let team = TeamId::first();
    let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
    let own = state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token;
    let blog = json!({"name": "blog", "repo": "acme/blog"});
    assert_eq!(call(&app, Method::POST, "/v1/projects", Some(blog), Some(&own)).await.0, StatusCode::CREATED);

    let (_, listed) = call(&app, Method::GET, "/v1/tokens", None, Some(&own)).await;
    let clients: Vec<_> = listed.as_array().unwrap().iter().map(|t| t["client"].as_str()).collect();
    assert_eq!(clients.iter().flatten().collect::<Vec<_>>(), [&"Claude Code"], "{listed}");
    let id =
        listed.as_array().unwrap().iter().find(|t| t["client"].is_string()).unwrap()["id"].as_str().unwrap();
    let entries = trail(&state, "team_default").await;
    let by: Vec<&str> =
        entries.iter().filter(|e| e.what == "projects.create /v1/projects").map(|e| &*e.by).collect();
    assert_eq!(by, ["octocat", format!("octocat, through \"Claude Code\" ({id})").as_str()], "{entries:?}");
}

/// Neither is an operation of the contract, and either is all its person may do for 90 days: who took one, and which.
#[tokio::test]
async fn writes_down_each_personal_token_made_and_never_the_token() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let app = router(state.clone());
    let client = let_in(&state, &app, "octocat").await;
    let jar = browser(&state, "octocat", true).await;
    let asked = "port=50123&state=abcdef0123456789abcd";
    let from_the_page = [("cookie", jar.as_str()), ("origin", "http://cp.weft.test")];
    let sent = send(&app, Method::POST, "/v1/auth/cli", &from_the_page, asked).await;
    let back = confirmed_at_github(&app, &github, &jar, &sent, person("octocat")).await;
    let token = super::pages::form_field(back.split_once('?').unwrap().1, "token").unwrap();
    // A code sent again makes no token, and a browser signed in as nobody takes none back: neither is written.
    assert!(send(&app, Method::POST, "/v1/auth/cli", &[], asked).await.location().is_empty());
    let entries = trail(&state, "team_default").await;
    let said: Vec<(&str, &str)> =
        entries.iter().filter(|e| e.what.contains(": token tok_")).map(|e| (&*e.by, &*e.what)).collect();
    assert_eq!(said.len(), 2, "one line for each token made: {entries:?}");
    assert!(
        said.iter().all(|(by, what)| *by == "octocat" && what.ends_with("works for 90 days")),
        "{said:?}"
    );
    assert!(said[0].1.starts_with("signed in with `weft login`: token tok_"), "{said:?}");
    assert!(
        said[1].1.starts_with("let an MCP client calling itself \"Claude Code\" act for them"),
        "{said:?}"
    );
    let written = format!("{entries:?}");
    assert!(!written.contains(&token) && !written.contains(&client), "{written}");
}

/// Asked to remove what is not there, an operation answers as if it had, and the log said that it had: "deleted the network
/// other" of one that never was. Every operation that removes something is asked here for what the team does not have.
#[tokio::test]
async fn a_removal_of_what_is_not_there_is_not_written_down_as_done() {
    let (app, state, _) = with_shop().await;
    let mut answered = Vec::new();
    for op in OPERATIONS.iter().filter(|op| op.method == weft_contracts::Method::Delete) {
        let part = |part: &str| match part {
            // The project is there where the operation is on something of it, and not where it is what is removed.
            "{name}" if !op.path.ends_with("{name}") => "shop".to_owned(),
            "{key}" => "OTHER".to_owned(),
            "{address}" => "other@example.com".to_owned(),
            "{domain}" => "www.other.example".to_owned(),
            named if named.starts_with('{') => "other".to_owned(),
            written => written.to_owned(),
        };
        let path = op.path.split('/').map(part).collect::<Vec<_>>().join("/");
        let (status, answer) = call(&app, Method::DELETE, &path, None, Some(TOKEN)).await;
        let newest = trail(&state, "team_default").await.into_iter().next().unwrap();
        assert!(!newest.done || !newest.what.starts_with(op.id), "{newest:?} of an answer {status} {answer}");
        if status.is_success() {
            assert_eq!(newest.what, format!("{} {path} (nothing there, not done)", op.id));
            answered.push(op.id);
        }
    }
    for id in ["networks.delete", "marketplace.delete", "tokens.revoke", "members.remove", "env.unset"] {
        assert!(answered.contains(&id), "{id} answers a removal of nothing as done: {answered:?}");
    }
}

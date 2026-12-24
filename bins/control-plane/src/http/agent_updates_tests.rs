//! Agent updates over HTTP (decision 0069): what a claim is told, and the operator's view and kill switch, which
//! every other token tries and is refused.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::ServerKeys;
use weft_domain::{EmailAddress, ServerId, TeamId, cohort};
use weft_ports::{ActivityStore as _, AlertStore as _, Clock as _, ProjectStore as _, ServerStore as _};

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
    // Nothing waits for either to take the release, so the operator is told of both: installed again, they move.
    let stuck =
        |server: &str, version: &str| json!({"server": server, "team": "team_default", "version": version});
    assert_eq!(view["cannot_update"], json!([stuck("srv_1", "1.3.0"), stuck("srv_2", "unknown")]));
    assert_eq!(view.get("stage"), None, "nothing has moved: {view}");
}

/// It could put no build live and is no server to place an app on, so it is told of the release and nothing else, and
/// its server reads offline until it reads its table again.
#[tokio::test]
async fn an_agent_that_cannot_read_its_routing_table_is_told_of_the_release_and_given_no_work() {
    let clock = std::sync::Arc::new(weft_adapter_fakes::ManualClock::at(1_000_000));
    let mut state = releasing();
    state.clock = clock.clone();
    let app = router(state.clone());
    let hello = json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true, "memory_mb": 2048});
    claim(&app, json!({"server": "srv_1", "version": "1.3.0", "memory_mb": 2048})).await;
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let (status, started) =
        call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let seen = state.servers.list(&TeamId::first()).await.unwrap()[0].last_seen;
    clock.advance(std::time::Duration::from_secs(30));

    let mut unread = hello.clone();
    unread["routes_unread"] = json!("cannot read its routing table: invalid type: map, expected a string");
    let told = claim(&app, unread.clone()).await;
    assert_eq!((&told["update"]["action"], told.get("job")), (&json!("take"), None), "{told}");
    assert_eq!(state.servers.list(&TeamId::first()).await.unwrap()[0].last_seen, seen, "no heartbeat");
    // Another team's agent, or one nobody has heard of, asks for nothing by naming a server.
    unread["server"] = json!("srv_9");
    assert_eq!(claim(&app, unread).await.get("update"), None);

    let reads = json!({"server": "srv_1", "version": "1.4.0", "memory_mb": 2048});
    assert!(claim(&app, reads).await["job"].is_object(), "once it reads its table, it is given its work");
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

/// Its team reads which apps elsewhere: the operator is told how many, each once.
#[tokio::test]
async fn sends_a_server_back_that_says_the_release_broke_its_apps_and_names_none_of_them() {
    let app = router(releasing());
    let runs = |version: &str| json!({"server": "srv_1", "version": version, "updates_itself": true});
    claim(&app, runs("1.3.0")).await;
    let mut silent = runs("1.4.0");
    silent["apps_silent"] = json!({"version": "1.4.0", "projects": []});
    assert_eq!(claim(&app, silent.clone()).await.get("update"), None, "it names no project");
    silent["apps_silent"]["projects"] = json!(["prj_shop", "prj_blog", "prj_shop"]);
    // A renewal says all that a claim does: nothing of it reaches the rollout, which a job is no part of.
    call(&app, Method::POST, "/v1/agent/jobs/job_1/renew", Some(silent.clone()), Some(AGENT_TOKEN)).await;
    let rollout = || async { call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await.1 };
    assert_eq!(rollout().await["took"][0]["health"], "healthy");

    assert_eq!(claim(&app, silent).await["update"], json!({"action": "go_back"}));
    let view = rollout().await;
    let why = "runs 1.4.0, but 2 app(s) that answered before it no longer do";
    assert_eq!((&view["took"][0]["health"], &view["took"][0]["detail"]), (&json!("unhealthy"), &json!(why)));
    assert_eq!(view["halted_because"], format!("srv_1 {why}"));
    assert!(!view.to_string().contains("prj_"), "{view}");
    assert_eq!(claim(&app, runs("1.4.0")).await["update"], json!({"action": "go_back"}), "until it has");
    assert_eq!(claim(&app, runs("1.3.0")).await.get("update"), None);
}

/// A server on trial as the control plane was away goes back by itself and says so: it is told to take it again. One of
/// before this says it in words alone, and halts the rollout as it did.
#[tokio::test]
async fn offers_the_release_again_to_a_server_nobody_was_there_to_answer() {
    for (unanswered, told) in [(json!(true), json!("take")), (Value::Null, Value::Null)] {
        let clock = std::sync::Arc::new(weft_adapter_fakes::ManualClock::at(1_000_000));
        let mut state = releasing();
        state.clock = clock.clone();
        let app = router(state);
        claim(&app, json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true})).await;
        clock.advance(std::time::Duration::from_secs(360));
        let mut went_back = json!({"version": "1.4.0", "why": "no claim was answered"});
        if unanswered == true {
            went_back["unanswered"] = unanswered;
        }
        let back =
            json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true, "went_back": went_back});
        assert_eq!(claim(&app, back).await["update"]["action"], told);
        let (_, view) = call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await;
        assert_eq!(view["halted"], told.is_null(), "{view}");
    }
}

/// A server's own key, for a server of another team than the operator's agent token acts for.
fn outsiders_key(state: &super::tests::State, server: &ServerId) -> String {
    ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::parse("team_other").unwrap(), server)
}

async fn claim_with(app: &axum::Router, key: &str, hello: Value) -> Value {
    let (status, claimed) = call(app, Method::POST, "/v1/agent/claim", Some(hello), Some(key)).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    claimed
}

/// The attack: a server of one team takes a release every other team's servers already run, and says it went back.
#[tokio::test]
async fn one_teams_server_cannot_send_another_teams_servers_back() {
    let clock = std::sync::Arc::new(weft_adapter_fakes::ManualClock::at(1_000_000));
    let mut state = releasing();
    state.clock = clock.clone();
    let theirs = outsiders_key(&state, &ServerId::parse("srv_9").unwrap());
    let app = router(state);
    let ours = |version: &str| json!({"server": "srv_1", "version": version, "updates_itself": true});
    assert_eq!(claim(&app, ours("1.3.0")).await["update"]["action"], "take");
    assert_eq!(claim(&app, ours("1.4.0")).await.get("update"), None, "it runs the release");
    clock.advance(std::time::Duration::from_secs(weft_domain::SOAK_SECONDS));
    let old = json!({"server": "srv_9", "version": "0.0.1", "updates_itself": true});
    assert_eq!(claim_with(&app, &theirs, old).await["update"]["action"], "take");
    let back = json!({"server": "srv_9", "version": "0.0.1", "updates_itself": true,
        "went_back": {"version": "1.4.0", "why": "x"}});
    assert_eq!(claim_with(&app, &theirs, back).await.get("update"), None);
    assert_eq!(claim(&app, ours("1.4.0")).await.get("update"), None, "another team's server decides nothing");
    let (_, view) = call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await;
    assert_eq!((&view["halted"], &view["held_back"]), (&json!(false), &json!(["team_other"])), "{view}");
}

/// The attack: a server of one team says that a release broke the app of another team's project, to read its name. The
/// name is in neither team's log, in no mail, in no line the control plane writes and not in the operator's view.
#[tokio::test]
async fn a_server_that_names_another_teams_project_learns_nothing_of_it() {
    weft_testkit::traced::heard_on_every_thread();
    let state = releasing();
    let (theirs, now) = (TeamId::parse("team_other").unwrap(), state.clock.now());
    let key = outsiders_key(&state, &ServerId::parse("srv_9").unwrap());
    let app = router(state.clone());
    let made = json!({"name": "zebrafinch", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(made), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    let ours = state.projects.list(&TeamId::first()).await.unwrap()[0].id.clone();
    for (team, digest) in [(&TeamId::first(), "one"), (&theirs, "two")] {
        let ops = EmailAddress::parse("ops@example.com").unwrap();
        let until = now.plus(std::time::Duration::from_secs(3600));
        state.activity.add_address(team, &ops, digest, now, until).await.unwrap();
        state.activity.confirm(digest, now).await.unwrap().unwrap();
    }
    let runs = |version: &str| json!({"server": "srv_9", "version": version, "updates_itself": true});
    assert_eq!(claim_with(&app, &key, runs("1.3.0")).await["update"]["action"], "take");
    let mut silent = runs("1.4.0");
    silent["apps_silent"] =
        json!({"version": "1.4.0", "projects": [ours.as_str(), "prj_none", ours.as_str()]});
    let (told, lines) = weft_testkit::traced::traced_through(claim_with(&app, &key, silent)).await;
    assert_eq!(told["update"], json!({"action": "go_back"}));

    let log = state.activity.recent(&theirs, 100).await.unwrap();
    let why = "2 apps answered before it took 1.4.0, and have not for ten minutes since";
    assert_eq!(log.iter().map(|entry| entry.why.as_str()).collect::<Vec<_>>(), [why]);
    let far = now.plus(std::time::Duration::from_secs(3600));
    let mailed = state.activity.claim_alerts(far, std::time::Duration::from_secs(60), 100).await.unwrap();
    assert_eq!(mailed.iter().map(|alert| &alert.entry.team).collect::<Vec<_>>(), [&theirs]);
    let own = state.activity.recent(&TeamId::first(), 100).await.unwrap();
    assert!(!own.iter().any(|entry| entry.what.contains("srv_9")), "{own:?}");
    let (_, view) = call(&app, Method::GET, "/v1/agents/rollout", None, Some(TOKEN)).await;
    let seen = format!("{log:?}{mailed:?}{lines:?}{view}");
    assert!(!seen.contains("zebrafinch") && !seen.contains(ours.as_str()), "{seen}");
}

/// The attack: the server the canary would reach first says it can take a release, and never what it runs, so it is
/// never told to.
#[tokio::test]
async fn a_server_that_does_not_say_its_version_keeps_the_release_from_nobody() {
    let state = releasing();
    let ours = ServerId::parse("srv_1").unwrap();
    let mut ids = (2..).map(|n| ServerId::parse(&format!("srv_{n}")).unwrap());
    let first = ids.find(|id| cohort(id) < cohort(&ours)).unwrap();
    let theirs = outsiders_key(&state, &first);
    let app = router(state);
    claim_with(&app, &theirs, json!({"server": first.as_str(), "updates_itself": true})).await;
    let hello = json!({"server": "srv_1", "version": "1.3.0", "updates_itself": true});
    assert_eq!(claim(&app, hello).await["update"]["action"], "take");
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

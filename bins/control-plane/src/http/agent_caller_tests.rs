//! Each server's key acts for its own server and team alone (decision 0041): the attacks a key holder could try.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_crypto::Ed25519Signer;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};
use weft_ports::{HygieneStore, ServerStore};

use super::super::router;
use super::super::secret_key_tests::claimed_as;
use super::super::tests::{AGENT_TOKEN, TOKEN, call, state};

fn key_for(state: &crate::state::AppState<crate::state::InMemory>, team: &str, server: &str) -> String {
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    keys.issue(&TeamId::parse(team).unwrap(), &ServerId::parse(server).unwrap())
}

/// A control plane with the project `shop` and its deploy waiting for a server.
async fn waiting_deploy() -> (axum::Router, crate::state::AppState<crate::state::InMemory>) {
    let state = state();
    let app = router(state.clone());
    let project = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
    call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    (app, state)
}

async fn as_agent(app: &axum::Router, key: &str, path: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, path, Some(body), Some(key)).await
}

#[tokio::test]
async fn a_servers_key_claims_renews_and_reports_as_that_server() {
    let (app, state) = waiting_deploy().await;
    let key = key_for(&state, "team_default", "srv_1");
    let (status, claimed) = as_agent(&app, &key, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    assert_eq!(status, StatusCode::OK);
    let id = claimed["job"]["id"].as_str().expect("srv_1 is given the build").to_owned();
    let renew = format!("/v1/agent/jobs/{id}/renew");
    assert_eq!(as_agent(&app, &key, &renew, json!({"server": "srv_1"})).await.0, StatusCode::OK);
    let report = format!("/v1/agent/jobs/{id}/report");
    let done = json!({"server": "srv_1", "succeeded": true});
    assert_eq!(as_agent(&app, &key, &report, done).await.0, StatusCode::OK);
}

#[tokio::test]
async fn refuses_a_servers_key_that_says_it_is_another_server() {
    let (app, state) = waiting_deploy().await;
    let (mine, theirs) = (key_for(&state, "team_default", "srv_1"), key_for(&state, "team_default", "srv_2"));
    let (_, claimed) = as_agent(&app, &theirs, "/v1/agent/claim", json!({"server": "srv_2"})).await;
    let id = claimed["job"]["id"].as_str().expect("srv_2 is given the build").to_owned();
    for (path, body) in [
        ("/v1/agent/claim".to_owned(), json!({"server": "srv_2"})),
        (format!("/v1/agent/jobs/{id}/renew"), json!({"server": "srv_2"})),
        (format!("/v1/agent/jobs/{id}/report"), json!({"server": "srv_2", "succeeded": false})),
    ] {
        let (status, answer) = as_agent(&app, &mine, &path, body).await;
        assert_eq!((status, answer["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{path}");
    }
    let (status, _) = call(&app, Method::GET, "/v1/agent/routes?server=srv_2", None, Some(&mine)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let logs = json!({"server": "srv_2", "lines": []});
    assert_eq!(as_agent(&app, &mine, "/v1/agent/logs", logs).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn refuses_a_key_changed_or_signed_by_someone_else() {
    let (app, state) = waiting_deploy().await;
    let key = key_for(&state, "team_default", "srv_1");
    let swapped = key.replace("srv_1", "srv_2");
    let forged = ServerKeys { auth: &weft_adapter_crypto::HmacSha256::new("not ours") }
        .issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    for key in [swapped, forged, format!("{key}0")] {
        let (status, _) = as_agent(&app, &key, "/v1/agent/claim", json!({"server": "srv_1"})).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{key}");
    }
}

#[tokio::test]
async fn another_teams_server_sees_none_of_this_teams_work_routes_or_logs() {
    let (app, state) = waiting_deploy().await;
    let outsider = key_for(&state, "team_other", "srv_9");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap().id.to_string();
    let (status, claimed) = as_agent(&app, &outsider, "/v1/agent/claim", json!({"server": "srv_9"})).await;
    assert_eq!((status, &claimed["job"]), (StatusCode::OK, &Value::Null), "shop's build is not theirs");
    let (_, table) = call(&app, Method::GET, "/v1/agent/routes", None, Some(&outsider)).await;
    assert_eq!(table["routes"], json!([]));
    let line = json!({"project": project, "revision": "rev_1", "process": "web", "at": 1, "text": "hi"});
    let (status, kept) =
        as_agent(&app, &outsider, "/v1/agent/logs", json!({"server": "srv_9", "lines": [line]})).await;
    assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(0)));
    let (_, logs) = call(&app, Method::GET, "/v1/projects/shop/logs", None, Some(TOKEN)).await;
    assert_eq!(logs["lines"], json!([]));
}

/// An install script carries an install key (decision 0180), never the server's own key, and one made later each
/// time it is fetched: the server's own key comes only in an answer to the agent that holds one.
#[tokio::test]
async fn the_install_script_carries_an_install_key_made_later_each_time_it_is_fetched() {
    let state = state();
    let app = router(state.clone());
    let (_, connected) =
        call(&app, Method::POST, "/v1/servers", Some(json!({"host": "203.0.113.10"})), Some(TOKEN)).await;
    let id = connected["id"].as_str().unwrap().to_owned();
    let path = format!("/v1/servers/{id}/install-script");
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let mut stamps = Vec::new();
    for _ in 0..2 {
        let (status, fetched) = call(&app, Method::GET, &path, None, Some(TOKEN)).await;
        assert_eq!(status, StatusCode::OK);
        let script = fetched["script"].as_str().unwrap();
        let key = script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).unwrap();
        assert_eq!(keys.check(key), None, "not the server's own key");
        let install = keys.check_install(key).expect("an install key this control plane signed");
        assert_eq!((install.server.as_str(), install.team), (id.as_str(), TeamId::first()));
        assert!(
            !script.contains(&key_for(&state, "team_default", &id)),
            "the server's own key is nowhere in it"
        );
        stamps.push(install.stamp);
    }
    assert!(stamps[1] > stamps[0], "{stamps:?}");
}

/// A server is the team's whose agent first called for it: another team's key naming it is turned away, and
/// the server stays as it was.
#[tokio::test]
async fn another_teams_key_naming_this_teams_server_is_turned_away() {
    let (app, state) = waiting_deploy().await;
    let ours = key_for(&state, "team_default", "srv_1");
    let hello = json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048});
    as_agent(&app, &ours, "/v1/agent/claim", hello).await;
    let theirs = key_for(&state, "team_other", "srv_1");
    let forged = json!({"server": "srv_1", "version": "6.6.6", "memory_mb": 1});
    let (status, answer) = as_agent(&app, &theirs, "/v1/agent/claim", forged).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("another team's server"), "{answer}");
    let servers = state.servers().list(&TeamId::first()).await.unwrap();
    assert_eq!((servers[0].0.agent_version.as_str(), servers[0].0.memory_mb), ("0.1.0", Some(2048)));
}

/// A server is handed its own team's bucket, secret and all, to keep builds in (decision 0046); another team's
/// server gets none of it, and nothing without a key does.
#[tokio::test]
async fn only_the_teams_own_servers_are_handed_its_bucket() {
    let buckets = std::sync::Arc::new(weft_adapter_fakes::FakeBuckets::default());
    buckets.make("acme-weft", "AKIAACME", "s3cr3t-acme");
    let state = state().with_buckets(buckets);
    let app = router(state.clone());
    let bucket = json!({"endpoint": "https://s3.eu-central-1.amazonaws.com", "region": "eu-central-1",
        "bucket": "acme-weft", "access_key_id": "AKIAACME", "secret_access_key": "s3cr3t-acme"});
    assert_eq!(call(&app, Method::PUT, "/v1/storage", Some(bucket), Some(TOKEN)).await.0, StatusCode::OK);
    let ours = key_for(&state, "team_default", "srv_1");
    let (status, handed) = call(&app, Method::GET, "/v1/agent/storage", None, Some(&ours)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(handed["bucket"]["bucket"], "acme-weft");
    assert_eq!(handed["bucket"]["prefix"], "weft");
    assert_eq!(handed["bucket"]["secret_access_key"], "s3cr3t-acme");
    let theirs = key_for(&state, "team_other", "srv_9");
    let (status, handed) = call(&app, Method::GET, "/v1/agent/storage", None, Some(&theirs)).await;
    assert_eq!((status, &handed["bucket"]), (StatusCode::OK, &Value::Null), "{handed}");
    assert_eq!(call(&app, Method::GET, "/v1/agent/storage", None, None).await.0, StatusCode::UNAUTHORIZED);
}

/// A server removed from its team (retired) is done with: its key, which still checks out, reaches nothing on
/// any agent route, its team's bucket least of all; one buried before its agent called in is turned away too.
#[tokio::test]
async fn a_removed_servers_key_reaches_nothing() {
    let state = state();
    let app = router(state.clone());
    let gone = key_for(&state, "team_default", "srv_1");
    let hello = json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048});
    assert_eq!(as_agent(&app, &gone, "/v1/agent/claim", hello).await.0, StatusCode::OK);
    let srv_1 = ServerId::parse("srv_1").unwrap();
    let store = &state.servers;
    let (active, draining) = (weft_domain::Standing::Active, weft_domain::Standing::Draining);
    assert!(store.stand(&srv_1, active, draining, false).await.unwrap());
    assert!(store.retire(&srv_1).await.unwrap());
    let never = ServerId::parse("srv_2").unwrap();
    store.bury(&never, &TeamId::first(), weft_domain::Timestamp::from_millis(1)).await.unwrap();
    for (server, key) in [("srv_1", gone), ("srv_2", key_for(&state, "team_default", "srv_2"))] {
        for (method, path, body) in [
            (Method::POST, "/v1/agent/claim", Some(json!({"server": server}))),
            (Method::GET, "/v1/agent/routes", None),
            (Method::GET, "/v1/agent/storage", None),
            (Method::GET, "/v1/agent/services", None),
            (Method::POST, "/v1/agent/services", Some(json!({"server": server}))),
            (
                Method::POST,
                "/v1/agent/seals",
                Some(json!({"server": server, "object": "", "sha256": "", "bytes": 0})),
            ),
            (Method::POST, "/v1/agent/logs", Some(json!({"server": server, "lines": []}))),
            (Method::POST, "/v1/agent/deliveries/claim", Some(json!({"server": server}))),
        ] {
            let (status, answer) = call(&app, method, path, body, Some(&key)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{server} {path}: {answer}");
            let said = answer["message"].as_str().unwrap();
            assert!(said.contains(&format!("{server} was removed")), "{said}");
        }
    }
}

fn install_key_for(
    state: &crate::state::AppState<crate::state::InMemory>,
    server: &str,
    stamp: u64,
) -> String {
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    keys.issue_install(&TeamId::first(), &ServerId::parse(server).unwrap(), stamp)
}

/// An install key (decision 0180) is answered with the server's own key, however often its answer is lost, for the
/// agent whose key pair its first call was signed with (decision 0181), even once that agent has used the server's own
/// key; for anyone else it is taken, and says how to get the server going again.
#[tokio::test]
async fn an_install_key_works_for_the_agent_that_first_used_it_alone() {
    let (app, state) = waiting_deploy().await;
    let (install, own) = (install_key_for(&state, "srv_1", 5), key_for(&state, "team_default", "srv_1"));
    let (agent, thief) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    for _ in 0..2 {
        let (status, _, handed) = claimed_as(&app, &install, Some(&agent)).await;
        assert_eq!((status, handed.as_deref()), (StatusCode::OK, Some(own.as_str())));
    }
    let (status, _, handed) = claimed_as(&app, &own, Some(&agent)).await;
    assert_eq!((status, handed), (StatusCode::OK, None), "the server's own key needs no other");
    let (status, _, handed) = claimed_as(&app, &install, Some(&agent)).await;
    assert_eq!((status, handed.as_deref()), (StatusCode::OK, Some(own.as_str())), "only its agent signs so");
    let (status, answer, handed) = claimed_as(&app, &install, Some(&thief)).await;
    assert_eq!((status, handed), (StatusCode::UNAUTHORIZED, None), "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("Install the server again"), "{answer}");
    let said = answer["message"].as_str().unwrap();
    assert!(said.contains("For one Weft made in a cloud account"), "no install runs over that one: {said}");
    assert_eq!(
        claimed_as(&app, &own, Some(&agent)).await.0,
        StatusCode::OK,
        "the server goes on with its own key"
    );
}

/// Installing a server again makes a later install key, which binds its new agent's key pair; the older install's key
/// is spent and the old agent's pair opens nothing.
#[tokio::test]
async fn installing_a_server_again_hands_it_a_key_that_works() {
    let (app, state) = waiting_deploy().await;
    let own = key_for(&state, "team_default", "srv_1");
    let (old, new) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    assert_eq!(claimed_as(&app, &install_key_for(&state, "srv_1", 5), Some(&old)).await.0, StatusCode::OK);
    assert_eq!(claimed_as(&app, &own, Some(&old)).await.0, StatusCode::OK);
    let (status, _, handed) = claimed_as(&app, &install_key_for(&state, "srv_1", 6), Some(&new)).await;
    assert_eq!((status, handed.as_deref()), (StatusCode::OK, Some(own.as_str())));
    let spent = claimed_as(&app, &install_key_for(&state, "srv_1", 5), Some(&old)).await;
    assert_eq!(spent.0, StatusCode::UNAUTHORIZED, "{}", spent.1);
    assert!(spent.1["message"].as_str().unwrap().contains("install it again"), "{}", spent.1);
    assert_eq!(
        claimed_as(&app, &own, Some(&old)).await.0,
        StatusCode::UNAUTHORIZED,
        "the agent installed over"
    );
    assert_eq!(claimed_as(&app, &own, Some(&new)).await.0, StatusCode::OK);
}

/// An install key changed by hand, or signed by anyone but this control plane, is no key at all.
#[tokio::test]
async fn refuses_an_install_key_changed_or_signed_by_someone_else() {
    let (app, state) = waiting_deploy().await;
    let install = install_key_for(&state, "srv_1", 5);
    let forged = ServerKeys { auth: &weft_adapter_crypto::HmacSha256::new("not ours") }.issue_install(
        &TeamId::first(),
        &ServerId::parse("srv_1").unwrap(),
        5,
    );
    let later = install.replace(".5.", ".6.");
    for key in [later, forged, format!("{install}0"), install.replace("wse1.", "wsa1.")] {
        let (status, answer, handed) = claimed_as(&app, &key, Some(&Ed25519Signer::ephemeral())).await;
        assert_eq!((status, handed), (StatusCode::UNAUTHORIZED, None), "{key}: {answer}");
    }
}

/// A removed server's install key reaches nothing, as its own key does not.
#[tokio::test]
async fn a_removed_servers_install_key_reaches_nothing() {
    let state = state();
    let app = router(state.clone());
    let srv_1 = ServerId::parse("srv_1").unwrap();
    let hello = json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048});
    let own = key_for(&state, "team_default", "srv_1");
    assert_eq!(as_agent(&app, &own, "/v1/agent/claim", hello).await.0, StatusCode::OK);
    let (active, draining) = (weft_domain::Standing::Active, weft_domain::Standing::Draining);
    assert!(state.servers.stand(&srv_1, active, draining, false).await.unwrap());
    assert!(state.servers.retire(&srv_1).await.unwrap());
    let agent = Ed25519Signer::ephemeral();
    let (status, answer, handed) = claimed_as(&app, &install_key_for(&state, "srv_1", 9), Some(&agent)).await;
    assert_eq!((status, handed), (StatusCode::FORBIDDEN, None), "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("srv_1 was removed"), "{answer}");
}

/// The operator's agent token may name any server, but what it says is kept for the first team: naming another team's
/// server, as an `agent.env` copied by hand can, takes nothing of it, whether or not it has spoken yet.
#[tokio::test]
async fn the_operators_token_says_nothing_of_another_teams_server() {
    let state = state();
    let app = router(state.clone());
    let theirs = key_for(&state, "team_other", "srv_9");
    let hello = json!({"server": "srv_9", "version": "0.1.0", "memory_mb": 2048});
    assert_eq!(as_agent(&app, &theirs, "/v1/agent/claim", hello).await.0, StatusCode::OK);
    let hygiene = |version: &str| {
        json!({"server": "srv_9", "hygiene": {"reboot_required": false, "unattended_upgrades": "active",
               "agent_version": version}})
    };
    let apps = json!({"server": "srv_9", "apps": [], "tls": []});
    for (path, word) in [("/v1/agent/hygiene", hygiene("9.9.9")), ("/v1/agent/apps", apps.clone())] {
        let (status, answer) = as_agent(&app, AGENT_TOKEN, path, word).await;
        assert_eq!((status, answer["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{path}");
        assert!(answer["message"].as_str().unwrap().contains("another team's server"), "{answer}");
    }
    let since = weft_domain::Timestamp::from_millis(0);
    assert_eq!(state.hygiene.read(&TeamId::first(), since).await.unwrap(), []);
    for (path, word) in [("/v1/agent/hygiene", hygiene("0.1.9")), ("/v1/agent/apps", apps)] {
        assert_eq!(
            as_agent(&app, &theirs, path, word).await.0,
            StatusCode::OK,
            "{path}: its own agent's word"
        );
    }
    let kept = state.hygiene.read(&TeamId::parse("team_other").unwrap(), since).await.unwrap();
    assert_eq!(kept.len(), 1);
}

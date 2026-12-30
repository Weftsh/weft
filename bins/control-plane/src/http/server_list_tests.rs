//! What the servers list says of a server whose agent has not called yet.

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_domain::marketplace::MarketplaceService;
use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};
use weft_ports::{MarketplaceStore, ServerStore};
use weft_testkit::marketplace_room::holding;

use super::router;
use super::tests::{TOKEN, agent, call, state};

#[tokio::test]
async fn a_server_whose_agent_never_called_was_never_seen() {
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token");
    let state = state().with_cloud(weft_domain::CloudKind::Hetzner, cloud);
    let app = router(state);
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "2", "token": "provider-token"});
    assert_eq!(
        call(&app, Method::POST, "/v1/clouds", Some(connect), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    let (status, made) = call(&app, Method::POST, "/v1/clouds/hetzner/servers", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (status, connected) =
        call(&app, Method::POST, "/v1/servers", Some(json!({"host": "203.0.113.10"})), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{connected}");

    let (_, servers) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let servers = servers.as_array().unwrap();
    let mut seen: Vec<_> = servers
        .iter()
        .map(|s| (s["status"].as_str(), s["first_seen"].as_u64(), s["last_seen"].as_u64()))
        .collect();
    seen.sort_unstable();
    // When it was made or connected is its first sighting of a kind; its agent has said nothing.
    assert_eq!(
        seen,
        [(Some("not installed"), Some(1000), Some(0)), (Some("provisioning"), Some(1000), Some(0))]
    );
    let made = servers.iter().find(|s| s["status"] == "provisioning").unwrap();
    assert!(made.get("ssh_key").is_none() && made.get("keeps_ssh_key").is_none(), "no key to it: {made}");
}

/// The command goes over the person's own SSH, so it says all their `ssh` needs, and it is there for as long as the one
/// that adds Weft's key is. It holds no key: `weft servers install-script` asks for the script as it is run.
#[tokio::test]
async fn a_server_not_installed_yet_says_the_command_that_installs_it_over_the_person_s_own_ssh() {
    let app = router(state());
    let as_root = json!({"host": "203.0.113.9"});
    let as_deploy = json!({"host": "203.0.113.10", "user": "deploy", "port": "2222"});
    let root_elsewhere = json!({"host": "203.0.113.11", "port": "2222"});
    let deploy_on_22 = json!({"host": "203.0.113.12", "user": "deploy"});
    for (connect, over) in [
        (as_root, "ssh root@203.0.113.9 bash"),
        (as_deploy, "ssh -p 2222 deploy@203.0.113.10 sudo -n bash"),
        (root_elsewhere, "ssh -p 2222 root@203.0.113.11 bash"),
        (deploy_on_22, "ssh deploy@203.0.113.12 sudo -n bash"),
    ] {
        let (_, connected) = call(&app, Method::POST, "/v1/servers", Some(connect), Some(TOKEN)).await;
        let id = connected["id"].as_str().unwrap();
        let listed = || async {
            let (_, servers) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
            servers.as_array().unwrap().iter().find(|s| s["id"] == json!(id)).cloned().unwrap()
        };
        let waiting = listed().await;
        assert_eq!(waiting["install_command"], format!("weft servers install-script {id} | {over}"));
        assert_eq!(waiting["add_key"], connected["add_key"]);
        agent(&app, "/v1/agent/claim", json!({"server": id})).await;
        let online = listed().await;
        assert_eq!(online["status"], "online");
        assert!(online.get("install_command").is_none() && online.get("add_key").is_none(), "{online}");
    }
}

const UBUNTU: &str = "x86_64\n--- os-release\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n\
--- weft\nsystemd=yes\nsystemd 255 (255.4-1ubuntu8.18)\nroot=root\nMemTotal:        2014340 kB\n";

/// A control plane whose one reachable server is at 203.0.113.10, lets root in with a password, and installs Weft with
/// the exit status `status`.
fn over_ssh(status: u32) -> axum::Router {
    let servers = weft_adapter_fakes::FakeServers::default();
    servers.add("203.0.113.10", move |command, _| {
        if command == weft_application::FACTS_COMMAND {
            (0, UBUNTU.as_bytes().to_vec(), Vec::new())
        } else {
            (status, b"what the script said".to_vec(), Vec::new())
        }
    });
    servers.set_password("203.0.113.10", "root", "once");
    let mut state = state().with_shell(servers);
    state.ssh_keys = std::sync::Arc::new(weft_adapter_fakes::TestSshKeys::default());
    router(state)
}

/// Connects 203.0.113.10 with `keep_key`, left out when none, and says its id.
async fn connected(app: &axum::Router, keep_key: Option<bool>) -> String {
    let mut body = json!({"host": "203.0.113.10"});
    if let Some(keep) = keep_key {
        body["keep_key"] = json!(keep);
    }
    let (status, made) = call(app, Method::POST, "/v1/servers", Some(body), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    made["id"].as_str().unwrap().to_owned()
}

/// What the list says of the key to `id`: `ssh_key`, and `keeps_ssh_key`, null when it is left out.
async fn key_of(app: &axum::Router, id: &str) -> (serde_json::Value, serde_json::Value) {
    let (_, servers) = call(app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let server = servers.as_array().unwrap().iter().find(|s| s["id"] == json!(id)).unwrap();
    assert!(server.get("keeps_ssh_key").is_none_or(serde_json::Value::is_boolean), "{server}");
    (server["ssh_key"].clone(), server["keeps_ssh_key"].clone())
}

#[tokio::test]
async fn a_server_shows_whether_its_key_is_kept_as_its_team_said_at_the_connect_for_as_long_as_weft_holds_it()
{
    let app = router(state());
    for (said, kept) in [(Some(true), true), (Some(false), false), (None, false)] {
        let id = connected(&app, said).await;
        assert_eq!(key_of(&app, &id).await, (json!("held"), json!(kept)), "{said:?}, not installed yet");
        agent(&app, "/v1/agent/claim", json!({"server": id})).await;
        assert_eq!(key_of(&app, &id).await, (json!("held"), json!(kept)), "{said:?}, its agent has called");
        let revoke = format!("/v1/servers/{id}/revoke-key");
        assert_eq!(call(&app, Method::POST, &revoke, None, Some(TOKEN)).await.0, StatusCode::OK);
        assert_eq!(key_of(&app, &id).await, (json!("revoked"), json!(null)), "{said:?}, revoked");
    }
}

/// An install that fails has begun all the same, and a team that said to keep the key does not lose that with it.
#[tokio::test]
async fn an_install_can_say_to_keep_the_key_and_never_takes_that_back() {
    for script in [0, 22] {
        let app = over_ssh(script);
        let id = connected(&app, Some(false)).await;
        for (body, kept) in [
            (json!({"password": "once"}), false),
            (json!({"keep_key": false}), false),
            (json!({"keep_key": true}), true),
            (json!({"keep_key": false}), true),
            (json!({}), true),
        ] {
            let install = format!("/v1/servers/{id}/install");
            let (status, said) = call(&app, Method::POST, &install, Some(body.clone()), Some(TOKEN)).await;
            assert_eq!(status.is_success(), script == 0, "{body}: {said}");
            let answered = if script == 0 { json!(kept) } else { json!(null) };
            assert_eq!(said["keeps_ssh_key"], answered, "{body}: {said}");
            assert_eq!(key_of(&app, &id).await, (json!("held"), json!(kept)), "{body}, script {script}");
        }
    }
}

#[tokio::test]
async fn an_install_that_says_to_keep_a_revoked_key_is_refused_and_changes_nothing() {
    let app = over_ssh(0);
    let id = connected(&app, Some(false)).await;
    let post = async |what: &str, body: Option<serde_json::Value>| {
        call(&app, Method::POST, &format!("/v1/servers/{id}/{what}"), body, Some(TOKEN)).await
    };
    assert_eq!(post("revoke-key", None).await.0, StatusCode::OK);
    let as_today = post("install", None).await;
    assert!(as_today.0.is_client_error(), "{as_today:?}");
    assert_eq!(post("install", Some(json!({"keep_key": true}))).await, as_today);
    assert_eq!(key_of(&app, &id).await, (json!("revoked"), json!(null)));
    // Nor is the choice kept for the next key.
    assert_eq!(post("rotate-key", None).await.0, StatusCode::OK);
    assert_eq!(key_of(&app, &id).await, (json!("held"), json!(false)));
}

#[tokio::test]
async fn a_server_with_a_service_shows_its_memory_as_set_aside_and_room_for_fewer_apps() {
    let state = state();
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", Some(2048)) };
    for id in ["srv_1", "srv_2"] {
        let (id, now) = (ServerId::parse(id).unwrap(), Timestamp::from_millis(1000));
        assert!(state.servers.seen(&id, &TeamId::first(), &report, now).await.unwrap());
    }
    let db = MarketplaceService { team: TeamId::first(), ..holding("db", "srv_1", 512) };
    state.marketplace.create(db).await.unwrap();
    let (_, servers) = call(&router(state), Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let shown = servers.as_array().unwrap().iter().map(|s| {
        let room = &s["room"];
        json!([s["id"], s["reserved_mb"], room["free_mb"], room["productions"], room["previews"]])
    });
    let expected = [json!(["srv_1", 512, 1536, 3, 6]), json!(["srv_2", 0, 2048, 4, 8])];
    assert_eq!(shown.collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn a_server_says_whether_its_agent_runs_services() {
    let state = state();
    for (id, runs_services) in [("srv_1", true), ("srv_2", false)] {
        let (id, now) = (ServerId::parse(id).unwrap(), Timestamp::from_millis(1000));
        let report = AgentReport { runs_services, ..AgentReport::new("0.1.0", Some(2048)) };
        assert!(state.servers.seen(&id, &TeamId::first(), &report, now).await.unwrap());
    }
    let (_, servers) = call(&router(state), Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let shown: Vec<_> = servers
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["id"].as_str().unwrap(), s.get("runs_services")))
        .collect();
    // Left out where it runs none, as weft_logs is.
    assert_eq!(shown, [("srv_1", Some(&json!(true))), ("srv_2", None)]);
}

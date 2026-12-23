//! What the servers list says of a server whose agent has not called yet.

use axum::http::{Method, StatusCode};
use serde_json::json;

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

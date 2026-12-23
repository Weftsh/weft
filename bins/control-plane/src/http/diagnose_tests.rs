//! A diagnosis is for support, so it is sent on: what tries to carry a secret into one (decision 0081).

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::router;
use super::tests::{TOKEN, call, state};

#[tokio::test]
async fn a_server_not_installed_yet_is_diagnosed_without_the_key_its_install_carries() {
    let state = state();
    let app = router(state.clone());
    let (_, connected) =
        call(&app, Method::POST, "/v1/servers", Some(json!({"host": "203.0.113.10"})), Some(TOKEN)).await;
    let id = connected["id"].as_str().unwrap().to_owned();
    let add_key = connected["add_key"].as_str().expect("connecting says how to add Weft's key").to_owned();
    let (_, install) =
        call(&app, Method::GET, &format!("/v1/servers/{id}/install-script"), None, Some(TOKEN)).await;
    let script = install["script"].as_str().unwrap();
    let agent_key =
        script.lines().find_map(|line| line.strip_prefix("WEFT_AGENT_TOKEN=")).unwrap().to_owned();

    let (status, diagnosis) =
        call(&app, Method::GET, &format!("/v1/servers/{id}/diagnose"), None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(diagnosis["server"]["status"], "not installed");
    assert!(diagnosis.get("agent").is_none(), "its agent has never called");
    let text = diagnosis.to_string();
    assert!(!text.contains(&agent_key), "the server's own key");
    assert!(!text.contains(&add_key), "the command that adds Weft's key");
    assert!(diagnosis["server"].get("add_key").is_none());
    assert!(diagnosis["server"].get("install_command").is_none(), "nor the one that installs it");
    assert!(!text.contains(TOKEN));
}

#[tokio::test]
async fn a_server_whose_agent_called_is_diagnosed_with_its_health_and_without_its_key() {
    let state = state();
    let app = router(state.clone());
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let key = keys.issue(&TeamId::parse("team_default").unwrap(), &ServerId::parse("srv_1").unwrap());
    let hello = json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048});
    call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&key)).await;

    let (status, diagnosis) = call(&app, Method::GET, "/v1/servers/srv_1/diagnose", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(diagnosis["server"]["status"], "online");
    assert_eq!(diagnosis["agent"]["version"], "0.1.0");
    assert_eq!(diagnosis["agent"]["quiet_seconds"], 0);
    assert_eq!(diagnosis["storage"], json!({}), "no bucket: each server's own disk");
    let text = diagnosis.to_string();
    assert!(!text.contains(&key), "the server's own key");
    assert!(!text.contains(TOKEN));
}

#[tokio::test]
async fn a_server_the_team_does_not_have_is_not_found() {
    let app = router(state());
    let (status, _) = call(&app, Method::GET, "/v1/servers/srv_nope/diagnose", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn diagnose_surfaces_tls_waiting_dns_from_the_servers_apps_word() {
    let state = state();
    let app = router(state.clone());
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let key = keys.issue(&TeamId::parse("team_default").unwrap(), &ServerId::parse("srv_1").unwrap());
    let hello = json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048});
    call(&app, Method::POST, "/v1/agent/claim", Some(hello), Some(&key)).await;
    let report = json!({
        "server": "srv_1",
        "apps": [],
        "tls": [{
            "host": "api.example.com",
            "state": "waiting_dns",
            "detail": "api.example.com: waiting for DNS to point here before asking the authority (resolves to 198.51.100.10; expected 203.0.113.50); trying again in 20 seconds",
            "observed": ["198.51.100.10"],
            "expected": ["203.0.113.50"]
        }]
    });
    let (status, _) = call(&app, Method::POST, "/v1/agent/apps", Some(report), Some(&key)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, diagnosis) = call(&app, Method::GET, "/v1/servers/srv_1/diagnose", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(diagnosis["tls"][0]["host"], "api.example.com");
    assert_eq!(diagnosis["tls"][0]["state"], "waiting_dns");
    assert!(diagnosis["tls"][0]["detail"].as_str().unwrap().contains("198.51.100.10"), "{diagnosis}");
}

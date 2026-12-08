//! What the servers list says of a server whose agent has not called yet.

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::router;
use super::tests::{TOKEN, call, state};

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

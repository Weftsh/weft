//! `clouds.list` exposes DigitalOcean firewall tags (decision 0199).

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::router;
use super::tests::{TOKEN, call, state};

#[tokio::test]
async fn a_digitalocean_account_lists_weft_and_the_teams_firewall_tag() {
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token");
    let state = state().with_cloud(weft_domain::CloudKind::DigitalOcean, cloud);
    let app = router(state);
    let connect = json!({
        "provider": "digitalocean",
        "region": "fra1",
        "max_servers": "2",
        "token": "provider-token"
    });
    let (status, body) = call(&app, Method::POST, "/v1/clouds", Some(connect), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["firewall_tags"], json!(["weft", "weft-team-team_default"]));

    let (status, listed) = call(&app, Method::GET, "/v1/clouds", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed[0]["firewall_tags"], json!(["weft", "weft-team-team_default"]));
}

#[tokio::test]
async fn a_hetzner_account_has_no_firewall_tags() {
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token");
    let state = state().with_cloud(weft_domain::CloudKind::Hetzner, cloud);
    let app = router(state);
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "2", "token": "provider-token"});
    let (status, body) = call(&app, Method::POST, "/v1/clouds", Some(connect), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(body.get("firewall_tags").is_none(), "{body}");
}

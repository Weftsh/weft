//! `edge.show`, `edge.enable` and `edge.disable` (decision 0086), over the fake cloud.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::super::router;
use super::super::tests::{agent, authed, state};

/// A Hetzner account with a server Weft made there for each of `memory`, each called in with that much, able to add
/// an edge address to itself.
async fn account(memory: &[u64]) -> (Router, Vec<String>) {
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token");
    let app = router(state().with_cloud(weft_domain::CloudKind::Hetzner, cloud));
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "3", "token": "provider-token"});
    assert_eq!(authed(&app, Method::POST, "/v1/clouds", Some(connect)).await.0, StatusCode::CREATED);
    let mut ids = Vec::new();
    for memory_mb in memory {
        let (_, made) = authed(&app, Method::POST, "/v1/clouds/hetzner/servers", None).await;
        let id = made["id"].as_str().unwrap().to_owned();
        let hello = json!({"server": id, "memory_mb": memory_mb, "edge_ready": true});
        assert_eq!(agent(&app, "/v1/agent/claim", hello).await.0, StatusCode::OK);
        ids.push(id);
    }
    (app, ids)
}

async fn enable(app: &Router, cloud: &str) -> (StatusCode, Value) {
    authed(app, Method::POST, "/v1/edge", Some(json!({"cloud": cloud}))).await
}

#[tokio::test]
async fn turns_edge_mode_on_with_the_two_roomiest_servers_and_shows_it() {
    let (app, ids) = account(&[2048, 4096]).await;
    assert_eq!(authed(&app, Method::GET, "/v1/edge", None).await, (StatusCode::OK, json!({})));
    let (status, edge) = enable(&app, "hetzner").await;
    assert_eq!(status, StatusCode::CREATED, "{edge}");
    assert_eq!((edge["cloud"].as_str(), edge["address"].as_str()), (Some("hetzner"), Some("95.217.0.50")));
    assert_eq!((edge["holder"].as_str(), edge["standby"].as_str()), (Some(&*ids[1]), Some(&*ids[0])));
    assert_eq!(authed(&app, Method::GET, "/v1/edge", None).await.1, json!({"edge": edge}));
    let (status, again) = enable(&app, "hetzner").await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert_eq!(again["message"], "edge mode is on already: every app answers at 95.217.0.50");
}

#[tokio::test]
async fn turns_edge_mode_on_with_one_server_and_leaves_standby_unset() {
    let (app, ids) = account(&[4096]).await;
    let (status, edge) = enable(&app, "hetzner").await;
    assert_eq!(status, StatusCode::CREATED, "{edge}");
    assert_eq!((edge["cloud"].as_str(), edge["address"].as_str()), (Some("hetzner"), Some("95.217.0.50")));
    assert_eq!((edge["holder"].as_str(), edge.get("standby")), (Some(&*ids[0]), None));
    assert_eq!(authed(&app, Method::GET, "/v1/edge", None).await.1, json!({"edge": edge}));
}

#[tokio::test]
async fn refuses_edge_mode_with_no_online_servers_or_an_account_not_connected() {
    let (app, _) = account(&[]).await;
    let (status, refused) = enable(&app, "hetzner").await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(
        refused["message"],
        "edge mode needs at least one of your servers in hetzner that is online and takes production: none are"
    );
    let (status, unconnected) = enable(&app, "digitalocean").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{unconnected}");
    assert!(unconnected["message"].as_str().unwrap().starts_with("digitalocean is not connected"));
    assert_eq!(enable(&app, "linode").await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn turns_edge_mode_off_and_says_when_the_address_is_given_back() {
    let (app, _) = account(&[2048, 4096]).await;
    let (status, off) = authed(&app, Method::DELETE, "/v1/edge", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{off}");
    enable(&app, "hetzner").await;
    let (status, off) = authed(&app, Method::DELETE, "/v1/edge", None).await;
    assert_eq!(status, StatusCode::OK, "{off}");
    let ending = off["ending"].as_u64().unwrap();
    assert_eq!(off["given_back_at"].as_u64(), Some(ending + 120_000));
    let (status, again) = enable(&app, "hetzner").await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert!(again["message"].as_str().unwrap().starts_with("edge mode is turning off"), "{again}");
}

#[tokio::test]
async fn a_non_edge_server_gets_the_team_edge_ip_in_routing_table_addresses() {
    use super::super::tests::{AGENT_TOKEN, call};

    // Three servers: roomiest is holder, next standby, smallest is neither (decision 0086 / 0210).
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token");
    let app = router(state().with_cloud(weft_domain::CloudKind::Hetzner, cloud));
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "3", "token": "provider-token"});
    assert_eq!(authed(&app, Method::POST, "/v1/clouds", Some(connect)).await.0, StatusCode::CREATED);
    let mut ids = Vec::new();
    for (i, memory_mb) in [1024u64, 2048, 4096].into_iter().enumerate() {
        let (_, made) = authed(&app, Method::POST, "/v1/clouds/hetzner/servers", None).await;
        let id = made["id"].as_str().unwrap().to_owned();
        let address = format!("95.217.0.{}", i + 1);
        let hello = json!({"server": id, "memory_mb": memory_mb, "edge_ready": true, "address": address});
        assert_eq!(agent(&app, "/v1/agent/claim", hello).await.0, StatusCode::OK);
        ids.push(id);
    }
    let (status, edge) = enable(&app, "hetzner").await;
    assert_eq!(status, StatusCode::CREATED, "{edge}");
    assert_eq!(edge["holder"].as_str(), Some(ids[2].as_str()));
    assert_eq!(edge["standby"].as_str(), Some(ids[1].as_str()));
    let path = format!("/v1/agent/routes?server={}", ids[0]);
    let (status, table) = call(&app, Method::GET, &path, None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let addresses: Vec<&str> =
        table["addresses"].as_array().unwrap().iter().filter_map(|a| a.as_str()).collect();
    assert!(
        addresses.contains(&"95.217.0.50"),
        "non-edge server must receive the team edge IP for ACME: {table}"
    );
    assert!(
        addresses.contains(&"95.217.0.1"),
        "non-edge server still carries its own public address: {table}"
    );
}

#[tokio::test]
async fn a_server_that_reports_a_private_address_gets_no_acme_addresses() {
    use super::super::tests::{AGENT_TOKEN, call};

    let app = router(state());
    for (address, given) in [("10.0.0.5", None), ("95.217.0.7", Some(json!(["95.217.0.7"])))] {
        let hello = json!({"server": "srv_1", "memory_mb": 2048, "address": address});
        assert_eq!(agent(&app, "/v1/agent/claim", hello).await.0, StatusCode::OK);
        let path = "/v1/agent/routes?server=srv_1";
        let (_, table) = call(&app, Method::GET, path, None, Some(AGENT_TOKEN)).await;
        // Public DNS never names an address behind NAT, so a router told it would hold every name against it.
        assert_eq!(table.get("addresses"), given.as_ref(), "{address}: {table}");
    }
}

//! `clouds.list` exposes DigitalOcean firewall tags (decision 0201), and why apps stay at the limit (decision 0254).

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_ports::{DeploymentStore as _, ServerStore as _, StorageStore as _};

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

/// Why its apps stay is `clouds.list`'s alone to say, and left out where there is nothing to say: a release before it reads
/// the answer as it was (decision 0254).
#[tokio::test]
async fn an_account_at_its_limit_says_why_its_apps_stay_in_the_list_alone() {
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token");
    let state = state().with_cloud(weft_domain::CloudKind::Hetzner, cloud);
    let app = router(state.clone());
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "1", "token": "provider-token"});
    let (status, body) = call(&app, Method::POST, "/v1/clouds", Some(connect), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = call(&app, Method::POST, "/v1/clouds/hetzner/servers", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, listed) = call(&app, Method::GET, "/v1/clouds", None, Some(TOKEN)).await;
    assert_eq!(listed[0]["headroom"], "at-limit");
    assert!(listed[0].get("stays").is_none(), "no two servers are far apart: {listed}");

    let team = weft_domain::TeamId::first();
    for (server, memory_mb) in [("srv_full", 768), ("srv_empty", 4096)] {
        let server = weft_domain::ServerId::parse(server).unwrap();
        let report = weft_domain::AgentReport::new("0.1.0", Some(memory_mb));
        state.servers.seen(&server, &team, &report, state.clock.now()).await.unwrap();
    }
    let project = json!({"name": "shop", "repo": "acme/shop"});
    let (status, body) = call(&app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let placement = weft_domain::Placement {
        project: weft_domain::ProjectId::parse(body["id"].as_str().unwrap()).unwrap(),
        environment: weft_domain::EnvTarget::Production,
        server: weft_domain::ServerId::parse("srv_full").unwrap(),
        memory_mb: 512,
        placed_at: state.clock.now(),
    };
    let shop = placement.project.clone();
    let previews = weft_domain::EnvTarget::Preview;
    let beside = weft_domain::Placement { environment: previews, memory_mb: 256, ..placement.clone() };
    state.servers.place(placement).await.unwrap();
    state.servers.place(beside).await.unwrap();

    // Deployed from a folder, only its server has its build, unless the team's bucket keeps it (decision 0071).
    let ready = weft_domain::RevisionStatus::Ready;
    let of = |id: &str| weft_testkit::deployment_store::revision(id, shop.as_str(), ready, 1);
    let production = weft_domain::Revision { commit: None, ..of("rev_folder") };
    let branch = "login".to_owned();
    let preview = weft_domain::Revision { branch, environment: previews, commit: None, ..of("rev_login") };
    for folder in [production, preview] {
        state.deployments.add_revision(folder).await.unwrap();
    }
    let (_, listed) = call(&app, Method::GET, "/v1/clouds", None, Some(TOKEN)).await;
    let folder = "shop's production was deployed from a folder, so only srv_full has its build. Deploy it from its \
                  repository, and it can move.";
    assert_eq!(listed[0]["stays"][1], folder, "{listed}");
    let bucket = weft_testkit::storage_store::connection(team.as_str(), "acme-weft", None);
    state.storage.connect(bucket).await.unwrap();
    let (_, listed) = call(&app, Method::GET, "/v1/clouds", None, Some(TOKEN)).await;
    assert!(listed[0].get("stays").is_none(), "it may go: {listed}");

    let off = json!({"mode": "off"});
    let (status, changed) =
        call(&app, Method::PUT, "/v1/clouds/hetzner/scaling", Some(off), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert!(changed.get("stays").is_none(), "{changed}");
    let (_, listed) = call(&app, Method::GET, "/v1/clouds", None, Some(TOKEN)).await;
    let why =
        "Autoscaling is not on in hetzner, so Weft moves nothing. `weft clouds scaling hetzner on` lets it.";
    assert_eq!(listed[0]["stays"], json!([why]), "{listed}");
}

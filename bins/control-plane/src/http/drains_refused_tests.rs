//! A drain of a server that runs an app deployed from a folder, in a team with no bucket (decision 0071).

use weft_domain::{ProjectId, Revision, RevisionStatus};
use weft_ports::{DeploymentStore, ProjectStore};
use weft_testkit::deployment_store::revision;

use super::*;

const REFUSED: &str = "no other server can get the build of shop's production, which was deployed from a folder \
                       (connect a bucket with `weft storage connect` and deploy it again, or deploy it from its \
                       repository): srv_1 keeps its apps";

/// `plane`, with shop's production deployed again from a folder.
async fn foldered() -> Plane {
    let plane = plane().await;
    let shop: ProjectId = plane.state.projects.list(&TeamId::first()).await.unwrap().remove(0).id;
    let newest = revision("rev_folder", shop.as_str(), RevisionStatus::Ready, 2_000);
    plane.state.deployments.add_revision(Revision { commit: None, ..newest }).await.unwrap();
    plane
}

#[tokio::test]
async fn the_api_and_mcp_refuse_with_the_same_words_and_the_server_goes_on_taking_apps() {
    let plane = foldered().await;
    let (status, refused) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
    assert_eq!((status, &refused["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{refused}");
    assert_eq!(refused["message"], REFUSED);
    let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                       "params": {"name": "drain_server", "arguments": {"id": "srv_1"}}});
    let (_, answered) = authed(&plane.app, Method::POST, "/v1/mcp", Some(asked)).await;
    assert_eq!(answered["result"]["isError"], true, "{answered}");
    let said = answered["result"]["content"][0]["text"].as_str().unwrap();
    assert!(said.contains(REFUSED), "{said}");
    assert_eq!(plane.listed("srv_1").await["status"], "online");
    assert!(plane.state.servers.moving().await.unwrap().is_empty());
}

/// Whether the team has a bucket is not guessed at: the drain says what cannot be read, and moves nothing.
#[tokio::test]
async fn a_drain_says_when_the_bucket_connection_cannot_be_read() {
    let plane = foldered().await;
    plane.state.storage.fail(true);
    let (status, refused) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{refused}");
    assert_eq!(refused["message"], "storage connections are unavailable: the connection was lost");
    assert_eq!(plane.listed("srv_1").await["status"], "online");
}

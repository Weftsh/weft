//! A drain of a server that runs an app deployed from a folder, in a team whose bucket does not hold its build, or that has
//! none (decision 0071).

use weft_adapter_fakes::{FakeBuckets, MemoryStore};
use weft_domain::{ProjectId, Revision, RevisionStatus, Standing};
use weft_ports::{ActivityStore, DeploymentStore, ProjectStore, StoreOperation};
use weft_testkit::deployment_store::revision;

use super::*;
use crate::fixtures::{bucket_of, keeps};

const REFUSED: &str = "no other server can get the build of shop's production, which was deployed from a folder \
                       (connect a bucket with `weft storage connect` and deploy it again, or deploy it from its \
                       repository): srv_1 keeps its apps";

async fn shop(plane: &Plane) -> ProjectId {
    plane.state.projects.list(&TeamId::first()).await.unwrap().remove(0).id
}

/// `plane`, with shop's production deployed again from a folder.
async fn foldered() -> Plane {
    let plane = plane().await;
    let shop = shop(&plane).await;
    let newest = revision("rev_folder", shop.as_str(), RevisionStatus::Ready, 2_000);
    plane.state.deployments.add_revision(Revision { commit: None, ..newest }).await.unwrap();
    plane
}

/// The same, in a team that has connected this bucket since.
async fn foldered_with_a_bucket() -> (Plane, Arc<MemoryStore>) {
    let (plane, buckets) = (foldered().await, Arc::new(FakeBuckets::default()));
    let state = plane.state.with_buckets(Arc::clone(&buckets));
    let bucket = bucket_of(&state, &buckets, &TeamId::first()).await;
    (Plane { app: router(state.clone()), state, ..plane }, bucket)
}

/// `BooksWhatCanGo` in `specs/tla/UnroutedMoves.tla`: that there is a bucket says nothing of what is in it.
#[tokio::test]
async fn a_drain_is_refused_until_the_bucket_holds_the_build_and_while_it_cannot_be_asked() {
    let (plane, bucket) = foldered_with_a_bucket().await;
    let drain = async || authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
    let (status, refused) = drain().await;
    assert_eq!((status, &refused["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{refused}");
    let not_yet = "the build of shop's production, which was deployed from a folder, is not in the team's bucket yet, so \
                   no other server can get it: srv_1 keeps its apps (try again in a few minutes, or deploy it again)";
    assert_eq!(refused["message"], not_yet);
    keeps(&bucket, &shop(&plane).await, "rev_folder").await;
    bucket.deny(StoreOperation::Get);
    let (status, refused) = drain().await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{refused}");
    let unread = "whether the team's bucket holds the builds that would move cannot be told right now";
    assert_eq!(refused["message"], unread);
    assert_eq!(plane.listed("srv_1").await["status"], "online");
    assert!(plane.state.servers.moving().await.unwrap().is_empty());
    bucket.allow(StoreOperation::Get);
    let (status, drained) = drain().await;
    assert_eq!((status, &drained["moving"]["to"]), (StatusCode::OK, &json!("srv_2")), "{drained}");
}

/// It is asked before the server drains and again as the first move is booked, and has ten seconds for both. At six for a
/// read the drain was answered as refused, and the server drained all the same.
#[tokio::test(start_paused = true)]
async fn a_drain_with_a_slow_bucket_is_answered_as_what_it_did() {
    let (plane, bucket) = foldered_with_a_bucket().await;
    keeps(&bucket, &shop(&plane).await, "rev_folder").await;
    for (seconds, expected, stands) in
        [(11, StatusCode::SERVICE_UNAVAILABLE, "online"), (6, StatusCode::OK, "draining")]
    {
        bucket.waits_at_each_get(move || tokio::time::sleep(std::time::Duration::from_secs(seconds)));
        let (status, said) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/drain", None).await;
        assert_eq!(status, expected, "{seconds} s a read: {said}");
        assert_eq!(plane.listed("srv_1").await["status"], stands, "{seconds} s a read: {said}");
    }
    let moving = plane.state.servers.moving().await.unwrap();
    assert_eq!(moving.iter().map(|m| m.to.as_str()).collect::<Vec<_>>(), ["srv_2"]);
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

/// One read that fails is not a team without a bucket: the drain a person asked for goes on once it can be read.
#[tokio::test]
async fn a_drain_waits_while_the_bucket_connection_cannot_be_read() {
    let (plane, bucket) = foldered_with_a_bucket().await;
    let team = TeamId::first();
    keeps(&bucket, &shop(&plane).await, "rev_folder").await;
    // As a drain stands between two apps: nothing leaves srv_1, and shop is next.
    let srv_1 = server("srv_1");
    let drains = plane.state.servers.stand(&srv_1, Standing::Active, Standing::Draining, false);
    assert!(drains.await.unwrap());
    let said = plane.state.activity.recent(&team, 50).await.unwrap();
    plane.state.storage.fail(true);
    let turns = crate::moving::step_every_team(&plane.state).await;
    assert_eq!(turns, [(team.clone(), Ok(false))]);
    assert_eq!(plane.listed("srv_1").await["status"], "draining");
    assert!(plane.state.servers.moving().await.unwrap().is_empty(), "its build may be on srv_1 alone");
    assert_eq!(plane.state.activity.recent(&team, 50).await.unwrap(), said, "nothing false is said");
    plane.state.storage.fail(false);
    crate::moving::step_every_team(&plane.state).await;
    let moving = plane.state.servers.moving().await.unwrap();
    assert_eq!(moving.iter().map(|m| m.to.as_str()).collect::<Vec<_>>(), ["srv_2"]);
}

/// The autoscaler says it could not read it, in its own log, and nothing in the team's.
#[tokio::test]
async fn the_autoscaler_says_that_the_bucket_connection_cannot_be_read() {
    let plane = plane().await;
    plane.state.storage.fail(true);
    // A team with no cloud may spread a production across its servers, which asks it too (decision 0178).
    for cloud in [true, false] {
        let looked = crate::autoscaler::autoscale_once(&plane.state, &TeamId::first(), cloud).await.unwrap();
        assert_eq!(looked.failed, ["storage connections are unavailable: the connection was lost"]);
        assert_eq!(looked.wrote, []);
    }
}

#[path = "drains_services_tests.rs"]
mod services;

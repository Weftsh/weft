//! `preview-removal.feature`: a branch's preview removed (decision 0258), by the store's own step where a scenario is not
//! about who asks for it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use weft_domain::{Removed, RevisionStatus, TeamId};
use weft_ports::{Clock, DeploymentStore};

use super::https::ANSWERED_WITHIN;
use super::waiting_build;
use crate::world::Weft;

#[when(regex = r"^the preview of (\S+) is removed$")]
async fn is_removed(world: &mut Weft, branch: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let removed = Removed { at: state.clock.now(), by: "ada".to_owned() };
    let marked = state.deployments.remove_branch(&project, &branch, None, removed).await.unwrap();
    assert!(!marked.is_empty(), "{branch} had no preview");
    state.changes.announce(Some(&TeamId::first())).await;
}

/// The server takes the build, and has not reported it when the preview is removed.
#[when(regex = r"^the preview of (\S+) is removed while the server builds it$")]
async fn is_removed_while_it_is_built(world: &mut Weft, branch: String) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    waiting_build::commit(world, "Hello from the app", "true");
    let building = waiting_build::begins(world).await;
    let newest = state.deployments().list(&project).await.unwrap().revisions.remove(0);
    assert_eq!(newest.status, RevisionStatus::Building, "it was built before it could be removed");
    is_removed(world, branch).await;
    let done = waiting_build::ends(world, building).await.expect("the server had a build");
    assert_eq!((done.outcome, done.reported), (Ok(()), true));
}

/// What the server's disk holds of deployment `n` of shop, by the names of the files and folders.
async fn held_of(world: &mut Weft, n: usize) -> (String, Vec<String>) {
    let id = super::deployments::nth(world, n).await.to_string();
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let mut held = Vec::new();
    for kept in ["builds", "keeping", "snapshots", "run"] {
        let mut folders = vec![data.join(kept)];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.split('.').any(|part| part == id) {
                    held.push(format!("{kept}: {name}"));
                } else if entry.path().is_dir() && kept != "run" {
                    folders.push(entry.path());
                }
            }
        }
    }
    held.sort();
    (id, held)
}

/// Turns until nothing of it runs, which its router lets go of first; then the look the server takes by itself every ten
/// minutes.
#[when(regex = r"^the server has stopped deployment (\d+) and looks for builds that are gone$")]
async fn looks_for_gone_builds(world: &mut Weft, n: usize) {
    let deadline = Instant::now() + ANSWERED_WITHIN;
    loop {
        super::replicas::take_a_turn(world).await;
        let (id, held) = held_of(world, n).await;
        if !held.iter().any(|name| name.starts_with("run: ") && name.ends_with(".pid")) {
            break;
        }
        assert!(Instant::now() < deadline, "the server still runs {id}: {held:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.delete_gone_builds()).await.unwrap();
}

#[then(regex = r"^the server holds nothing of deployment (\d+)$")]
async fn holds_nothing_of(world: &mut Weft, n: usize) {
    let (id, held) = held_of(world, n).await;
    let builds: Vec<_> = held.iter().filter(|name| !name.starts_with("run: ")).collect();
    assert!(builds.is_empty(), "{id}: {builds:?}");
}

#[then(regex = r"^the server holds the build of deployment (\d+)$")]
async fn holds_the_build_of(world: &mut Weft, n: usize) {
    let (id, held) = held_of(world, n).await;
    for name in [id.clone(), format!("{id}.deploy.json"), format!("{id}.env.json")] {
        assert!(held.contains(&format!("builds: {name}")), "{name} is not there: {held:?}");
    }
}

/// What the bucket holds whose key names deployment `n` of shop.
async fn in_the_bucket_of(world: &mut Weft, n: usize) -> Vec<String> {
    let id = super::deployments::nth(world, n).await;
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    let keys = weft_ports::ObjectStore::list(bucket, "").await.unwrap();
    let its = |key: &String| key.split(['/', '.']).any(|part| part == id.as_str());
    keys.iter().map(ToString::to_string).filter(its).collect()
}

/// Its server sends each on a thread of its own once it is live.
#[given(regex = r"^the bucket comes to hold the builds of deployments (\d+) and (\d+)$")]
async fn comes_to_hold_builds(world: &mut Weft, first: usize, second: usize) {
    for n in [first, second] {
        let deadline = Instant::now() + ANSWERED_WITHIN;
        while in_the_bucket_of(world, n).await.is_empty() {
            assert!(Instant::now() < deadline, "the bucket never held the build of deployment {n}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

#[when("the control plane looks for what the buckets hold of removed previews")]
async fn the_control_plane_looks(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_control_plane::gone_builds::look(state).await;
}

#[then(regex = r"^the bucket holds nothing of deployment (\d+)$")]
async fn the_bucket_holds_nothing_of(world: &mut Weft, n: usize) {
    assert_eq!(in_the_bucket_of(world, n).await, Vec::<String>::new());
}

#[then(regex = r"^the bucket holds the build of deployment (\d+)$")]
async fn the_bucket_holds_the_build_of(world: &mut Weft, n: usize) {
    let held = in_the_bucket_of(world, n).await;
    assert!(held.iter().any(|key| key.starts_with("images/")), "{held:?}");
}

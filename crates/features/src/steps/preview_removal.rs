//! `preview-removal.feature`: a branch's preview removed (decision 0258). Nobody can ask for it yet, so the store is told
//! as whoever asks will tell it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cucumber::when;
use weft_domain::{Removed, RevisionStatus, TeamId};
use weft_ports::{Clock, DeploymentStore, JobQueue};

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
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let state = world.control_plane.clone().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let building = tokio::task::spawn_blocking(move || agent.run_once());
    let deadline = Instant::now() + Duration::from_secs(30);
    while state.jobs.leased(std::slice::from_ref(&project), state.clock.now()).await.unwrap().is_empty() {
        assert!(Instant::now() < deadline, "the server took no build");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let newest = state.deployments().list(&project).await.unwrap().revisions.remove(0);
    assert_eq!(newest.status, RevisionStatus::Building, "it was built before it could be removed");
    is_removed(world, branch).await;
    let done = building.await.unwrap().unwrap().expect("the server had a build");
    assert_eq!((done.outcome, done.reported), (Ok(()), true));
}

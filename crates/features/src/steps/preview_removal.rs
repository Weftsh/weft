//! `preview-removal.feature`: a branch's preview removed (decision 0258). Nobody can ask for it yet, so the store is told
//! as whoever asks will tell it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cucumber::{given, when};
use weft_domain::{Removed, RevisionStatus, TeamId};
use weft_ports::{Clock, DeploymentStore};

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

/// The file shop's build writes as it begins, and the one it then waits for: both on the server, out of the build's folder.
fn began_and_removed(world: &Weft) -> (PathBuf, PathBuf) {
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    (data.join("build-began"), data.join("preview-removed"))
}

/// The build waits for the step below, never the step for the build: a build that ended by itself was over in a fifth of
/// a second, and a step that looked for it from a busy thread never saw it.
#[given("shop's build goes on until its preview is removed")]
fn builds_until_removed(world: &mut Weft) {
    let (began, removed) = began_and_removed(world);
    let build =
        format!("touch '{}'; until [ -e '{}' ]; do sleep 0.02; done", began.display(), removed.display());
    let platform =
        serde_json::json!({ "buildCommand": build, "processes": { "web": "python3 server.py" } }).to_string();
    let server = super::apps::app_answering("Hello from the app");
    let files = [("platform.json", platform.as_str()), ("server.py", server.as_str())];
    world.source.as_ref().expect("no server is connected").commit(&files);
}

/// The server takes the build, which `shop's build goes on until its preview is removed` keeps from ending before this
/// step lets it.
#[when(regex = r"^the preview of (\S+) is removed while the server builds it$")]
async fn is_removed_while_it_is_built(world: &mut Weft, branch: String) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let state = world.control_plane.clone().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let (began, removed) = began_and_removed(world);
    let building = tokio::task::spawn_blocking(move || agent.run_once());
    let deadline = Instant::now() + Duration::from_secs(30);
    while !began.exists() {
        assert!(!building.is_finished(), "the server's turn ended, and no build waited for this step");
        assert!(Instant::now() < deadline, "the server began no build");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let newest = state.deployments().list(&project).await.unwrap().revisions.remove(0);
    assert_eq!(newest.status, RevisionStatus::Building, "it was built before it could be removed");
    is_removed(world, branch).await;
    assert!(!building.is_finished(), "the build ended before its preview was removed");
    std::fs::write(removed, "").unwrap();
    let done = building.await.unwrap().unwrap().expect("the server had a build");
    assert_eq!((done.outcome, done.reported), (Ok(()), true));
}

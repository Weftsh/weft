//! `rebuild.feature`: the real agent on a new data folder, asking for what it lacks, and the control plane
//! building it again there from the commit it was first built from (decision 0036).

use cucumber::{then, when};

use crate::world::Weft;

/// The agent and its router go, with every file they kept, and start again on an empty folder: the same
/// server, the same repository, nothing built.
#[when("the server starts again with a new data folder")]
async fn starts_again_with_a_new_folder(world: &mut Weft) {
    // Its apps stop with it, and its folder is removed.
    world.agent = None;
    world.agent_data = None;
    world.router_state = None;
    super::builds::connect(world).await;
}

#[then("shop still has one deployment, and production serves it")]
async fn one_deployment_in_production(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let list = state.deployments().list(&project.id).await.unwrap();
    assert_eq!(list.revisions.len(), 1, "{:?}", list.revisions);
    assert_eq!(list.production.as_ref(), list.revisions.first().map(|r| &r.id));
}

#[when(regex = r"^the repository \S+ cannot be reached$")]
fn cannot_be_reached(world: &mut Weft) {
    world.source.as_ref().expect("no server is connected").reachable(false);
}

#[when(regex = r"^the repository \S+ can be reached again$")]
fn reached_again(world: &mut Weft) {
    world.source.as_ref().expect("no server is connected").reachable(true);
}

#[then("the server's build failed")]
fn the_build_failed(world: &mut Weft) {
    let done = world.done.clone().flatten().expect("the server had no job");
    assert!(done.outcome.is_err(), "{:?}", done.outcome);
}

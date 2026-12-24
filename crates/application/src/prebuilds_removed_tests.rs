//! A preview removed while it is built ahead, or waits to be (decision 0258).

use weft_domain::Removed;

use super::*;

fn removes(world: &World) {
    let removed = Removed { at: Timestamp::from_millis(1), by: "ada".to_owned() };
    block_on(world.deployments.remove_branch(&project().id, "main", None, removed)).unwrap();
}

fn waiting(world: &World) -> Vec<Job> {
    block_on(world.jobs.waiting(&[project().id], world.clock.now())).unwrap()
}

#[test]
fn a_prebuild_that_waits_goes_with_its_removed_deploy() {
    let world = World::new();
    let revision = world.deploy();
    assert!(world.asks("srv_app").queued_ahead);
    removes(&world);
    let asked = world.asks("srv_build");
    assert_eq!((asked.job, asked.ended.0.len()), (None, 1));
    assert_eq!(world.revision(&revision).status, RevisionStatus::Skipped);
    assert_eq!(waiting(&world), []);
}

#[test]
fn a_prebuild_under_way_runs_to_its_end_and_changes_nothing() {
    let world = World::new();
    let revision = world.deploy();
    world.asks("srv_app");
    let ahead = world.asks("srv_build").job.unwrap();
    removes(&world);
    assert_eq!(world.asks("srv_app").ended.0.len(), 1, "the deploy waits no longer");
    let failed = BuildEnd::Failed("exit 1".to_owned());
    assert_eq!(world.report(&ahead, "srv_build", failed), RevisionStatus::Skipped);
    assert_eq!(world.revision(&revision).status, RevisionStatus::Skipped);
    assert_eq!(waiting(&world), []);
}

//! A preview removed as someone asks, held to `PersonAsks` and `PersonRemoves` of `specs/tla/PreviewRemoval.tla`.

use weft_testkit::block_on;

use super::*;
use crate::previews_removing::PreviewRemoval;

fn removes(world: &World, project: &Project, branch: &str) -> Result<PreviewRemoval, DeployError> {
    block_on(world.deployments().remove_preview(project, branch, "ada".to_owned()))
}

/// Shop's deployments that are not removed, newest first.
fn left(world: &World) -> Vec<RevisionId> {
    let all = block_on(world.deployments().list(&project().id)).unwrap().revisions;
    all.into_iter().filter(|r| r.removed.is_none()).map(|r| r.id).collect()
}

/// `TakesOnlyWhatWasThere` (`must-fail-asked-by-name`): the branch is deployed right after the request read its newest
/// deployment, and again right after it read the alias.
#[test]
fn takes_no_deployment_made_after_it_read_the_newest() {
    for read in 1..=2 {
        let world = World::new();
        let first = world.built("feature/login", true);
        let first = block_on(world.deployments().find(&project().id, &first)).unwrap();
        let id = RevisionId::parse("rev_later").unwrap();
        world.store.add_after(read, Revision { id: id.clone(), ..first.clone() });
        let done = removes(&world, &project(), "feature/login").unwrap();
        assert_eq!((done.removed, left(&world)), (vec![first.id], vec![id]), "read {read}");
    }
}

#[test]
fn says_what_it_removed_and_what_stays_for_production() {
    let world = World::new();
    let [first, second] = [world.built("main", true), world.built("main", true)];
    let (failed, other) = (world.built("main", false), world.built("feature/login", true));
    let moved = Project { production_branch: "develop".to_owned(), ..project() };
    let removed = vec![failed, second.clone(), first.clone()];
    let done = PreviewRemoval { removed, kept: vec![second.clone(), first] };
    assert_eq!(removes(&world, &moved, "main"), Ok(done));
    assert_eq!((left(&world), world.production()), (vec![other], Some(second)));
    let again = PreviewRemoval { removed: Vec::new(), kept: Vec::new() };
    assert_eq!(removes(&world, &moved, "main"), Ok(again), "removed already");
}

#[test]
fn refuses_the_production_branch_one_never_deployed_and_a_name_git_does_not_allow() {
    let world = World::new();
    let live = world.built("main", true);
    let refused = removes(&world, &project(), "main");
    assert_eq!(refused, Err(DeployError::ProductionBranch("main".to_owned())));
    assert_eq!(removes(&world, &project(), "nope"), Err(DeployError::NeverDeployed("nope".to_owned())));
    assert!(matches!(removes(&world, &project(), "--all"), Err(DeployError::Ref(_))));
    assert_eq!(left(&world), [live]);
}

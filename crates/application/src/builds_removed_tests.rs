//! What a server is asked to build of a removed deployment, and where production goes when one is promoted (decision
//! 0258, `specs/tla/PreviewRemoval.tla`).

use weft_domain::{BuildEnd, JobKind, Removed, Revision, RevisionId, RevisionStatus, TeamId, Timestamp};
use weft_ports::{DeploymentStore, ServerStore};
use weft_testkit::block_on;

use super::{NEXT, PUSHED, World, project, server};
use crate::builds::BuildError;
use crate::deployments::DeployError;

/// s1 builds what waits, the oldest first.
fn builds(world: &World) -> RevisionId {
    let claim = world.builds();
    let job = block_on(claim.claim(&server("s1"), &TeamId::first(), &[project().id])).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None, None)).unwrap();
    job.kind.revision().clone()
}

fn deployed(world: &World, branch: &str, commit: &str) -> RevisionId {
    let (made, _) = block_on(world.builds().deploy(&project(), branch, Some(commit.to_owned()))).unwrap();
    assert_eq!(builds(world), made.id);
    made.id
}

fn promote(world: &World, id: &RevisionId) -> Result<Revision, BuildError> {
    block_on(world.builds().promote(&[project()], &project(), id))
}

fn removes(world: &World, branch: &str) {
    let removed = Removed { at: Timestamp::from_millis(9), by: "ana".to_owned() };
    let marked = block_on(world.deployments.remove_branch(&project().id, branch, None, removed)).unwrap();
    assert!(!marked.is_empty());
}

/// What s1, whose data folder is new, is given to build `revision` again.
fn rebuilt(world: &World, revision: &RevisionId) -> Option<JobKind> {
    let s1 = server("s1");
    let job = world.builds();
    block_on(job.rebuild(&[project()], &project(), revision, &s1, "f1", false)).unwrap().map(|job| job.kind)
}

#[test]
fn refuses_to_promote_a_removed_preview_and_builds_nothing() {
    let world = World::new();
    let live = deployed(&world, "main", PUSHED);
    let preview = deployed(&world, "feature", NEXT);
    removes(&world, "feature");
    assert_eq!(promote(&world, &preview), Err(DeployError::Gone(preview).into()));
    let made = block_on(world.deployments.revisions(&project().id)).unwrap();
    assert_eq!((made.len(), world.production()), (2, Some(live)));
}

#[test]
fn a_promote_refused_for_a_removal_places_production_nowhere() {
    let world = World::new();
    let was_productions = weft_domain::Project { production_branch: "release".to_owned(), ..project() };
    let old = block_on(world.builds().deployments().start(&was_productions, "release", None)).unwrap().id;
    let shop = project().id;
    let end = world.deployments.set_status(&shop, &old, RevisionStatus::Ready, None, Vec::new(), None, None);
    block_on(end).unwrap();
    removes(&world, "release");
    assert_eq!(promote(&world, &old), Err(DeployError::Gone(old).into()));
    assert_eq!(block_on(world.servers.placements()).unwrap(), Vec::new());
}

/// Production's own build of it is never removed: it goes live however late the preview goes (decision 0258, choice 3).
#[test]
fn a_promoted_preview_goes_live_though_the_preview_is_removed_while_it_builds() {
    let world = World::new();
    deployed(&world, "main", PUSHED);
    let preview = deployed(&world, "feature", NEXT);
    let build = promote(&world, &preview).unwrap();
    removes(&world, "feature");
    assert_eq!(builds(&world), build.id);
    assert_eq!(world.production(), Some(build.id));
}

#[test]
fn builds_a_removed_deployment_again_while_production_keeps_it_and_not_once_it_is_gone() {
    let world = World::new();
    let first = deployed(&world, "main", PUSHED);
    let second = deployed(&world, "main", NEXT);
    let preview = deployed(&world, "feature", NEXT);
    assert!(rebuilt(&world, &preview).is_some(), "its preview runs on s1");
    removes(&world, "main");
    removes(&world, "feature");
    assert!(rebuilt(&world, &second).is_some(), "production serves it");
    assert!(rebuilt(&world, &first).is_some(), "production can be rolled back to it");
    assert_eq!(rebuilt(&world, &preview), None, "gone");
    block_on(world.builds().rollback(&[project()], &project())).unwrap();
    assert!(rebuilt(&world, &first).is_some(), "production serves it now");
    assert_eq!(rebuilt(&world, &second), None, "gone with the rollback");
}

//! What a removed preview's builds and pushes come to (decision 0258): it stays away until its branch is deployed again
//! (`specs/tla/PreviewRemoval.tla`), and what waited for it is not built (`specs/tla/PreviewRemovalQueue.tla`, whose
//! names for what goes wrong are in quotes).

use weft_domain::Removed;

use super::*;
use crate::prebuilds::Ahead;

const BRANCH: &str = "feature";
const WHY: &str = "its preview was removed before it was built";

fn removes(world: &World, branch: &str) {
    let removed = Removed { at: Timestamp::from_millis(1), by: "ada".to_owned() };
    block_on(world.deployments.remove_branch(&project().id, branch, None, removed)).unwrap();
}

fn pushes(world: &World, commit: &str) -> Option<Revision> {
    let pushed = block_on(world.builds().deploy_push(&project(), BRANCH, commit, GitHubIds::default(), None));
    pushed.unwrap().map(|(revision, _)| revision)
}

fn asks(world: &World, id: &str) -> Claim {
    block_on(world.builds().claim_for(&server(id), &TeamId::first(), false, &shop(), true)).unwrap()
}

/// The next job, which s1 takes and ends as `end`.
fn builds(world: &World, end: BuildEnd) -> Revision {
    let job = asks(world, "s1").job.expect("a job for s1");
    block_on(world.builds().report(&job.id, &server("s1"), end, Vec::new(), None, None)).unwrap()
}

fn ready_preview(world: &World) -> Revision {
    pushes(world, PUSHED).expect("a deploy");
    builds(world, BuildEnd::Ready)
}

/// How a deployment ended and why, and how many jobs the project still has.
fn ended(world: &World, id: &RevisionId) -> (RevisionStatus, Option<String>, usize) {
    let found = block_on(world.deployments.revision(&project().id, id)).unwrap().unwrap();
    (found.status, found.failure, block_on(world.jobs.open(&project().id)).unwrap())
}

fn skipped() -> (RevisionStatus, Option<String>, usize) {
    (RevisionStatus::Skipped, Some(WHY.to_owned()), 0)
}

/// `PushLooks`: "same-commit" takes the push that brings a preview back for one delivered twice.
#[test]
fn a_push_of_a_removed_previews_commit_deploys_it_once_however_often_it_is_delivered() {
    let world = World::new();
    let before = ready_preview(&world);
    assert_eq!(pushes(&world, PUSHED), None, "delivered twice");
    removes(&world, BRANCH);
    let back = pushes(&world, PUSHED).expect("the branch is back");
    assert_eq!((back.branch.as_str(), back.removed.as_ref()), (BRANCH, None));
    assert_ne!(back.id, before.id);
    assert_eq!(pushes(&world, PUSHED), None, "delivered twice");
    builds(&world, BuildEnd::Ready);
    let routed = block_on(world.deployments.routed(&ids_of(&shop()))).unwrap().remove(0).ready;
    assert_eq!(routed.iter().map(|r| &r.id).collect::<Vec<_>>(), [&back.id]);
}

#[test]
fn a_deploy_asked_for_by_hand_brings_a_removed_preview_back() {
    let world = World::new();
    ready_preview(&world);
    removes(&world, BRANCH);
    let (asked, _) = block_on(world.builds().deploy(&project(), BRANCH, None)).unwrap();
    assert_eq!(builds(&world, BuildEnd::Ready).id, asked.id);
    let routed = block_on(world.deployments.routed(&ids_of(&shop()))).unwrap().remove(0).ready;
    assert_eq!(routed.iter().map(|r| &r.id).collect::<Vec<_>>(), [&asked.id]);
}

/// Whichever of the team's servers asks first: the one its previews are on may be away.
#[test]
fn a_build_that_waits_as_its_preview_is_removed_is_skipped_as_any_server_asks() {
    let world = World::new();
    ready_preview(&world);
    let waiting = pushes(&world, NEXT).unwrap();
    removes(&world, BRANCH);
    let claim = asks(&world, "s2");
    assert_eq!(claim.job, None);
    assert_eq!(
        claim.ended.0.iter().map(|r| (&r.id, r.status)).collect::<Vec<_>>(),
        [(&waiting.id, RevisionStatus::Skipped)]
    );
    assert_eq!(ended(&world, &waiting.id), skipped());
    assert_eq!(asks(&world, "s1"), Claim::default(), "said once");
}

#[test]
fn a_removed_build_makes_way_for_the_next_and_takes_no_place_on_a_server() {
    let world = World::new();
    pushes(&world, PUSHED).unwrap();
    removes(&world, BRANCH);
    let (next, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    assert_eq!(asks(&world, "s1").job.map(|job| job.kind.revision().clone()), Some(next.id));
    let placed = block_on(world.servers.placements()).unwrap();
    assert_eq!(placed.iter().map(|p| p.environment).collect::<Vec<_>>(), [EnvTarget::Production]);
}

/// `Settles`: "trusting" hands out what was removed since the server's ask read it.
#[test]
fn a_preview_removed_as_a_server_takes_its_build_is_not_built() {
    let world = World::new();
    let waiting = pushes(&world, PUSHED).unwrap();
    let now = world.clock.now();
    let claimed = block_on(world.jobs.claim(&server("s1"), &ids_of(&shop()), now, POLICY.lease, &|_| true));
    let job = claimed.unwrap().unwrap();
    removes(&world, BRANCH);
    let mut told = crate::Ended::default();
    let given = block_on(world.builds().settle(&server("s1"), job, &Ahead::default(), &mut told)).unwrap();
    assert_eq!((given, told.0.len()), (None, 1));
    assert_eq!(ended(&world, &waiting.id), skipped());
}

/// `CarriesOn`: "as-failed" has the team told of a deploy that failed.
#[test]
fn one_whose_control_plane_stops_before_the_deployment_ends_is_skipped_all_the_same() {
    let world = World::new();
    let waiting = pushes(&world, PUSHED).unwrap();
    removes(&world, BRANCH);
    world.deployments.lose_write(1);
    let claim = asks(&world, "s1");
    assert_eq!((claim.job, claim.ended.0.len()), (None, 0), "its end was lost, and holds up no claim");
    assert_eq!(world.status(&waiting.id), RevisionStatus::Building);
    world.wait(60);
    let ends = block_on(world.builds().expire()).unwrap();
    assert_eq!(ends.0.iter().map(|r| r.status).collect::<Vec<_>>(), [RevisionStatus::Skipped]);
    assert_eq!(ended(&world, &waiting.id), skipped());
}

#[test]
fn a_build_under_way_runs_to_its_end_and_no_routing_table_names_it() {
    let world = World::new();
    pushes(&world, PUSHED).unwrap();
    let job = asks(&world, "s1").job.unwrap();
    removes(&world, BRANCH);
    let report = world.builds();
    block_on(report.renew(&job.id, &server("s1"))).unwrap();
    assert_eq!(asks(&world, "s2"), Claim::default(), "another server's ask leaves it alone");
    let done = block_on(report.report(&job.id, &server("s1"), BuildEnd::Ready, Vec::new(), None, None));
    let done = done.unwrap();
    assert_eq!(ended(&world, &done.id), (RevisionStatus::Ready, None, 0));
    assert!(block_on(world.deployments.routed(&ids_of(&shop()))).unwrap().iter().all(|r| r.ready.is_empty()));
}

fn rebuilds(world: &World, id: &RevisionId) -> Job {
    let asked = world.builds();
    block_on(asked.rebuild(&[project()], &project(), id, &server("s1"), "f2", true)).unwrap().unwrap()
}

#[test]
fn a_removed_deployment_production_serves_is_built_again_where_it_is_missing() {
    let world = World::new();
    let live = live_on_s1(&world, PUSHED);
    let rebuild = rebuilds(&world, &live);
    removes(&world, "main");
    assert_eq!(asks(&world, "s1").job.map(|job| job.id), Some(rebuild.id));
}

#[test]
fn a_removed_deployment_production_does_not_keep_is_not_built_again_and_stays_ready() {
    let world = World::new();
    let preview = ready_preview(&world);
    rebuilds(&world, &preview.id);
    removes(&world, BRANCH);
    assert_eq!(asks(&world, "s2"), Claim::default(), "nobody is told anything");
    assert_eq!(ended(&world, &preview.id), (RevisionStatus::Ready, None, 0));
    assert_eq!(
        block_on(world.jobs.waiting(&ids_of(&shop()), world.clock.now())).unwrap(),
        [],
        "nor waits any longer"
    );
}

/// Whether production keeps it is not known then, so it is neither built nor given up.
#[test]
fn a_removed_deployments_rebuild_waits_while_what_production_serves_does_not_read_back() {
    let world = World::new();
    let live = live_on_s1(&world, PUSHED);
    let rebuild = rebuilds(&world, &live);
    let preview = pushes(&world, NEXT).unwrap();
    removes(&world, "main");
    world.deployments.unread_alias(&project().id, true);
    assert_eq!(asks(&world, "s2").job.map(|job| job.kind.revision().clone()), Some(preview.id));
    assert_eq!(asks(&world, "s1"), Claim::default());
    let waits = block_on(world.jobs.get(&rebuild.id)).unwrap().unwrap().lease;
    assert_eq!((waits.state, waits.attempts), (JobState::Queued, 0));
    world.deployments.unread_alias(&project().id, false);
    assert_eq!(asks(&world, "s1").job.map(|job| job.id), Some(rebuild.id));
}

#[test]
fn a_store_that_does_not_answer_for_production_fails_the_claim_and_closes_no_rebuild() {
    let world = World::new();
    let live = live_on_s1(&world, PUSHED);
    let rebuild = rebuilds(&world, &live);
    removes(&world, "main");
    world.deployments.fail_reads(true);
    let claimed = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop()));
    assert!(claimed.unwrap_err().to_string().contains("the connection was lost"));
    world.deployments.fail_reads(false);
    assert_eq!(asks(&world, "s1").job.map(|job| job.id), Some(rebuild.id));
}

/// `ReadsOn`: "alias-first" read that production does not keep it, and then that it was removed.
#[test]
fn one_production_was_pointed_at_just_before_it_was_removed_is_built_again() {
    fn promoted_then_removed(store: &MemoryDeployments) {
        let preview = block_on(store.revisions(&project().id)).unwrap().remove(0);
        let mut alias = block_on(store.alias(&project().id)).unwrap();
        let read = alias.version();
        alias.promote(&preview.id, preview.status, read).unwrap();
        block_on(store.save_alias(&project().id, &alias, read)).unwrap();
        let removed = Removed { at: Timestamp::from_millis(1), by: "ada".to_owned() };
        block_on(store.remove_branch(&project().id, BRANCH, None, removed)).unwrap();
    }
    let world = World::new();
    let preview = ready_preview(&world);
    let rebuild = rebuilds(&world, &preview.id);
    world.deployments.as_removed_is_read(promoted_then_removed);
    assert_eq!(asks(&world, "s1").job.map(|job| job.id), Some(rebuild.id));
}

/// `MakeOf` of `PreviewRemoval.tla`: "copied" begins production's new build as removed as its preview is.
#[test]
fn a_changed_variable_builds_production_again_from_a_promoted_preview_that_was_removed() {
    let world = World::new();
    live_on_s1(&world, NEXT);
    let preview = ready_preview(&world);
    let first = block_on(world.builds().promote(&[project()], &project(), &preview.id)).unwrap();
    builds(&world, BuildEnd::Ready);
    assert_eq!(world.production(), Some(first.id));
    removes(&world, BRANCH);
    let both = [EnvTarget::Production, EnvTarget::Preview];
    let done = block_on(world.builds().redeploy(&project(), &both)).unwrap();
    assert_eq!((done.made.len(), done.kept.len()), (1, 0), "production's alone: {done:?}");
    let again = &done.made[0].1;
    assert_eq!((&again.removed, &again.promoted_from), (&None, &Some(preview.id)));
    assert_eq!(builds(&world, BuildEnd::Ready).id, again.id);
    assert_eq!(world.production(), Some(again.id.clone()));
}

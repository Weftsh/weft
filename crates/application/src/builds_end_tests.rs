//! What a store that failed between a build's end and its deployment's leaves is finished later (`specs/tla/Deploys.tla`).

use weft_domain::{JobState, RevisionStatus, TeamId};
use weft_testkit::block_on;

use super::*;

fn claimed(world: &World) -> Job {
    block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap()
}

fn report(world: &World, job: &Job, end: BuildEnd) -> Result<Revision, BuildError> {
    block_on(world.builds().report(&job.id, &server("s1"), end, Vec::new(), None, None))
}

/// `n` deploys whose server took each and went quiet, on its last try, all out of lease now.
fn ran_out(world: &World, n: usize) -> Vec<RevisionId> {
    let policy = BuildPolicy { max_attempts: 1, ..POLICY };
    let builds = Builds { policy, ..world.builds() };
    let deploys: Vec<_> =
        (0..n).map(|_| block_on(builds.deploy(&project(), "main", None)).unwrap().0.id).collect();
    deploys.iter().for_each(|_| drop(claimed(world)));
    world.wait(31);
    deploys
}

fn ids(ended: &crate::Ended) -> Vec<RevisionId> {
    ended.0.iter().map(|revision| revision.id.clone()).collect()
}

/// The deployments a look failed, their teams told.
fn told(world: &World) -> Vec<RevisionId> {
    let ended = block_on(world.builds().expire()).unwrap();
    block_on(world.builds().let_go(&ended)).unwrap();
    ids(&ended)
}

#[test]
fn ends_every_build_that_ran_out_though_the_store_fails_on_the_first() {
    let world = World::new();
    let deploys = ran_out(&world, 3);
    let failed = || deploys.iter().filter(|id| world.status(id) == RevisionStatus::Failed).count();
    world.deployments.lose_write(1);
    // Another server's claim, which its own team waits for, is what looks for them.
    let claim =
        block_on(world.builds().claim_for(&server("s2"), &TeamId::first(), false, &shop(), true)).unwrap();
    assert_eq!(claim.job, None, "no server is refused work for a build it never had");
    block_on(world.builds().let_go(&claim.ended)).unwrap();
    assert_eq!(failed(), 2, "the other two are ended");
    world.wait(60);
    assert_eq!(told(&world), deploys[..1], "and the one the store lost, next");
    assert_eq!(failed(), 3);
    world.wait(60);
    assert_eq!(told(&world), Vec::new(), "each once");
}

#[test]
fn hands_out_a_failed_build_again_until_its_team_is_told() {
    let world = World::new();
    let deploys = ran_out(&world, 1);
    let looked = block_on(world.builds().expire()).unwrap();
    assert_eq!(ids(&looked), deploys);
    world.wait(60);
    assert_eq!(told(&world), deploys, "whoever looked stopped before its team was told");
    world.wait(60);
    assert_eq!(told(&world), Vec::new());
}

#[test]
fn lets_go_of_a_build_whose_deployment_is_gone_or_ended_already() {
    let world = World::new();
    let deploys = ran_out(&world, 2);
    let skipped = BuildEnd::Skipped("nothing changed".to_owned());
    let project = project().id;
    block_on(world.builds().deployments().finish(&project, &deploys[0], skipped, Vec::new(), None, None))
        .unwrap();
    assert_eq!(told(&world), deploys[1..]);
    assert_eq!(world.status(&deploys[0]), RevisionStatus::Skipped, "it stands as it ended");
    ran_out(&world, 1);
    world.deployments.forget_project(&project);
    assert_eq!(told(&world), Vec::new(), "its project was deleted");
    world.wait(60);
    assert_eq!(block_on(world.jobs.untold(world.clock.now())).unwrap(), Vec::new(), "nothing is left to end");
}

#[test]
fn a_build_reported_again_goes_live_when_the_store_failed_as_production_was_to_move() {
    let world = World::new();
    let (older, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    report(&world, &claimed(&world), BuildEnd::Ready).unwrap();
    let (newer, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = claimed(&world);
    world.deployments.lose_write(2);
    report(&world, &job, BuildEnd::Ready).unwrap_err();
    assert_eq!((world.status(&newer.id), world.production()), (RevisionStatus::Ready, Some(older.id)));
    assert_eq!(report(&world, &job, BuildEnd::Ready).unwrap().id, newer.id, "its server reports again");
    assert_eq!(world.production(), Some(newer.id));
}

#[test]
fn a_report_repeated_once_it_was_answered_leaves_production_where_a_person_put_it() {
    let world = World::new();
    let (older, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    report(&world, &claimed(&world), BuildEnd::Ready).unwrap();
    block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = claimed(&world);
    report(&world, &job, BuildEnd::Ready).unwrap();
    block_on(world.builds().deployments().promote(&project().id, &older.id)).unwrap();
    let again = report(&world, &job, BuildEnd::Ready).unwrap();
    assert_eq!(
        (again.status, world.production()),
        (RevisionStatus::Ready, Some(older.id)),
        "promoted by hand"
    );
    let ended = block_on(world.jobs.get(&job.id)).unwrap().unwrap();
    assert_eq!(ended.lease.state, JobState::Succeeded);
}

/// A production deploy live, and a newer one whose build was kept ready as the store failed, before production moved to
/// it. Its server never says so again.
fn kept_ready_and_never_live(world: &World) -> (RevisionId, RevisionId) {
    let (older, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    report(world, &claimed(world), BuildEnd::Ready).unwrap();
    let (newer, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    world.deployments.lose_write(2);
    report(world, &claimed(world), BuildEnd::Ready).unwrap_err();
    assert_eq!(
        (world.status(&newer.id), world.production()),
        (RevisionStatus::Ready, Some(older.id.clone()))
    );
    world.wait(60);
    (older.id, newer.id)
}

#[test]
fn a_build_kept_ready_goes_live_though_its_server_never_reports_again() {
    let world = World::new();
    let (_, newer) = kept_ready_and_never_live(&world);
    assert!(told(&world).contains(&newer), "its team is told");
    assert_eq!(world.production(), Some(newer));
    world.wait(60);
    assert_eq!(told(&world), Vec::new(), "once");
}

#[test]
fn a_build_kept_ready_leaves_production_where_a_person_put_it_meanwhile() {
    for rolled_back in [false, true] {
        let world = World::new();
        let (first, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
        report(&world, &claimed(&world), BuildEnd::Ready).unwrap();
        let (_, newer) = kept_ready_and_never_live(&world);
        let (builds, project) = (world.builds(), project().id);
        let put = if rolled_back {
            block_on(builds.deployments().rollback(&project))
        } else {
            block_on(builds.deployments().promote(&project, &first.id))
        };
        assert_eq!(put.unwrap().id, first.id);
        assert!(told(&world).contains(&newer), "its team is told of it all the same");
        assert_eq!(world.production(), Some(first.id), "rolled back: {rolled_back}");
    }
}

#[test]
fn a_build_kept_ready_never_takes_production_back_from_a_newer_one() {
    let world = World::new();
    let [kept, newer] =
        [(); 2].map(|()| block_on(world.builds().deploy(&project(), "main", None)).unwrap().0.id);
    let [first, second] = [(); 2].map(|()| claimed(&world));
    world.deployments.lose_write(2);
    report(&world, &first, BuildEnd::Ready).unwrap_err();
    report(&world, &second, BuildEnd::Ready).unwrap();
    world.wait(60);
    assert_eq!((world.status(&kept), told(&world).contains(&kept)), (RevisionStatus::Ready, true));
    assert_eq!(world.production(), Some(newer));
}

/// Whether it was built or skipped was in the report alone, with its warnings and what it runs.
#[test]
fn a_build_whose_report_was_lost_is_built_again_and_never_called_ready() {
    let world = World::new();
    let (deploy, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let lost = claimed(&world);
    world.deployments.lose_write(1);
    report(&world, &lost, BuildEnd::Skipped("nothing changed".to_owned())).unwrap_err();
    world.wait(60);
    assert_eq!(told(&world), Vec::new(), "nothing of it is over");
    assert_eq!((world.status(&deploy.id), world.production()), (RevisionStatus::Building, None));
    let again = claimed(&world);
    assert_eq!((&again.id, again.lease.attempts), (&lost.id, 2), "the same build, tried again");
    report(&world, &again, BuildEnd::Ready).unwrap();
    assert_eq!(world.production(), Some(deploy.id));
}

#[test]
fn a_build_whose_every_report_was_lost_fails_and_says_so() {
    let world = World::new();
    let policy = BuildPolicy { max_attempts: 1, ..POLICY };
    let (deploy, _) = block_on(Builds { policy, ..world.builds() }.deploy(&project(), "main", None)).unwrap();
    world.deployments.lose_write(1);
    report(&world, &claimed(&world), BuildEnd::Ready).unwrap_err();
    world.wait(60);
    assert_eq!(told(&world), std::slice::from_ref(&deploy.id));
    let failed = block_on(world.deployments.revision(&project().id, &deploy.id)).unwrap().unwrap();
    assert_eq!(failed.status, RevisionStatus::Failed);
    assert!(failed.failure.unwrap().contains("deploy it again"), "what to do about it");
}

/// Whoever took the report, or closed the build, may stop before the team's webhooks have it.
#[test]
fn holds_a_reported_build_until_its_team_is_told() {
    let world = World::new();
    let (deploy, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    report(&world, &claimed(&world), BuildEnd::Failed("npm said no".to_owned())).unwrap();
    world.wait(60);
    assert_eq!(told(&world), [deploy.id], "nobody had told it");
    world.wait(60);
    assert_eq!(told(&world), Vec::new());
}

/// The release before this one ended the job and stopped before its deployment, marking nothing: the job reads as told.
#[test]
fn a_build_the_release_before_left_half_ended_ends_as_its_server_reports_again() {
    let world = World::new();
    let (deploy, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = claimed(&world);
    world.deployments.lose_write(1);
    report(&world, &job, BuildEnd::Ready).unwrap_err();
    block_on(world.jobs.told(&job.id)).unwrap();
    assert_eq!(world.status(&deploy.id), RevisionStatus::Building);
    assert_eq!(report(&world, &job, BuildEnd::Ready).unwrap().status, RevisionStatus::Ready);
    assert_eq!(world.production(), Some(deploy.id));
}

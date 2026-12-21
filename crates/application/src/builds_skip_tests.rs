//! The pushes a project's own rules skip (decision 0068): told to the server, kept skipped, never live.

use super::*;

const COMMIT: &str = "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d";
const WHY: &str = "`true` exited 0: vercel.json's ignoreCommand skips this deploy";

fn pushed(job: &Job) -> bool {
    let JobKind::Build { pushed, .. } = &job.kind else { panic!("a build") };
    *pushed
}

/// Claims the next build on `s1` and reports it `end`.
fn build(world: &World, end: BuildEnd) -> Revision {
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    block_on(world.builds().report(&job.id, &server("s1"), end, Vec::new(), None, None)).unwrap()
}

#[test]
fn tells_the_server_a_push_started_a_deploy_and_not_one_someone_asked_for() {
    let world = World::new();
    let (_, asked) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let (_, push) =
        block_on(world.builds().deploy_push(&project(), "feature", COMMIT, GitHubIds::default(), None))
            .unwrap()
            .unwrap();
    assert_eq!((pushed(&asked), pushed(&push)), (false, true));
}

#[test]
fn a_skipped_push_never_goes_live_and_production_serves_what_it_served() {
    let world = World::new();
    block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let live = build(&world, BuildEnd::Ready);
    block_on(world.builds().deploy_push(&project(), "main", COMMIT, GitHubIds::default(), None)).unwrap();
    let skipped = build(&world, BuildEnd::Skipped(WHY.to_owned()));
    assert_eq!((skipped.status, skipped.failure.as_deref()), (RevisionStatus::Skipped, Some(WHY)));
    assert_eq!(world.status(&skipped.id), RevisionStatus::Skipped);
    assert_eq!(world.production(), Some(live.id));
}

#[test]
fn takes_a_retried_skipped_report_and_refuses_a_failure_after_it() {
    let world = World::new();
    block_on(world.builds().deploy_push(&project(), "main", COMMIT, GitHubIds::default(), None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    let report =
        |end: BuildEnd| block_on(world.builds().report(&job.id, &server("s1"), end, Vec::new(), None, None));
    assert_eq!(report(BuildEnd::Skipped(WHY.to_owned())).unwrap().status, RevisionStatus::Skipped);
    assert_eq!(report(BuildEnd::Skipped(WHY.to_owned())).unwrap().status, RevisionStatus::Skipped, "a retry");
    let failed = report(BuildEnd::Failed("late".to_owned()));
    assert_eq!(failed, Err(BuildError::Queue(JobQueueError::Lease(LeaseError::Finished))));
}

#[test]
fn deploys_nothing_when_github_delivers_a_skipped_push_again_but_builds_it_when_asked() {
    let world = World::new();
    block_on(world.builds().deploy_push(&project(), "main", COMMIT, GitHubIds::default(), None)).unwrap();
    build(&world, BuildEnd::Skipped(WHY.to_owned()));
    assert_eq!(
        block_on(world.builds().deploy_push(&project(), "main", COMMIT, GitHubIds::default(), None)).unwrap(),
        None
    );
    let (_, asked) = block_on(world.builds().deploy(&project(), "main", Some(COMMIT.to_owned()))).unwrap();
    assert!(!pushed(&asked), "someone asking builds it, whatever the rules say");
}

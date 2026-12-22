//! A build that uses its renewals fails as a time limit, not as a silent server.

use weft_domain::{JobState, RAN_TOO_LONG, RevisionStatus, TeamId};
use weft_ports::{DeploymentStore, JobQueue};
use weft_testkit::block_on;

use super::*;

#[test]
fn fails_a_build_that_uses_its_renewals_as_a_time_limit_not_as_silence() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), |_| true)).unwrap().unwrap();
    for _ in 0..POLICY.max_renewals {
        world.wait(10);
        block_on(world.builds().renew(&job.id, &server("s1"))).unwrap();
    }
    world.wait(10);
    let refused = block_on(world.builds().renew(&job.id, &server("s1")));
    assert_eq!(
        refused,
        Err(BuildError::Queue(JobQueueError::Lease(LeaseError::TimeLimit))),
        "no more renewals"
    );
    let ended = block_on(world.jobs.get(&job.id)).unwrap().unwrap();
    assert_eq!(ended.lease.state, JobState::Failed { reason: RAN_TOO_LONG.to_owned() });
    assert_eq!(ended.lease.outcome(), Some("timed_out"));
    assert_eq!(world.status(&revision.id), RevisionStatus::Failed);
    let failed = block_on(world.deployments.revision(&project().id, &revision.id)).unwrap().unwrap();
    assert_eq!(failed.failure.as_deref(), Some(RAN_TOO_LONG));
    assert_eq!(world.production(), None);
}

/// srv_a is cut off while it builds, srv_b builds the same job and reports it, and srv_a comes back with a build of its
/// own: told its report was taken, it put its build in the team's bucket over the one that is live.
#[test]
fn refuses_a_late_report_of_the_same_outcome_from_a_server_another_took_over_from() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let ready = |job: &JobId, by: &str, commit: &str| {
        let commit = Some(commit.repeat(40));
        block_on(world.builds().report(job, &server(by), BuildEnd::Ready, Vec::new(), commit, None))
    };
    let first = block_on(world.jobs.claim(&server("s1"), world.clock.now(), POLICY.lease, &|_| true))
        .unwrap()
        .unwrap();
    world.wait(31);
    let second = block_on(world.jobs.claim(&server("s2"), world.clock.now(), POLICY.lease, &|_| true))
        .unwrap()
        .unwrap();
    assert_eq!(first.id, second.id);
    ready(&second.id, "s2", "b").unwrap();
    let late = ready(&first.id, "s1", "a");
    assert_eq!(late, Err(BuildError::Queue(JobQueueError::Lease(LeaseError::NotHolder))));
    ready(&second.id, "s2", "b").unwrap();
    let live = block_on(world.deployments.revision(&project().id, &revision.id)).unwrap().unwrap();
    assert_eq!((live.status, live.commit), (RevisionStatus::Ready, Some("b".repeat(40))));
}

//! A build that uses its renewals fails as a time limit, not as a silent server; and a project queues only so many.

use weft_domain::{JobState, MOST_WAITING_JOBS, RAN_TOO_LONG, RevisionStatus, TeamId};
use weft_ports::{DeploymentStore, JobQueue};
use weft_testkit::block_on;

use super::*;

#[test]
fn fails_a_build_that_uses_its_renewals_as_a_time_limit_not_as_silence() {
    let world = World::new();
    let (revision, _) = block_on(world.builds().deploy(&project(), "main", None)).unwrap();
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap();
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

#[test]
fn refuses_a_deploy_over_the_most_a_project_may_have_waiting_before_anything_of_it_is_made() {
    let world = World::new();
    let deploy = || block_on(world.builds().deploy(&project(), "main", None));
    for _ in 0..MOST_WAITING_JOBS {
        deploy().unwrap();
    }
    let full = Err(BuildError::Queue(JobQueueError::Full(MOST_WAITING_JOBS)));
    assert_eq!(deploy(), full);
    for _ in 0..3 {
        block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap();
        assert_eq!(deploy(), full, "a place is taken until its build ends, waiting or running");
    }
    let made = block_on(world.deployments.revisions(&project().id)).unwrap();
    assert_eq!(made.len(), MOST_WAITING_JOBS, "refused, it is no deployment");
}

/// Two deploys at once both find the last place free: the queue refuses the second once its revision is made, which
/// ends with why.
#[test]
fn fails_the_revision_of_a_deploy_the_queue_turns_away() {
    let world = World::new();
    let (project, builds) = (project(), world.builds());
    for _ in 1..MOST_WAITING_JOBS {
        block_on(builds.deploy(&project, "main", None)).unwrap();
    }
    block_on(builds.room_for(&project)).unwrap();
    block_on(builds.deploy(&project, "main", None)).unwrap();
    let full = JobQueueError::Full(MOST_WAITING_JOBS);
    let id = builds.deployments().next_id().unwrap();
    let added = block_on(builds.add_as(&project, "main", None, id, None, None)).unwrap();
    let refused = block_on(builds.queue(&project, added, false));
    assert_eq!(refused, Err(BuildError::Queue(full.clone())));
    let made = block_on(world.deployments.revisions(&project.id)).unwrap();
    let failed: Vec<_> = made.iter().filter(|r| r.status == RevisionStatus::Failed).collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].failure, Some(full.to_string()));
}

/// What a deploy goes by was read before it, so two at once both find the last place free, whichever is queued first.
#[test]
fn queues_one_of_two_deploys_that_both_read_the_last_place_free() {
    let world = World::new();
    let (project, builds) = (project(), world.builds());
    for _ in 1..MOST_WAITING_JOBS {
        block_on(builds.deploy(&project, "main", None)).unwrap();
    }
    let made = block_on(world.deployments.revisions(&project.id)).unwrap();
    let projects = weft_adapter_fakes::MemoryProjects::default();
    let read = ReadToDeploy { made: &made, open: block_on(world.jobs.open(&project.id)).unwrap() };
    let (queued, _) = block_on(builds.deploy_from(&projects, &project, "main", None, Some(read))).unwrap();
    let full = JobQueueError::Full(MOST_WAITING_JOBS);
    let refused = block_on(builds.deploy_from(&projects, &project, "main", None, Some(read)));
    assert_eq!(refused, Err(BuildError::Queue(full.clone())));
    assert_eq!(block_on(world.jobs.open(&project.id)), Ok(MOST_WAITING_JOBS), "the most there may be");
    let after = block_on(world.deployments.revisions(&project.id)).unwrap();
    assert_eq!(after.len(), MOST_WAITING_JOBS + 1);
    let stands = (after[0].status, after[0].failure.clone());
    assert_eq!(stands, (RevisionStatus::Failed, Some(full.to_string())), "and nobody waits for it");
    assert_eq!((&after[1].id, after[1].status), (&queued.id, RevisionStatus::Building));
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
    let first =
        block_on(
            world.jobs.claim(&server("s1"), &[project().id], world.clock.now(), POLICY.lease, &|_| true),
        )
        .unwrap()
        .unwrap();
    world.wait(31);
    let second =
        block_on(
            world.jobs.claim(&server("s2"), &[project().id], world.clock.now(), POLICY.lease, &|_| true),
        )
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

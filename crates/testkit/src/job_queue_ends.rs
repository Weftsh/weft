//! The part of the `JobQueue` contract about a build whose end the queue holds until it is told: what ended a deploy is
//! said once at least, whatever stops between the two (`specs/tla/Deploys.tla`).

use weft_domain::{Job, JobState, Lease, LeaseError};
use weft_ports::{JobQueue, JobQueueError};

use super::{LEASE, any, at, build_job, ids, job, mine, run_job, server, theirs};

/// Three deploys' builds handed to `s1`: one it never says more of, one failed and one ready.
async fn builds_that_end(queue: &impl JobQueue) {
    for (id, revision) in [("job_ran_out", "rev_1"), ("job_failed", "rev_2"), ("job_ready", "rev_3")] {
        let lease = Lease::new(1, 10);
        queue.enqueue(Job { lease, ..build_job(id, revision, 1) }).await.unwrap();
        queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap();
    }
    queue.finish(&job("job_failed"), &server("s1"), at(1), Err("npm said no".to_owned())).await.unwrap();
    queue.finish(&job("job_ready"), &server("s1"), at(1), Ok(())).await.unwrap();
    assert_eq!(ids(queue.expire(at(31)).await.unwrap()), ["job_ran_out"]);
}

/// What ends in the queue ends a deployment kept elsewhere, by a control plane that may stop in between: a deploy's build
/// is held from the moment it ends until the queue is told (`specs/tla/Deploys.tla`).
pub async fn holds_a_builds_end_until_it_is_told(queue: &impl JobQueue) {
    builds_that_end(queue).await;
    for ended in ["job_ran_out", "job_failed", "job_ready"] {
        assert!(!queue.is_told(&job(ended)).await.unwrap(), "{ended} is held until told");
        queue.told(&job(ended)).await.unwrap();
        assert!(queue.is_told(&job(ended)).await.unwrap(), "{ended}");
    }
    assert!(ids(queue.untold(at(400)).await.unwrap()).is_empty());
}

/// A build whose end was not told is handed out again, to one caller at a time, whichever way it ended: the server that
/// built it may never say it again.
pub async fn hands_out_a_builds_end_until_it_is_told(queue: &impl JobQueue) {
    builds_that_end(queue).await;
    assert!(ids(queue.untold(at(60)).await.unwrap()).is_empty(), "whoever ended it has a minute");
    let handed = queue.untold(at(61)).await.unwrap();
    let state = |id: &str| handed.iter().find(|found| found.id == job(id)).map(|found| &found.lease.state);
    assert_eq!(state("job_ready"), Some(&JobState::Succeeded), "as it ended: {handed:?}");
    assert!(matches!(state("job_failed"), Some(JobState::Failed { .. })), "as it ended: {handed:?}");
    assert_eq!(handed.len(), 2, "one still has its minute: {handed:?}");
    assert_eq!(ids(queue.untold(at(91)).await.unwrap()), ["job_ran_out"], "and each to one caller a minute");
    for told in ["job_ran_out", "job_ready"] {
        queue.told(&job(told)).await.unwrap();
    }
    assert_eq!(ids(queue.untold(at(400)).await.unwrap()), ["job_failed"], "until it is told");
}

/// A build that succeeded, and that nobody can say more of, is built again while it may be tried, and fails after that:
/// its deployment ends with it either way, so only a failure is held until it is told.
pub async fn builds_again_what_succeeded_with_its_report_lost(queue: &impl JobQueue) {
    queue.enqueue(Job { lease: Lease::new(2, 10), ..build_job("job_1", "rev_1", 1) }).await.unwrap();
    for (tried, started) in [(1, 0), (2, 100)] {
        let claimed = queue.claim(&server("s1"), &mine(), at(started), LEASE, &any).await.unwrap().unwrap();
        assert_eq!(claimed.lease.attempts, tried);
        queue.finish(&job("job_1"), &server("s1"), at(started + 1), Ok(())).await.unwrap();
        let again = queue.build_again(&job("job_1"), at(started + 70)).await.unwrap();
        assert_eq!(again.lease.state == JobState::Queued, tried == 1, "try {tried}: {again:?}");
        assert_eq!(Some(again), queue.get(&job("job_1")).await.unwrap(), "try {tried}: kept as returned");
    }
    assert!(!queue.is_told(&job("job_1")).await.unwrap(), "its deployment is still to be failed");
    assert_eq!(ids(queue.untold(at(400)).await.unwrap()), ["job_1"]);
}

pub async fn builds_again_nothing_but_what_succeeded(queue: &impl JobQueue) {
    builds_that_end(queue).await;
    queue.enqueue(build_job("job_waits", "rev_4", 1)).await.unwrap();
    for other in ["job_waits", "job_ran_out", "job_failed"] {
        let kept = queue.get(&job(other)).await.unwrap();
        let refused = queue.build_again(&job(other), at(40)).await;
        assert_eq!(refused, Err(JobQueueError::Lease(LeaseError::NotClaimable)), "{other}");
        assert_eq!(queue.get(&job(other)).await.unwrap(), kept, "{other} is as it was");
    }
    let missing = Err(JobQueueError::UnknownJob(job("job_none")));
    assert_eq!(queue.build_again(&job("job_none"), at(40)).await, missing);
}

pub async fn holds_nothing_of_a_job_that_ends_no_deployment(queue: &impl JobQueue) {
    let deploy = build_job("job_1", "rev_1", 1);
    let ahead = Job { id: job("job_ahead"), kind: deploy.kind.ahead().unwrap(), ..deploy.clone() };
    queue.enqueue(deploy).await.unwrap();
    for other in [ahead, run_job("run_1", "true", 2)] {
        let id = queue.enqueue(other).await.unwrap().id;
        queue.claim(&server("s2"), &mine(), at(0), LEASE, &|job| job.id == id).await.unwrap().unwrap();
        queue.finish(&id, &server("s2"), at(1), Err("no".to_owned())).await.unwrap();
        assert!(queue.is_told(&id).await.unwrap(), "{id} ends no deployment");
    }
    assert!(ids(queue.untold(at(400)).await.unwrap()).is_empty());
}

/// What may still end a deployment, the oldest first: the builds that wait or run, and those that ended untold.
pub async fn lists_the_deploys_builds_that_may_still_end_a_deployment(queue: &impl JobQueue) {
    builds_that_end(queue).await;
    let waits = build_job("job_waits", "rev_4", 1);
    let ahead = Job { id: job("job_ahead"), kind: waits.kind.ahead().unwrap(), ..waits.clone() };
    let others = [ahead, run_job("run_1", "true", 2), theirs(build_job("job_theirs", "rev_5", 1))];
    for queued in [waits].into_iter().chain(others) {
        queue.enqueue(queued).await.unwrap();
    }
    let kept =
        queue.claim(&server("s1"), &mine(), at(40), LEASE, &|j| j.id == job("job_waits")).await.unwrap();
    queue.enqueue(build_job("job_last", "rev_6", 1)).await.unwrap();
    queue.told(&job("job_failed")).await.unwrap();
    // At no time given: a lease that ran out is a build that has not ended until the queue says so (`expire`).
    let unended = queue.unended(&mine()).await.unwrap();
    assert_eq!(unended.get(2), kept.as_ref(), "as it is kept");
    assert_eq!(ids(unended), ["job_ran_out", "job_ready", "job_waits", "job_last"]);
    assert!(queue.unended(&[]).await.unwrap().is_empty(), "and nothing of no project");
}

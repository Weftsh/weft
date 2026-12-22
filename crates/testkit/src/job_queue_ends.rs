//! The part of the `JobQueue` contract about a build whose end the queue holds until it is told: what ended a deploy is
//! said once at least, whatever stops between the two (`specs/tla/Deploys.tla`).

use weft_domain::{Job, JobState, Lease};
use weft_ports::JobQueue;

use super::{LEASE, any, at, build_job, ids, job, mine, run_job, server};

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

/// A build that failed and was not told is handed out again, to one caller at a time.
pub async fn hands_out_a_failed_builds_end_until_it_is_told(queue: &impl JobQueue) {
    builds_that_end(queue).await;
    assert!(ids(queue.untold(at(60)).await.unwrap()).is_empty(), "whoever ended it has a minute");
    let handed = queue.untold(at(61)).await.unwrap();
    assert!(matches!(handed[0].lease.state, JobState::Failed { .. }), "as it ended: {handed:?}");
    assert_eq!(ids(handed), ["job_failed"], "never one that succeeded: its server says what it built");
    assert_eq!(ids(queue.untold(at(91)).await.unwrap()), ["job_ran_out"], "and each to one caller a minute");
    queue.told(&job("job_ran_out")).await.unwrap();
    assert_eq!(ids(queue.untold(at(400)).await.unwrap()), ["job_failed"], "until it is told");
}

pub async fn holds_nothing_of_a_job_that_ends_no_deployment(queue: &impl JobQueue) {
    let deploy = build_job("job_1", "rev_1", 1);
    let ahead = Job { id: job("job_ahead"), kind: deploy.kind.ahead().unwrap(), ..deploy };
    for other in [ahead, run_job("run_1", "true", 2)] {
        let id = queue.enqueue(other).await.unwrap().id;
        queue.claim(&server("s2"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap();
        queue.finish(&id, &server("s2"), at(1), Err("no".to_owned())).await.unwrap();
        assert!(queue.is_told(&id).await.unwrap(), "{id} ends no deployment");
    }
    assert!(ids(queue.untold(at(400)).await.unwrap()).is_empty());
}

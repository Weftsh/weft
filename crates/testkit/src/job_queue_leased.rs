//! The part of the `JobQueue` contract about who is at work: the jobs under a live lease (decision 0247).

use weft_domain::{Job, Lease, ServerId, Timestamp};
use weft_ports::JobQueue;

use super::{LEASE, any, at, build_job, ids, job, mine, run_job, server, theirs};

/// The jobs listed at `now`, each with the server that holds it.
async fn held(queue: &impl JobQueue, now: Timestamp) -> Vec<(String, Option<ServerId>)> {
    let listed = queue.leased(&mine(), now).await.unwrap();
    listed.iter().map(|job| (job.id.to_string(), job.lease.holder(now).cloned())).collect()
}

/// `added`, queued and handed to `to` at once.
async fn handed(queue: &impl JobQueue, added: Job, to: &str) {
    let (id, project) = (queue.enqueue(added.clone()).await.unwrap().id, added.kind.app().0.clone());
    let taken = queue.claim(&server(to), &[project], at(0), LEASE, &|job| job.id == id).await.unwrap();
    assert_eq!(taken.map(|job| job.id), Some(id));
}

pub async fn lists_every_kind_of_job_under_a_live_lease_with_its_server(queue: &impl JobQueue) {
    let deploy = build_job("job_1", "rev_1", 1);
    let beside = build_job("job_2", "rev_2", 1);
    let ahead = Job { id: job("job_ahead"), kind: beside.kind.ahead().unwrap(), ..beside.clone() };
    queue.enqueue(beside).await.unwrap();
    handed(queue, deploy, "s1").await;
    handed(queue, ahead, "s2").await;
    handed(queue, run_job("run_1", "true", 2), "s3").await;
    let expected = [("job_1", "s1"), ("job_ahead", "s2")].map(|(id, s)| (id.to_owned(), Some(server(s))));
    let listed = held(queue, at(1)).await;
    assert_eq!(listed[..2], expected, "a deploy and a prebuild, and not the deploy that waits: {listed:?}");
    assert_eq!(listed.len(), 3, "and a run: {listed:?}");
    let run = queue.leased(&mine(), at(1)).await.unwrap().pop().unwrap();
    assert_eq!(Some(run.clone()), queue.get(&run.id).await.unwrap(), "as it is kept");
}

pub async fn lists_no_job_whose_lease_ran_out_or_that_ended_or_waits(queue: &impl JobQueue) {
    for (id, revision) in [("job_quiet", "rev_1"), ("job_renewed", "rev_2"), ("job_done", "rev_3")] {
        handed(queue, Job { lease: Lease::new(2, 10), ..build_job(id, revision, 1) }, "s1").await;
    }
    queue.enqueue(build_job("job_waits", "rev_4", 1)).await.unwrap();
    queue.finish(&job("job_done"), &server("s1"), at(1), Ok(())).await.unwrap();
    queue.renew(&job("job_renewed"), &server("s1"), at(20), LEASE).await.unwrap();
    let both = queue.leased(&mine(), at(29)).await.unwrap();
    assert_eq!(ids(both), ["job_quiet", "job_renewed"]);
    assert_eq!(ids(queue.leased(&mine(), at(30)).await.unwrap()), ["job_renewed"], "to the second it ends");
    assert!(queue.leased(&mine(), at(50)).await.unwrap().is_empty());
}

pub async fn lists_no_other_projects_leases(queue: &impl JobQueue) {
    handed(queue, theirs(build_job("job_theirs", "rev_1", 1)), "s1").await;
    let kept = queue.claim(&server("s2"), &mine(), at(0), LEASE, &any).await.unwrap();
    assert_eq!(kept, None, "nothing of ours waits");
    assert!(queue.leased(&mine(), at(1)).await.unwrap().is_empty());
    assert!(queue.leased(&[], at(1)).await.unwrap().is_empty(), "and nothing of no project");
}

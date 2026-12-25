//! Which of many jobs' work is there already, held to what `enqueue` answers for each (`JobQueue::there_already`).

use weft_domain::{Job, JobId, JobKind, RevisionId};
use weft_ports::JobQueue;

use super::{LEASE, at, build_job, mine, rebuild_job, run_job, server};

/// One rebuild of `revision` for server s2, asked from the folder f1 in `round`.
fn asked(id: &str, revision: &str, round: u64) -> Job {
    let mut job = rebuild_job(id, "f1", round);
    let JobKind::Build { revision: of, .. } = &mut job.kind else { unreachable!("a build") };
    *of = RevisionId::parse(revision).unwrap();
    job
}

/// Queues `job`, and has s2 take it.
async fn running(queue: &impl JobQueue, job: Job) -> JobId {
    let id = queue.enqueue(job).await.unwrap().id;
    queue.claim(&server("s2"), &mine(), at(0), LEASE, &|job| job.id == id).await.unwrap().unwrap();
    id
}

/// Queues `job`, and has s2 end it with `outcome`.
async fn ended(queue: &impl JobQueue, job: Job, outcome: Result<(), &str>) {
    let id = running(queue, job).await;
    queue.finish(&id, &server("s2"), at(1), outcome.map_err(str::to_owned)).await.unwrap();
}

/// A rebuild in each state, named for it, as it stands in round 2, and one job of every other kind.
async fn queue_one_of_each(queue: &impl JobQueue) {
    queue.enqueue(asked("job_queued", "rev_queued", 2)).await.unwrap();
    running(queue, asked("job_running", "rev_running", 2)).await;
    ended(queue, asked("job_done", "rev_done", 2), Ok(())).await;
    ended(queue, asked("job_gave_up", "rev_gave_up", 2), Err("unreachable")).await;
    ended(queue, asked("job_gave_up_before", "rev_gave_up_before", 1), Err("unreachable")).await;
    queue.enqueue(asked("job_waits", "rev_waits", 1)).await.unwrap();
    running(queue, asked("job_runs_on", "rev_runs_on", 1)).await;
    // One that gave up in this round while the one of the round after waits: a control plane whose clock is behind asks.
    ended(queue, asked("job_both", "rev_both", 2), Err("unreachable")).await;
    queue.enqueue(asked("job_both_after", "rev_both", 3)).await.unwrap();
    queue.enqueue(rebuild_job("job_other_folder", "f2", 2)).await.unwrap();
    queue.enqueue(build_job("job_deploy", "rev_deploy", 1)).await.unwrap();
    queue.enqueue(run_job("run_1", "true", 1)).await.unwrap();
}

/// The work of each of those jobs, asked for again in round 2, with the job that stands for it, if one does.
fn asked_again() -> Vec<(Job, Option<&'static str>)> {
    let again = |revision: &str| asked(&format!("new_{revision}"), &format!("rev_{revision}"), 2);
    vec![
        (again("queued"), Some("job_queued")),
        (again("running"), Some("job_running")),
        (again("done"), Some("job_done")),
        (again("gave_up"), Some("job_gave_up")),
        (again("gave_up_before"), None),
        (again("waits"), Some("job_waits")),
        (again("runs_on"), Some("job_runs_on")),
        (again("both"), Some("job_both")),
        // Queued for the folder f2 alone.
        (again("1"), None),
        (again("never"), None),
        (build_job("new_deploy", "rev_deploy", 2), Some("job_deploy")),
        (build_job("new_other", "rev_other", 2), None),
        (run_job("run_1", "true", 2), Some("run_1")),
        (run_job("run_2", "true", 2), None),
    ]
}

pub async fn says_which_work_is_there_already_as_enqueue_would(queue: &impl JobQueue) {
    queue_one_of_each(queue).await;
    let work = asked_again();
    let kinds: Vec<&JobKind> = work.iter().map(|(job, _)| &job.kind).collect();
    let mut standing = queue.there_already(&kinds).await.unwrap();
    for (job, expected) in work {
        let stands = standing.remove(&job.kind.idempotency_key());
        assert_eq!(stands.as_ref().map(|there| there.id.as_str()), expected, "asked as {}", job.id);
        let answer = queue.enqueue(job.clone()).await.unwrap();
        assert_eq!(answer, stands.unwrap_or(job), "what enqueue answers");
    }
    assert!(standing.is_empty(), "nothing that was not asked about: {standing:?}");
    assert!(queue.there_already(&[]).await.unwrap().is_empty());
}

//! The `JobQueue` contract: `weft_testkit::job_queue_contract!((queue, guard))`.

use std::time::Duration;

use weft_domain::{
    Job, JobId, JobKind, JobState, Lease, LeaseError, MOST_WAITING_JOBS, ProjectId, Rebuild, RepoRef,
    RevisionId, RootDirectory, ServerId, Timestamp,
};
use weft_ports::{JobQueue, JobQueueError};

const LEASE: Duration = Duration::from_secs(30);

pub fn build_job(id: &str, revision: &str, created: u64) -> Job {
    Job {
        id: JobId::parse(id).unwrap(),
        kind: JobKind::Build {
            project: ProjectId::parse("prj_1").unwrap(),
            revision: RevisionId::parse(revision).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            branch: "main".to_owned(),
            environment: weft_domain::EnvTarget::Production,
            commit: None,
            root: None,
            pushed: true,
            again: None,
            ahead: false,
        },
        lease: Lease::new(2, 10),
        created_at: Timestamp::from_millis(created),
    }
}

/// Every job is the caller's to take: who may build what is decided above the queue (placement).
fn any(_: &Job) -> bool {
    true
}

/// The project every job here is of, unless it says another's.
pub fn mine() -> [ProjectId; 1] {
    [ProjectId::parse("prj_1").unwrap()]
}

/// `job`, asked for by another project.
fn theirs(mut job: Job) -> Job {
    let (JobKind::Build { project, .. } | JobKind::Run { project, .. }) = &mut job.kind;
    *project = ProjectId::parse("prj_2").unwrap();
    job
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

pub async fn keeps_everything_a_job_asks_for(queue: &impl JobQueue) {
    let mut job = build_job("job_1", "rev_1", 1);
    let JobKind::Build { commit, root, .. } = &mut job.kind else { unreachable!("a build") };
    *commit = Some("0123abc".to_owned());
    *root = RootDirectory::parse("web/site").unwrap();
    queue.enqueue(job.clone()).await.unwrap();
    assert_eq!(queue.get(&job.id).await.unwrap().map(|j| j.kind), Some(job.kind));
}

pub async fn enqueues_the_same_work_once(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    let again = queue.enqueue(build_job("job_2", "rev_1", 2)).await.unwrap();
    assert_eq!(again.id.as_str(), "job_1");
    assert_eq!(queue.get(&JobId::parse("job_2").unwrap()).await.unwrap(), None);
}

/// A run of `command` against rev_1, for server s2 alone, tried once (decision 0083).
pub fn run_job(id: &str, command: &str, created: u64) -> Job {
    Job {
        id: JobId::parse(id).unwrap(),
        kind: JobKind::Run {
            run: JobId::parse(id).unwrap(),
            project: ProjectId::parse("prj_1").unwrap(),
            revision: RevisionId::parse("rev_1").unwrap(),
            environment: weft_domain::EnvTarget::Preview,
            command: weft_domain::RunCommand::parse(command).unwrap(),
            server: server("s2"),
        },
        lease: Lease::new(weft_domain::RUN_ATTEMPTS, 10),
        created_at: Timestamp::from_millis(created),
    }
}

pub async fn keeps_each_run_and_never_hands_one_out_twice(queue: &impl JobQueue) {
    let command = "node scripts/migrate.js --to 'latest' && echo \"done\"\nline two";
    let first = queue.enqueue(run_job("run_1", command, 1)).await.unwrap();
    assert_eq!(queue.get(&first.id).await.unwrap().map(|j| j.kind), Some(run_job("run_1", command, 1).kind));
    let second = queue.enqueue(run_job("run_2", command, 2)).await.unwrap();
    assert_eq!(second.id.as_str(), "run_2", "the same command, asked again, is a run of its own");
    queue.claim(&server("s2"), &mine(), at(0), LEASE, &|job| job.id == first.id).await.unwrap().unwrap();
    assert_eq!(
        queue.claim(&server("s2"), &mine(), at(31), LEASE, &|job| job.id == first.id).await.unwrap(),
        None
    );
    let expired = queue.expire(at(31)).await.unwrap();
    assert_eq!(expired.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["run_1"]);
    let failed = queue.get(&first.id).await.unwrap().unwrap();
    assert!(matches!(failed.lease.state, JobState::Failed { .. }), "{failed:?}");
    queue.claim(&server("s2"), &mine(), at(32), LEASE, &any).await.unwrap().unwrap();
    let reason = Err("the command exited with code 3".to_owned());
    let done = queue.finish(&second.id, &server("s2"), at(33), reason).await.unwrap();
    assert_eq!(done.lease.state, JobState::Failed { reason: "the command exited with code 3".to_owned() });
}

pub async fn queues_a_prebuild_beside_its_deploys_build_once(queue: &impl JobQueue) {
    let deploy = queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    let ahead =
        Job { id: JobId::parse("job_2").unwrap(), kind: deploy.kind.ahead().unwrap(), ..deploy.clone() };
    let queued = queue.enqueue(ahead.clone()).await.unwrap();
    assert_eq!(queued.id.as_str(), "job_2", "work of its own beside the deploy's build");
    assert_eq!(queue.get(&ahead.id).await.unwrap().map(|j| j.kind), Some(ahead.kind.clone()));
    let again = queue.enqueue(Job { id: JobId::parse("job_3").unwrap(), ..ahead }).await.unwrap();
    assert_eq!((again.id.as_str(), again.lease.state), ("job_2", JobState::Queued), "once, with its state");
    let only_ahead = |job: &Job| job.kind.is_ahead();
    let taken = queue.claim(&server("s2"), &mine(), at(0), LEASE, &only_ahead).await.unwrap().unwrap();
    queue.finish(&taken.id, &server("s2"), at(1), Err("built on s2: it failed".to_owned())).await.unwrap();
    let after = queue.enqueue(Job { id: JobId::parse("job_4").unwrap(), ..taken }).await.unwrap();
    assert_eq!(
        after.lease.state,
        JobState::Failed { reason: "built on s2: it failed".to_owned() },
        "not again"
    );
    assert_eq!(queue.get(&deploy.id).await.unwrap().map(|j| j.lease.state), Some(JobState::Queued));
}

/// A rebuild of rev_1 for server s2, asked from `folder` in `round`.
fn rebuild_job(id: &str, folder: &str, round: u64) -> Job {
    let mut job = build_job(id, "rev_1", 2);
    let JobKind::Build { commit, again, .. } = &mut job.kind else { unreachable!("a build") };
    *commit = Some("a".repeat(40));
    *again = Some(Rebuild { server: server("s2"), folder: folder.to_owned(), round });
    job
}

pub async fn keeps_a_rebuild_apart_from_the_deploys_build(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    let rebuild = |id: &str, folder: &str| rebuild_job(id, folder, 1);
    let first = queue.enqueue(rebuild("job_2", "f1")).await.unwrap();
    assert_eq!(first.id.as_str(), "job_2", "a rebuild is work of its own");
    assert_eq!(queue.get(&first.id).await.unwrap().map(|j| j.kind), Some(rebuild("job_2", "f1").kind));
    let asked_again = queue.enqueue(rebuild("job_3", "f1")).await.unwrap();
    assert_eq!(asked_again.id.as_str(), "job_2", "asked again from the same folder: the same job");
    let new_folder = queue.enqueue(rebuild("job_4", "f2")).await.unwrap();
    assert_eq!(new_folder.id.as_str(), "job_4", "a folder lost again is answered again");
}

pub async fn queues_a_rebuild_again_once_the_last_gave_up_and_never_two_at_once(queue: &impl JobQueue) {
    let first = queue.enqueue(rebuild_job("job_1", "f1", 1)).await.unwrap();
    let next_round = queue.enqueue(rebuild_job("job_2", "f1", 2)).await.unwrap();
    assert_eq!(next_round.id, first.id, "still queued from the last round: not queued again beside itself");
    let held = queue.claim(&server("s2"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap();
    queue.finish(&held.id, &server("s2"), at(1), Err("unreachable".to_owned())).await.unwrap();
    let gave_up = queue.get(&first.id).await.unwrap().unwrap().lease.state;
    assert!(matches!(gave_up, JobState::Failed { .. }), "{gave_up:?}");
    let same_round = queue.enqueue(rebuild_job("job_3", "f1", 1)).await.unwrap();
    assert_eq!(same_round.id, first.id, "in the round it gave up in, it stays given up");
    let again = queue.enqueue(rebuild_job("job_4", "f1", 2)).await.unwrap();
    assert_eq!(
        (again.id.as_str(), again.lease.state),
        ("job_4", JobState::Queued),
        "the next round asks again"
    );
    let beside = queue.enqueue(rebuild_job("job_5", "f1", 3)).await.unwrap();
    assert_eq!(beside.id.as_str(), "job_4");
}

pub async fn hands_out_the_oldest_job_and_each_job_to_one_server(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    queue.enqueue(build_job("job_2", "rev_2", 2)).await.unwrap();
    let first = queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap();
    let second = queue.claim(&server("s2"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap();
    assert_eq!((first.id.as_str(), second.id.as_str()), ("job_1", "job_2"));
    assert_eq!(queue.claim(&server("s3"), &mine(), at(0), LEASE, &any).await.unwrap(), None);
}

pub async fn gives_an_expired_lease_to_another_server_and_refuses_the_first(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    let id = queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap().id;
    let taken = queue.claim(&server("s2"), &mine(), at(31), LEASE, &any).await.unwrap().unwrap();
    assert_eq!(taken.id, id);
    let late = queue.finish(&id, &server("s1"), at(32), Ok(())).await;
    assert_eq!(late, Err(JobQueueError::Lease(LeaseError::NotHolder)));
    let done = queue.finish(&id, &server("s2"), at(33), Ok(())).await.unwrap();
    assert_eq!(done.lease.state, JobState::Succeeded);
}

pub async fn renews_only_for_the_holder(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    let id = queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap().id;
    queue.renew(&id, &server("s1"), at(25), LEASE).await.unwrap();
    assert_eq!(
        queue.claim(&server("s2"), &mine(), at(40), LEASE, &any).await.unwrap(),
        None,
        "renewed until 55"
    );
    let stranger = queue.renew(&id, &server("s2"), at(40), LEASE).await;
    assert_eq!(stranger, Err(JobQueueError::Lease(LeaseError::NotHolder)));
    let unknown = JobId::parse("job_404").unwrap();
    assert_eq!(
        queue.renew(&unknown, &server("s1"), at(40), LEASE).await,
        Err(JobQueueError::UnknownJob(unknown))
    );
}

pub async fn fails_jobs_whose_last_attempt_ran_out(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap();
    assert_eq!(queue.expire(at(31)).await.unwrap(), vec![], "an attempt is left");
    queue.claim(&server("s2"), &mine(), at(31), LEASE, &any).await.unwrap();
    let expired = queue.expire(at(62)).await.unwrap();
    assert_eq!(expired.len(), 1);
    assert!(matches!(expired[0].lease.state, JobState::Failed { .. }));
    assert_eq!(queue.expire(at(100)).await.unwrap(), vec![], "a failed job expires once");
}

/// Three deploys' builds handed to `s1`: one it never says more of, one failed and one ready.
async fn builds_that_end(queue: &impl JobQueue) {
    for (id, revision) in [("job_ran_out", "rev_1"), ("job_failed", "rev_2"), ("job_ready", "rev_3")] {
        let lease = Lease::new(1, 10);
        queue.enqueue(Job { lease, ..build_job(id, revision, 1) }).await.unwrap();
        queue.claim(&server("s1"), at(0), LEASE, &any).await.unwrap().unwrap();
    }
    queue.finish(&job("job_failed"), &server("s1"), at(1), Err("npm said no".to_owned())).await.unwrap();
    queue.finish(&job("job_ready"), &server("s1"), at(1), Ok(())).await.unwrap();
    assert_eq!(ids(queue.expire(at(31)).await.unwrap()), ["job_ran_out"]);
}

fn job(id: &str) -> JobId {
    JobId::parse(id).unwrap()
}

fn ids(jobs: Vec<Job>) -> Vec<String> {
    jobs.into_iter().map(|job| job.id.to_string()).collect()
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
        queue.claim(&server("s2"), at(0), LEASE, &any).await.unwrap().unwrap();
        queue.finish(&id, &server("s2"), at(1), Err("no".to_owned())).await.unwrap();
        assert!(queue.is_told(&id).await.unwrap(), "{id} ends no deployment");
    }
    assert!(ids(queue.untold(at(400)).await.unwrap()).is_empty());
}

pub async fn hands_out_only_what_the_caller_accepts_and_lists_what_waits(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    queue.enqueue(build_job("job_2", "rev_2", 2)).await.unwrap();
    let waiting: Vec<String> =
        queue.waiting(&mine(), at(0)).await.unwrap().iter().map(|j| j.id.to_string()).collect();
    assert_eq!(waiting, ["job_1", "job_2"]);
    let only_two = |job: &Job| job.id.as_str() == "job_2";
    let taken = queue.claim(&server("s1"), &mine(), at(0), LEASE, &only_two).await.unwrap().unwrap();
    assert_eq!(taken.id.as_str(), "job_2", "the older job is not the caller's");
    let waiting: Vec<String> =
        queue.waiting(&mine(), at(0)).await.unwrap().iter().map(|j| j.id.to_string()).collect();
    assert_eq!(waiting, ["job_1"], "a leased job is not waiting");
    assert_eq!(queue.claim(&server("s1"), &mine(), at(0), LEASE, &only_two).await.unwrap(), None);
}

pub async fn reads_and_hands_out_only_the_jobs_of_the_projects_asked_about(queue: &impl JobQueue) {
    queue.enqueue(theirs(build_job("job_1", "rev_1", 1))).await.unwrap();
    queue.enqueue(build_job("job_2", "rev_2", 2)).await.unwrap();
    let waiting = queue.waiting(&mine(), at(0)).await.unwrap();
    assert_eq!(waiting.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["job_2"]);
    let taken = queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap().unwrap();
    assert_eq!(taken.id.as_str(), "job_2", "the older job is another project's");
    assert_eq!(queue.claim(&server("s1"), &mine(), at(0), LEASE, &any).await.unwrap(), None);
    assert_eq!(queue.waiting(&[], at(0)).await.unwrap(), vec![], "no project, no jobs");
}

pub async fn holds_a_project_to_the_most_it_may_have_waiting(queue: &impl JobQueue) {
    for n in 1..MOST_WAITING_JOBS {
        queue.enqueue(build_job(&format!("job_{n}"), &format!("rev_{n}"), 1)).await.unwrap();
    }
    let run = queue.enqueue(run_job("run_1", "npm run seed", 1)).await.unwrap();
    let full = Err(JobQueueError::Full(MOST_WAITING_JOBS));
    assert_eq!(queue.enqueue(build_job("job_over", "rev_over", 2)).await, full);
    assert_eq!(queue.enqueue(run_job("run_over", "npm run seed", 2)).await, full);
    assert_eq!(
        queue.get(&JobId::parse("job_over").unwrap()).await.unwrap(),
        None,
        "refused, it leaves nothing"
    );
    let again = queue.enqueue(build_job("job_again", "rev_1", 2)).await.unwrap();
    assert_eq!(again.id.as_str(), "job_1", "work already queued is no more work");
    let of_run = |job: &Job| job.id == run.id;
    queue.claim(&server("s2"), &mine(), at(0), LEASE, &of_run).await.unwrap().unwrap();
    assert_eq!(queue.enqueue(build_job("job_over", "rev_over", 2)).await, full, "one running still counts");
    queue.finish(&run.id, &server("s2"), at(1), Ok(())).await.unwrap();
    assert_eq!(queue.enqueue(build_job("job_over", "rev_over", 2)).await.unwrap().id.as_str(), "job_over");
}

pub async fn counts_against_a_project_only_the_work_asked_for_in_it(queue: &impl JobQueue) {
    for n in 0..MOST_WAITING_JOBS {
        queue.enqueue(build_job(&format!("job_{n}"), &format!("rev_{n}"), 1)).await.unwrap();
    }
    let rebuild = queue.enqueue(rebuild_job("job_rebuild", "f1", 1)).await.unwrap();
    assert_eq!(rebuild.id.as_str(), "job_rebuild", "Weft's own work for the project is not counted");
    let other = queue.enqueue(theirs(build_job("job_other", "rev_other", 2))).await.unwrap();
    assert_eq!(other.id.as_str(), "job_other", "another project's room is its own");
}

/// A build's last lines are why it failed.
pub async fn takes_text_whatever_a_program_put_in_it(queue: &impl JobQueue) {
    queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
    let held = queue.claim(&server("s1"), at(0), LEASE, &any).await.unwrap().unwrap();
    queue.finish(&held.id, &server("s1"), at(1), Err(crate::HOSTILE.to_owned())).await.unwrap();
    let kept = queue.get(&held.id).await.unwrap().unwrap().lease.state;
    assert_eq!(kept, JobState::Failed { reason: crate::HOSTILE_KEPT.to_owned() });
}

pub async fn tells_only_the_server_that_finished_a_job_that_it_is_finished(queue: &impl JobQueue) {
    let refused = async |id: &JobId, by: &str| {
        let retried = queue.finish(id, &server(by), at(70), Ok(())).await;
        matches!(retried, Err(JobQueueError::Lease(LeaseError::NotHolder)))
    };
    let first = queue.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap().id;
    queue.claim(&server("s1"), at(0), LEASE, &any).await.unwrap().unwrap();
    queue.claim(&server("s2"), at(31), LEASE, &any).await.unwrap().unwrap();
    queue.finish(&first, &server("s2"), at(40), Ok(())).await.unwrap();
    assert!(refused(&first, "s1").await, "it once held the job, and another finished it");
    let again = queue.finish(&first, &server("s2"), at(70), Ok(())).await;
    assert_eq!(again, Err(JobQueueError::Lease(LeaseError::Finished)), "a retry");
    let second = queue.enqueue(run_job("run_1", "true", 2)).await.unwrap().id;
    queue.claim(&server("s2"), at(0), LEASE, &any).await.unwrap().unwrap();
    queue.expire(at(31)).await.unwrap();
    assert!(refused(&second, "s1").await);
    let late = queue.finish(&second, &server("s2"), at(70), Ok(())).await;
    assert_eq!(late, Err(JobQueueError::Lease(LeaseError::Finished)), "it ended under this server's lease");
}

#[macro_export]
macro_rules! job_queue_contract {
    (async $make:expr, $run:path) => {
        mod job_queue_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(job_queue; async $make, $run; keeps_everything_a_job_asks_for,
                takes_text_whatever_a_program_put_in_it, enqueues_the_same_work_once,
                keeps_a_rebuild_apart_from_the_deploys_build,
                queues_a_prebuild_beside_its_deploys_build_once,
                queues_a_rebuild_again_once_the_last_gave_up_and_never_two_at_once,
                hands_out_the_oldest_job_and_each_job_to_one_server,
                gives_an_expired_lease_to_another_server_and_refuses_the_first,
                renews_only_for_the_holder, tells_only_the_server_that_finished_a_job_that_it_is_finished,
                fails_jobs_whose_last_attempt_ran_out,
                holds_a_builds_end_until_it_is_told,
                hands_out_a_failed_builds_end_until_it_is_told,
                holds_nothing_of_a_job_that_ends_no_deployment,
                keeps_each_run_and_never_hands_one_out_twice,
                hands_out_only_what_the_caller_accepts_and_lists_what_waits,
                reads_and_hands_out_only_the_jobs_of_the_projects_asked_about,
                holds_a_project_to_the_most_it_may_have_waiting,
                counts_against_a_project_only_the_work_asked_for_in_it);
        }
    };
    ($make:expr) => {
        mod job_queue_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(job_queue; sync $make; keeps_everything_a_job_asks_for,
                takes_text_whatever_a_program_put_in_it, enqueues_the_same_work_once,
                keeps_a_rebuild_apart_from_the_deploys_build,
                queues_a_prebuild_beside_its_deploys_build_once,
                queues_a_rebuild_again_once_the_last_gave_up_and_never_two_at_once,
                hands_out_the_oldest_job_and_each_job_to_one_server,
                gives_an_expired_lease_to_another_server_and_refuses_the_first,
                renews_only_for_the_holder, tells_only_the_server_that_finished_a_job_that_it_is_finished,
                fails_jobs_whose_last_attempt_ran_out,
                holds_a_builds_end_until_it_is_told,
                hands_out_a_failed_builds_end_until_it_is_told,
                holds_nothing_of_a_job_that_ends_no_deployment,
                keeps_each_run_and_never_hands_one_out_twice,
                hands_out_only_what_the_caller_accepts_and_lists_what_waits,
                reads_and_hands_out_only_the_jobs_of_the_projects_asked_about,
                holds_a_project_to_the_most_it_may_have_waiting,
                counts_against_a_project_only_the_work_asked_for_in_it);
        }
    };
}

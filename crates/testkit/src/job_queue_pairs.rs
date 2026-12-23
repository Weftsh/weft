//! The part of the `JobQueue` contract about a deploy's own job and its prebuild (decision 0094): one of the two at a time
//! is handed out (`specs/tla/BuildServers.tla`), and what became of a prebuild is read without queueing it again.

use std::collections::BTreeMap;

use weft_domain::{Job, JobState, Lease, Prebuild, RevisionId, STOPPED_RESPONDING};
use weft_ports::JobQueue;

use super::{LEASE, any, at, build_job, job, mine, rebuild_job, run_job, server, theirs};

/// `deploy`'s prebuild.
pub fn prebuild_of(id: &str, deploy: &Job) -> Job {
    Job { id: job(id), kind: deploy.kind.ahead().unwrap(), ..deploy.clone() }
}

/// The deploy of rev_1 with its prebuild beside it, both queued.
async fn both_queued(queue: &impl JobQueue) {
    let deploy = queue.enqueue(build_job("job_deploy", "rev_1", 1)).await.unwrap();
    queue.enqueue(prebuild_of("job_ahead", &deploy)).await.unwrap();
}

/// Which job `asking` is given, `seconds` in, when it may take `wanted`.
async fn given(queue: &impl JobQueue, asking: &str, wanted: &[&str], seconds: u64) -> Option<String> {
    let wanted = |job: &Job| wanted.contains(&job.id.as_str());
    let claimed = queue.claim(&server(asking), &mine(), at(seconds), LEASE, &wanted).await.unwrap();
    claimed.map(|job| job.id.to_string())
}

fn is(id: &str) -> Option<String> {
    Some(id.to_owned())
}

/// Held live, ended, out of attempts or never queued: with no deploy's job that waits, its prebuild is built for nobody.
pub async fn hands_out_a_prebuild_only_while_its_deploys_job_waits(queue: &impl JobQueue) {
    let ahead = ["job_ahead"];
    let deploy = Job { lease: Lease::new(2, 10), ..build_job("job_deploy", "rev_1", 1) };
    let prebuild = Job { lease: Lease::new(9, 10), ..prebuild_of("job_ahead", &deploy) };
    queue.enqueue(prebuild).await.unwrap();
    assert_eq!(given(queue, "s2", &ahead, 0).await, None, "its deploy was never queued");
    queue.enqueue(deploy).await.unwrap();
    assert_eq!(given(queue, "s2", &ahead, 0).await, is("job_ahead"), "it waits");
    assert_eq!(given(queue, "s1", &["job_deploy"], 30).await, is("job_deploy"));
    assert_eq!(given(queue, "s2", &ahead, 31).await, None, "a server holds the deploy's job");
    assert_eq!(given(queue, "s2", &ahead, 60).await, is("job_ahead"), "that server's lease ran out");
    assert_eq!(given(queue, "s1", &["job_deploy"], 90).await, is("job_deploy"), "its last attempt");
    assert_eq!(given(queue, "s2", &ahead, 120).await, None, "the deploy's job is out of attempts");
    queue.expire(at(120)).await.unwrap();
    assert_eq!(given(queue, "s2", &ahead, 121).await, None, "and has ended");
}

pub async fn hands_out_no_deploys_job_while_a_server_holds_its_prebuild(queue: &impl JobQueue) {
    both_queued(queue).await;
    assert_eq!(given(queue, "s2", &["job_ahead"], 0).await, is("job_ahead"));
    for asking in ["s1", "s2"] {
        assert_eq!(given(queue, asking, &["job_deploy"], 29).await, None, "{asking}, while s2 holds it");
    }
    queue.renew(&job("job_ahead"), &server("s2"), at(29), LEASE).await.unwrap();
    assert_eq!(given(queue, "s1", &["job_deploy"], 58).await, None, "nor once s2 renewed it");
    let waits = queue.waiting(&mine(), at(58)).await.unwrap();
    assert_eq!(waits.iter().map(|job| job.id.as_str()).collect::<Vec<_>>(), ["job_deploy"], "it waits still");
}

/// The revisions whose prebuild `stands` leaves held by nobody at second 30.
const HELD_BY_NOBODY: [&str; 6] =
    ["rev_none", "rev_queued", "rev_lapsed", "rev_lapsed_last", "rev_done", "rev_failed"];

/// The deploy of `revision`, queued as `job_<revision>`, with its prebuild `ahead_<revision>` as its name says at second
/// 30: none, queued, held by s2 (`rev_held`), its lease run out, on the last attempt too, done or failed.
async fn stands(queue: &impl JobQueue, revision: &str) {
    let deploy = queue.enqueue(build_job(&format!("job_{revision}"), revision, 1)).await.unwrap();
    if revision == "rev_none" {
        return;
    }
    let ahead = format!("ahead_{revision}");
    let tries = if revision == "rev_lapsed_last" { 1 } else { 2 };
    queue.enqueue(Job { lease: Lease::new(tries, 10), ..prebuild_of(&ahead, &deploy) }).await.unwrap();
    if revision == "rev_queued" {
        return;
    }
    let from = if revision == "rev_held" { 20 } else { 0 };
    assert_eq!(given(queue, "s2", &[&ahead], from).await, is(&ahead));
    let outcome = match revision {
        "rev_done" => Ok(()),
        "rev_failed" => Err("npm said no".to_owned()),
        _ => return,
    };
    queue.finish(&job(&ahead), &server("s2"), at(1), outcome).await.unwrap();
}

pub async fn hands_out_a_deploys_job_whose_prebuild_nobody_holds(queue: &impl JobQueue) {
    for revision in HELD_BY_NOBODY {
        stands(queue, revision).await;
        let deploy = format!("job_{revision}");
        assert_eq!(given(queue, "s1", &[&deploy], 30).await, is(&deploy));
    }
}

pub async fn passes_by_what_it_may_not_hand_out_for_the_next(queue: &impl JobQueue) {
    both_queued(queue).await;
    queue.enqueue(build_job("job_next", "rev_2", 2)).await.unwrap();
    assert_eq!(given(queue, "s2", &["job_ahead"], 0).await, is("job_ahead"));
    assert_eq!(given(queue, "s1", &["job_deploy", "job_next"], 1).await, is("job_next"));
    assert_eq!(given(queue, "s3", &["job_deploy", "job_next"], 1).await, None, "nothing is left for it");
}

/// What nobody is to work on is ended whatever stands beside it, by a server that need not hold it.
pub async fn closes_a_job_that_waits_whatever_stands_beside_it(queue: &impl JobQueue) {
    both_queued(queue).await;
    let why = || Err("nobody needs it".to_owned());
    assert_eq!(given(queue, "s1", &["job_deploy"], 0).await, is("job_deploy"));
    let closed = queue.close(&job("job_ahead"), &server("s3"), at(1), why()).await.unwrap().unwrap();
    assert_eq!(closed.lease.state, JobState::Failed { reason: "nobody needs it".to_owned() });
    assert_eq!(queue.get(&closed.id).await.unwrap(), Some(closed), "kept as returned");
    for (gone, what) in [("job_ahead", "ended"), ("job_deploy", "held"), ("job_none", "unknown")] {
        let kept = queue.get(&job(gone)).await.unwrap();
        assert_eq!(queue.close(&job(gone), &server("s3"), at(2), why()).await.unwrap(), None, "{what}");
        assert_eq!(queue.get(&job(gone)).await.unwrap(), kept, "{what}: as it was");
    }
}

/// A deploy that may not be built ends at once, though a server is at work on its prebuild.
pub async fn closes_a_deploys_job_while_a_server_holds_its_prebuild(queue: &impl JobQueue) {
    both_queued(queue).await;
    assert_eq!(given(queue, "s2", &["job_ahead"], 0).await, is("job_ahead"));
    let deploy = job("job_deploy");
    let refused = queue.close(&deploy, &server("s1"), at(1), Err("no card".to_owned())).await.unwrap();
    let failed = JobState::Failed { reason: "no card".to_owned() };
    assert_eq!(refused.map(|job| job.lease.state), Some(failed));
    assert!(!queue.is_told(&deploy).await.unwrap(), "its deployment is still to end with it");
}

pub async fn says_what_became_of_prebuilds_and_queues_none(queue: &impl JobQueue) {
    let revision = |id: &str| RevisionId::parse(id).unwrap();
    for id in HELD_BY_NOBODY.into_iter().chain(["rev_held"]) {
        stands(queue, id).await;
    }
    let other = queue.enqueue(theirs(build_job("job_theirs", "rev_theirs", 1))).await.unwrap();
    queue.enqueue(prebuild_of("ahead_theirs", &other)).await.unwrap();
    let asked: Vec<_> =
        HELD_BY_NOBODY.into_iter().chain(["rev_held", "rev_theirs", "rev_unknown"]).map(revision).collect();
    let expected = BTreeMap::from([
        (revision("rev_queued"), Prebuild::Queued),
        (revision("rev_lapsed"), Prebuild::Queued),
        (revision("rev_lapsed_last"), Prebuild::Queued),
        (revision("rev_held"), Prebuild::Held(server("s2"))),
        (revision("rev_done"), Prebuild::Done),
        (revision("rev_failed"), Prebuild::Failed("npm said no".to_owned())),
    ]);
    let read = queue.prebuilds(&mine(), &asked, at(30)).await.unwrap();
    assert_eq!(read, expected, "one with no prebuild, or of another project, is not in it");
    assert_eq!(queue.get(&job("ahead_rev_none")).await.unwrap(), None, "asking queues nothing");
}

pub async fn says_what_became_of_the_prebuilds_asked_for_alone(queue: &impl JobQueue) {
    for id in ["rev_queued", "rev_lapsed_last"] {
        stands(queue, id).await;
    }
    let last = [RevisionId::parse("rev_lapsed_last").unwrap()];
    queue.expire(at(30)).await.unwrap();
    let read = queue.prebuilds(&mine(), &last, at(30)).await.unwrap();
    let failed = Prebuild::Failed(STOPPED_RESPONDING.to_owned());
    assert_eq!(read, BTreeMap::from([(last[0].clone(), failed)]), "its last attempt was failed");
    assert!(queue.prebuilds(&mine(), &[], at(30)).await.unwrap().is_empty());
    assert!(queue.prebuilds(&[], &last, at(30)).await.unwrap().is_empty());
}

/// A rebuild and a one-off command of the same revision are nobody's prebuild, and wait for none.
pub async fn hands_out_rebuilds_and_runs_whatever_becomes_of_the_prebuild(queue: &impl JobQueue) {
    both_queued(queue).await;
    queue.enqueue(rebuild_job("job_rebuild", "f1", 1)).await.unwrap();
    queue.enqueue(run_job("run_1", "true", 3)).await.unwrap();
    assert_eq!(given(queue, "s3", &["job_ahead"], 0).await, is("job_ahead"));
    for id in ["job_rebuild", "run_1"] {
        let claimed = queue.claim(&server("s2"), &mine(), at(1), LEASE, &any).await.unwrap();
        assert_eq!(claimed.map(|job| job.id.to_string()), is(id), "the deploy's job, older, is passed by");
    }
}

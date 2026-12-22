//! The `BackgroundJobStore` contract: `weft_testkit::background_job_store_contract!((store, guard))`, or
//! `(async make(), run)`.

use std::time::Duration;

use weft_domain::{
    BackgroundJob, BackgroundJobId, DELIVERY_LEASE, DeliveryState, JobRequest, LastAnswer, Outcome,
    ProjectId, ServerId, TeamId, Timestamp, backoff,
};
use weft_ports::{BackgroundJobError, BackgroundJobStore};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(1_800_000_000_000 + seconds * 1_000)
}

/// A job `id` of `project`, queued at `queued` to be delivered `delay` seconds later, at most `attempts` times.
pub fn job(id: &str, of: &str, queued: u64, delay: u64, attempts: u32) -> BackgroundJob {
    let request = JobRequest::new(
        &format!("/api/{id}?n=1"),
        format!("{{\"job\":\"{id}\"}}"),
        Some(Duration::from_secs(delay)),
        Some(attempts),
    )
    .unwrap();
    let id = BackgroundJobId::parse(id).unwrap();
    BackgroundJob::new(id, TeamId::parse("team_a").unwrap(), project(of), request, at(queued))
}

fn ids(jobs: &[BackgroundJob]) -> Vec<&str> {
    jobs.iter().map(|job| job.id.as_str()).collect()
}

pub async fn keeps_everything_a_job_asks_for(store: &impl BackgroundJobStore) {
    let queued = job("bgj_1", "prj_shop", 0, 30, 4);
    assert_eq!(store.enqueue(queued.clone(), 10).await.unwrap(), queued);
    assert_eq!(store.list(&project("prj_shop"), 10).await.unwrap(), [queued]);
}

pub async fn hands_out_only_what_is_due_earliest_first_and_each_job_once(store: &impl BackgroundJobStore) {
    for queued in [job("bgj_late", "prj_shop", 0, 20, 3), job("bgj_soon", "prj_shop", 0, 10, 3)] {
        store.enqueue(queued, 10).await.unwrap();
    }
    let shop = [project("prj_shop")];
    assert!(store.claim(&shop, &server("srv_1"), at(9), 10).await.unwrap().is_empty(), "nothing is due");
    assert_eq!(store.next_due(&shop).await.unwrap(), Some(at(10)));
    let first = store.claim(&shop, &server("srv_1"), at(25), 1).await.unwrap();
    assert_eq!(ids(&first), ["bgj_soon"], "the earliest due, and no more than asked");
    let rest = store.claim(&shop, &server("srv_2"), at(25), 10).await.unwrap();
    assert_eq!(ids(&rest), ["bgj_late"]);
    assert!(store.claim(&shop, &server("srv_2"), at(26), 10).await.unwrap().is_empty(), "each job once");
    let held = &rest[0].delivery;
    assert_eq!(
        (held.attempts, &held.state),
        (1, &DeliveryState::Delivering { server: server("srv_2"), until: at(25).plus(DELIVERY_LEASE) })
    );
}

pub async fn hands_out_only_the_projects_asked_for(store: &impl BackgroundJobStore) {
    store.enqueue(job("bgj_shop", "prj_shop", 0, 0, 3), 10).await.unwrap();
    store.enqueue(job("bgj_blog", "prj_blog", 0, 0, 3), 10).await.unwrap();
    let claimed = store.claim(&[project("prj_blog")], &server("srv_1"), at(1), 10).await.unwrap();
    assert_eq!(ids(&claimed), ["bgj_blog"]);
    assert_eq!(store.next_due(&[project("prj_shop")]).await.unwrap(), Some(at(0)));
    assert!(store.claim(&[], &server("srv_1"), at(1), 10).await.unwrap().is_empty());
}

pub async fn refuses_a_report_from_anyone_but_the_delivery_it_holds(store: &impl BackgroundJobStore) {
    store.enqueue(job("bgj_1", "prj_shop", 0, 0, 3), 10).await.unwrap();
    let id = BackgroundJobId::parse("bgj_1").unwrap();
    store.claim(&[project("prj_shop")], &server("srv_1"), at(1), 10).await.unwrap();
    let wrong = store.report(&id, &server("srv_2"), 1, Outcome::Answered(200), at(2)).await;
    assert_eq!(wrong, Err(BackgroundJobError::NotHeld), "another server");
    let stale = store.report(&id, &server("srv_1"), 2, Outcome::Answered(200), at(2)).await;
    assert_eq!(stale, Err(BackgroundJobError::NotHeld), "another attempt");
    let unknown = BackgroundJobId::parse("bgj_none").unwrap();
    let missing = store.report(&unknown, &server("srv_1"), 1, Outcome::Answered(200), at(2)).await;
    assert_eq!(missing, Err(BackgroundJobError::Unknown(unknown)));
}

pub async fn settles_a_job_by_its_holders_report(store: &impl BackgroundJobStore) {
    store.enqueue(job("bgj_1", "prj_shop", 0, 0, 3), 10).await.unwrap();
    let shop = [project("prj_shop")];
    let id = BackgroundJobId::parse("bgj_1").unwrap();
    store.claim(&shop, &server("srv_1"), at(1), 10).await.unwrap();
    let failed = store.report(&id, &server("srv_1"), 1, Outcome::Answered(503), at(2)).await.unwrap();
    assert_eq!(failed.delivery.state, DeliveryState::Waiting { due: at(2).plus(backoff(1)) });
    assert_eq!(
        failed.delivery.last,
        Some(LastAnswer { at: at(2), attempt: 1, outcome: Outcome::Answered(503) })
    );
    let due = at(2).plus(backoff(1));
    assert_eq!(store.next_due(&shop).await.unwrap(), Some(due));
    store.claim(&shop, &server("srv_1"), due, 10).await.unwrap();
    let done = store.report(&id, &server("srv_1"), 2, Outcome::Answered(201), due).await.unwrap();
    assert_eq!(done.delivery.state, DeliveryState::Done { at: due });
    assert_eq!(store.list(&shop[0], 10).await.unwrap(), [done]);
    assert_eq!(store.next_due(&shop).await.unwrap(), None, "nothing more will come due");
}

/// A delivery nobody reported on lapses when its lease ends, and is handed out again once its backoff has
/// passed; the first server's report is then dropped.
pub async fn hands_out_again_a_delivery_whose_lease_ran_out(store: &impl BackgroundJobStore) {
    store.enqueue(job("bgj_1", "prj_shop", 0, 0, 2), 10).await.unwrap();
    let shop = [project("prj_shop")];
    store.claim(&shop, &server("srv_1"), at(0), 10).await.unwrap();
    let ended = at(0).plus(DELIVERY_LEASE);
    assert_eq!(store.next_due(&shop).await.unwrap(), Some(ended), "when the lease would lapse");
    assert!(store.claim(&shop, &server("srv_2"), ended, 10).await.unwrap().is_empty(), "its backoff first");
    let due = ended.plus(backoff(1));
    let again = store.claim(&shop, &server("srv_2"), due, 10).await.unwrap();
    assert_eq!(again.iter().map(|job| job.delivery.attempts).collect::<Vec<_>>(), [2]);
    let id = BackgroundJobId::parse("bgj_1").unwrap();
    let late = store.report(&id, &server("srv_1"), 1, Outcome::Answered(200), due).await;
    assert_eq!(late, Err(BackgroundJobError::NotHeld));
    // The last attempt lapsing too makes it dead, with why.
    let gone = due.plus(DELIVERY_LEASE);
    assert!(store.claim(&shop, &server("srv_2"), gone, 10).await.unwrap().is_empty());
    let listed = store.list(&shop[0], 10).await.unwrap();
    assert_eq!(listed.iter().map(|job| job.delivery.state.word()).collect::<Vec<_>>(), ["dead"]);
}

pub async fn refuses_a_job_past_the_most_a_project_may_have_waiting(store: &impl BackgroundJobStore) {
    store.enqueue(job("bgj_1", "prj_shop", 0, 0, 3), 2).await.unwrap();
    store.enqueue(job("bgj_2", "prj_shop", 0, 0, 3), 2).await.unwrap();
    assert_eq!(store.enqueue(job("bgj_3", "prj_shop", 0, 0, 3), 2).await, Err(BackgroundJobError::Full(2)));
    store.enqueue(job("bgj_4", "prj_blog", 0, 0, 3), 2).await.unwrap();
    // A job done no longer counts.
    let shop = [project("prj_shop")];
    let claimed = store.claim(&shop, &server("srv_1"), at(1), 1).await.unwrap();
    let held = claimed.first().map(|job| job.id.clone()).unwrap();
    store.report(&held, &server("srv_1"), 1, Outcome::Answered(200), at(2)).await.unwrap();
    store.enqueue(job("bgj_5", "prj_shop", 3, 0, 3), 2).await.unwrap();
}

pub async fn lists_a_projects_newest_jobs_first(store: &impl BackgroundJobStore) {
    for (n, id) in ["bgj_a", "bgj_b", "bgj_c"].into_iter().enumerate() {
        store.enqueue(job(id, "prj_shop", u64::try_from(n).unwrap(), 0, 3), 10).await.unwrap();
    }
    store.enqueue(job("bgj_other", "prj_blog", 9, 0, 3), 10).await.unwrap();
    assert_eq!(ids(&store.list(&project("prj_shop"), 2).await.unwrap()), ["bgj_c", "bgj_b"]);
    assert!(store.list(&project("prj_none"), 2).await.unwrap().is_empty());
}

pub async fn drops_done_and_dead_jobs_once_kept_long_enough(store: &impl BackgroundJobStore) {
    let shop = [project("prj_shop")];
    store.enqueue(job("bgj_done", "prj_shop", 0, 0, 1), 10).await.unwrap();
    store.enqueue(job("bgj_dead", "prj_shop", 0, 0, 1), 10).await.unwrap();
    store.enqueue(job("bgj_waiting", "prj_shop", 0, 2_000_000, 1), 10).await.unwrap();
    store.claim(&shop, &server("srv_1"), at(1), 10).await.unwrap();
    for (id, status) in [("bgj_done", 200), ("bgj_dead", 500)] {
        let id = BackgroundJobId::parse(id).unwrap();
        store.report(&id, &server("srv_1"), 1, Outcome::Answered(status), at(2)).await.unwrap();
    }
    let week = Duration::from_secs(7 * 86_400);
    assert_eq!(store.prune(at(1).plus(week)).await.unwrap(), 0, "kept a whole week");
    assert_eq!(store.prune(at(2).plus(week)).await.unwrap(), 1);
    assert_eq!(ids(&store.list(&shop[0], 10).await.unwrap()), ["bgj_waiting", "bgj_dead"]);
    assert_eq!(store.prune(at(2).plus(Duration::from_secs(30 * 86_400))).await.unwrap(), 1);
    assert_eq!(ids(&store.list(&shop[0], 10).await.unwrap()), ["bgj_waiting"]);
}

pub async fn takes_text_whatever_a_program_put_in_it(store: &impl BackgroundJobStore) {
    store.enqueue(job("bgj_1", "prj_shop", 0, 0, 3), 10).await.unwrap();
    store.claim(&[project("prj_shop")], &server("srv_1"), at(1), 1).await.unwrap();
    let id = BackgroundJobId::parse("bgj_1").unwrap();
    let said = Outcome::Unanswered(crate::HOSTILE.to_owned());
    store.report(&id, &server("srv_1"), 1, said, at(2)).await.unwrap();
    let kept = store.list(&project("prj_shop"), 1).await.unwrap().remove(0).delivery.last;
    let outcome = Outcome::Unanswered(crate::HOSTILE_KEPT.to_owned());
    assert_eq!(kept, Some(LastAnswer { at: at(2), attempt: 1, outcome }));
}

#[macro_export]
macro_rules! background_job_store_contract {
    (async $make:expr, $run:path) => {
        mod background_job_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(background_jobs; async $make, $run;
                keeps_everything_a_job_asks_for, hands_out_only_what_is_due_earliest_first_and_each_job_once,
                takes_text_whatever_a_program_put_in_it, hands_out_only_the_projects_asked_for,
                refuses_a_report_from_anyone_but_the_delivery_it_holds, settles_a_job_by_its_holders_report,
                hands_out_again_a_delivery_whose_lease_ran_out,
                refuses_a_job_past_the_most_a_project_may_have_waiting, lists_a_projects_newest_jobs_first,
                drops_done_and_dead_jobs_once_kept_long_enough);
        }
    };
    ($make:expr) => {
        mod background_job_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(background_jobs; sync $make;
                keeps_everything_a_job_asks_for, hands_out_only_what_is_due_earliest_first_and_each_job_once,
                takes_text_whatever_a_program_put_in_it, hands_out_only_the_projects_asked_for,
                refuses_a_report_from_anyone_but_the_delivery_it_holds, settles_a_job_by_its_holders_report,
                hands_out_again_a_delivery_whose_lease_ran_out,
                refuses_a_job_past_the_most_a_project_may_have_waiting, lists_a_projects_newest_jobs_first,
                drops_done_and_dead_jobs_once_kept_long_enough);
        }
    };
}

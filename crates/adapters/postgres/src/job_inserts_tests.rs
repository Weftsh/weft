use std::time::Duration;

use weft_domain::{Job, MOST_WAITING_JOBS, ProjectId, ServerId, Timestamp};
use weft_ports::{JobQueue, JobQueueError};
use weft_testkit::job_queue::build_job;

use crate::tests::{fresh, run};

#[test]
fn passes_over_a_job_it_cannot_read_and_hands_out_the_next() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.enqueue(build_job("job_1", "rev_1", 1)).await.unwrap();
        stores.enqueue(build_job("job_2", "rev_2", 2)).await.unwrap();
        sqlx::query("UPDATE jobs SET repo = '' WHERE id = 'job_1'").execute(&stores.pool).await.unwrap();
        let (server, now) = (ServerId::parse("s1").unwrap(), Timestamp::from_millis(5));
        let projects = [ProjectId::parse("prj_1").unwrap()];
        let any = |_: &Job| true;
        let taken =
            stores.claim(&server, &projects, now, Duration::from_secs(30), &any).await.unwrap().unwrap();
        assert_eq!(taken.id.as_str(), "job_2");
    });
}

/// Every team's builds that ended are read in one look, and so is whatever a claim ends on its way: one that cannot be
/// read holds up neither.
#[test]
fn says_which_builds_ended_though_one_of_them_cannot_be_read() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in [1, 2] {
            let mut job = build_job(&format!("job_{n}"), &format!("rev_{n}"), n);
            job.lease.max_attempts = 1;
            stores.enqueue(job).await.unwrap();
        }
        let (server, now) = (ServerId::parse("s1").unwrap(), Timestamp::from_millis(5));
        let projects = [ProjectId::parse("prj_1").unwrap()];
        for _ in 0..2 {
            let hold = Duration::from_secs(30);
            stores.claim(&server, &projects, now, hold, &|_: &Job| true).await.unwrap().unwrap();
        }
        assert_eq!(stores.expire(Timestamp::from_millis(60_000)).await.unwrap().len(), 2);
        sqlx::query("UPDATE jobs SET repo = '' WHERE id = 'job_1'").execute(&stores.pool).await.unwrap();
        let ended = stores.untold(Timestamp::from_millis(600_000)).await.unwrap();
        assert_eq!(ended.iter().map(|job| job.id.as_str()).collect::<Vec<_>>(), ["job_2"]);
    });
}

/// Were the count and the insert two steps, some of those asking at once would each find the last place free.
#[test]
fn gives_the_last_place_in_a_projects_queue_to_one_of_those_who_ask_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 1..MOST_WAITING_JOBS {
            stores.enqueue(build_job(&format!("job_{n}"), &format!("rev_{n}"), 1)).await.unwrap();
        }
        let asked: Vec<_> = (0..8)
            .map(|n| {
                let stores = stores.clone();
                tokio::spawn(async move {
                    stores.enqueue(build_job(&format!("late_{n}"), &format!("rev_late_{n}"), 2)).await
                })
            })
            .collect();
        let mut queued = 0;
        for one in asked {
            match one.await.unwrap() {
                Ok(_) => queued += 1,
                Err(error) => assert_eq!(error, JobQueueError::Full(MOST_WAITING_JOBS)),
            }
        }
        assert_eq!(queued, 1);
    });
}

//! A deploy's own job and its prebuild, asked for by two servers in the same moment: real concurrency, which the fake
//! cannot show (`specs/tla/BuildServers.tla`: `NeverBoth`, `PrebuildsOnlyWhileWaiting`).

use std::time::Duration;

use weft_domain::{Job, JobId, ServerId, Timestamp};
use weft_ports::JobQueue;
use weft_testkit::job_queue::{build_job, mine, prebuild_of};

use crate::PgStores;
use crate::tests::{fresh, run};

const LEASE: Duration = Duration::from_secs(30);

/// Far longer than a claim takes, also on a busy machine, and as long as a lease: one that has no answer by then waits
/// for the other for good.
const FOR_EVER: Duration = Duration::from_secs(30);

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

/// The deploy of `rev_<n>` and its prebuild, both queued.
async fn both_queued(stores: &PgStores, n: u64) -> (JobId, JobId) {
    let deploy = stores.enqueue(build_job(&format!("job_{n}"), &format!("rev_{n}"), n)).await.unwrap();
    let ahead = stores.enqueue(prebuild_of(&format!("ahead_{n}"), &deploy)).await.unwrap();
    (deploy.id, ahead.id)
}

/// `server` asks for the job `id` alone, on a thread of the runtime's own choosing.
fn asks(stores: &PgStores, server: &str, id: &JobId) -> tokio::task::JoinHandle<Option<Job>> {
    let (stores, server, id) = (stores.clone(), ServerId::parse(server).unwrap(), id.clone());
    tokio::spawn(
        async move { stores.claim(&server, &mine(), at(0), LEASE, &|job| job.id == id).await.unwrap() },
    )
}

async fn answered(asked: tokio::task::JoinHandle<Option<Job>>) -> Option<Job> {
    tokio::time::timeout(FOR_EVER, asked).await.expect("a claim waits for no other for ever").unwrap()
}

/// Waits until a statement on this test's own database waits for a row another transaction holds.
async fn until_one_waits(stores: &PgStores) {
    let waits = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() \
                 AND wait_event_type = 'Lock')";
    let waited = async {
        while !sqlx::query_scalar::<_, bool>(waits).fetch_one(&stores.pool).await.unwrap() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(FOR_EVER, waited).await.expect("one is kept waiting");
}

#[test]
fn of_two_servers_asking_for_a_deploy_and_its_prebuild_at_once_exactly_one_is_given_its_job() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 0..100 {
            let (deploy, ahead) = both_queued(&stores, n).await;
            // Each asks first half of the time.
            let (one, other) = if n % 2 == 0 {
                (asks(&stores, "srv_app", &deploy), asks(&stores, "srv_build", &ahead))
            } else {
                (asks(&stores, "srv_build", &ahead), asks(&stores, "srv_app", &deploy))
            };
            let given = [answered(one).await, answered(other).await];
            let ids: Vec<&str> = given.iter().flatten().map(|job| job.id.as_str()).collect();
            assert_eq!(ids.len(), 1, "round {n}: {ids:?}");
        }
    });
}

/// A claim that waited for the deploy's row sees a prebuild that was queued and taken while it waited.
#[test]
fn a_claim_kept_waiting_sees_the_prebuild_taken_meanwhile() {
    run(async {
        let (stores, ()) = fresh().await;
        let (deploy, ahead) = both_queued(&stores, 1).await;
        sqlx::query("DELETE FROM jobs WHERE id = $1")
            .bind(ahead.as_str())
            .execute(&stores.pool)
            .await
            .unwrap();
        // The build server's claim, as far as it goes before it commits.
        let mut taking = stores.pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM jobs WHERE id = $1 FOR UPDATE")
            .bind(deploy.as_str())
            .execute(&mut *taking)
            .await
            .unwrap();
        let asked = asks(&stores, "srv_app", &deploy);
        until_one_waits(&stores).await;
        let deploy = stores.get(&deploy).await.unwrap().unwrap();
        stores.enqueue(prebuild_of("ahead_again", &deploy)).await.unwrap();
        sqlx::query("UPDATE jobs SET state = 'leased', holder = 'srv_build', lease_until = $1, attempts = 1 WHERE id = $2")
            .bind(i64::try_from(at(30).as_millis()).unwrap())
            .bind("ahead_again")
            .execute(&mut *taking)
            .await
            .unwrap();
        taking.commit().await.unwrap();
        assert_eq!(answered(asked).await, None, "srv_build holds its prebuild");
    });
}

/// Deleting a project takes its jobs' rows in the order a claim does, so neither waits for what the other holds.
#[test]
fn a_projects_deletion_takes_the_deploys_row_before_its_prebuilds_as_a_claim_does() {
    run(async {
        let (stores, ()) = fresh().await;
        let (deploy, ahead) = both_queued(&stores, 1).await;
        // The deploy's row now lies after its prebuild's, where a statement that says no order comes to it last.
        for reason in ["moved", "and moved again"] {
            sqlx::query("UPDATE jobs SET reason = $1 WHERE id = $2")
                .bind(reason)
                .bind(deploy.as_str())
                .execute(&stores.pool)
                .await
                .unwrap();
        }
        let mut claiming = stores.pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM jobs WHERE id = $1 FOR UPDATE")
            .bind(deploy.as_str())
            .execute(&mut *claiming)
            .await
            .unwrap();
        let deleting = {
            let stores = stores.clone();
            let jobs = crate::project_deletion::BY_ID
                .iter()
                .find(|sql| sql.starts_with("DELETE FROM jobs "))
                .unwrap();
            tokio::spawn(async move { sqlx::query(*jobs).bind(vec!["prj_1"]).execute(&stores.pool).await })
        };
        until_one_waits(&stores).await;
        let free: Option<String> =
            sqlx::query_scalar("SELECT id FROM jobs WHERE id = $1 FOR UPDATE SKIP LOCKED")
                .bind(ahead.as_str())
                .fetch_optional(&mut *claiming)
                .await
                .unwrap();
        assert_eq!(free.as_deref(), Some(ahead.as_str()), "the deletion holds what the claim takes next");
        claiming.rollback().await.unwrap();
        let deleted =
            tokio::time::timeout(FOR_EVER, deleting).await.expect("then it goes on").unwrap().unwrap();
        assert_eq!(deleted.rows_affected(), 2);
    });
}

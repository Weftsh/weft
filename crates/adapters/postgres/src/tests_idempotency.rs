//! What a `take` leaves alone as it tidies up, held where two requests of one caller meet halfway, and what it does when
//! Postgres refuses it.

use std::time::Duration;

use weft_domain::Timestamp;
use weft_ports::{IdempotencyStore as _, IdempotencyStoreError, Taken};
use weft_testkit::time_that_ran::Limit;

use crate::tests::failover::waiting_on_a_lock;
use crate::tests::metrics::on_each_row;
use crate::tests::{fresh, run};

fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(millis)
}

/// A statement goes by what was there as it began. Here the first saw `theirs` expired, and by the time it tidies up,
/// another request has that key: were it deleted, a third would run the same write again (`AtMostOnce` in
/// `specs/tla/Idempotency.tla`).
#[test]
fn a_take_keeps_an_expired_key_that_another_took_as_it_waited() {
    run(async {
        let (stores, ()) = fresh().await;
        for key in ["mine", "theirs", "nobody's"] {
            stores.take("alice", key, "old", at(10), at(0)).await.unwrap();
        }
        let mut holding = stores.pool.pool().begin().await.unwrap();
        sqlx::query("SELECT 1 FROM idempotency_keys WHERE key = 'mine' FOR UPDATE")
            .execute(&mut *holding)
            .await
            .unwrap();
        let first = tokio::spawn({
            let stores = stores.clone();
            async move { stores.take("alice", "mine", "new", at(100), at(50)).await.unwrap() }
        });
        let waits = async {
            while !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        Limit::of(Duration::from_secs(20))
            .wait_for(waits)
            .await
            .expect("the first take never waited for its key");
        assert_eq!(stores.take("alice", "theirs", "new", at(101), at(50)).await.unwrap(), Taken::Fresh);
        holding.rollback().await.unwrap();
        assert_eq!(first.await.unwrap(), Taken::Fresh);
        assert_eq!(stores.take("alice", "theirs", "new", at(102), at(50)).await.unwrap(), Taken::InFlight);
        let left: Vec<String> = sqlx::query_scalar("SELECT key FROM idempotency_keys ORDER BY key")
            .fetch_all(stores.pool.pool())
            .await
            .unwrap();
        assert_eq!(left, ["mine", "theirs"]);
    });
}

/// What a `take` answers where `refusing` runs before each insert, and how often it was asked for. A sequence counts,
/// which a refused statement does not turn back.
async fn take_where(refusing: &'static str) -> (Result<Taken, IdempotencyStoreError>, i64) {
    let (stores, ()) = fresh().await;
    sqlx::query("CREATE SEQUENCE asked").execute(stores.pool.pool()).await.unwrap();
    on_each_row(&stores, "idempotency_keys", "INSERT", refusing).await;
    let taken = stores.take("alice", "mine", "new", at(100), at(50)).await;
    let asked =
        sqlx::query_scalar("SELECT last_value FROM asked").fetch_one(stores.pool.pool()).await.unwrap();
    (taken, asked)
}

/// Tidying up can meet the sweep in a deadlock, which Postgres ends by refusing one of the two. The refusal is made up
/// here: the moment of a real one is inside Postgres, and no test can hold it there.
#[test]
fn a_take_refused_for_a_deadlock_is_run_once_more() {
    run(async {
        let once = "IF nextval('asked') = 1 THEN RAISE EXCEPTION 'refused' USING ERRCODE = '40P01'; END IF";
        assert_eq!(take_where(once).await, (Ok(Taken::Fresh), 2));
        let always = "PERFORM nextval('asked'); RAISE EXCEPTION 'refused' USING ERRCODE = '40P01'";
        let (taken, asked) = take_where(always).await;
        assert!(matches!(taken, Err(IdempotencyStoreError::Unavailable(_))), "{taken:?}");
        assert_eq!(asked, 2);
    });
}

#[test]
fn a_take_refused_for_anything_else_is_not_run_again() {
    run(async {
        let once = "IF nextval('asked') = 1 THEN RAISE EXCEPTION 'refused' USING ERRCODE = '40001'; END IF";
        let (taken, asked) = take_where(once).await;
        assert!(matches!(taken, Err(IdempotencyStoreError::Unavailable(_))), "{taken:?}");
        assert_eq!(asked, 1);
    });
}

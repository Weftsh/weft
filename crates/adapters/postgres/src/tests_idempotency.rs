//! What a `take` leaves alone as it tidies up, held where two requests of one caller meet halfway.

use std::time::Duration;

use weft_domain::Timestamp;
use weft_ports::{IdempotencyStore as _, Taken};

use crate::tests::failover::waiting_on_a_lock;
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
        tokio::time::timeout(Duration::from_secs(20), async {
            while !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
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

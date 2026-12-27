//! What is asked on one connection, and where that one is once `on_one_connection` ends.

use weft_domain::ProjectId;
use weft_ports::{Recorded, TellsOfUptime as _, UptimeStore as _};
use weft_testkit::uptime_store::answered;

use super::*;
use crate::tests::{empty, run};
use crate::{PgStores, Shares};

/// Stores whose every connection is open, and idle.
async fn all_idle() -> PgStores {
    let shares = Shares::of(Shares::FEWEST).unwrap().all_kept();
    let stores = PgStores::connect_sharing(&empty().await, shares).await.unwrap();
    while idle(&stores) < shares.all() as usize {
        sleep(LOOKS_AGAIN).await;
    }
    stores
}

fn idle(stores: &PgStores) -> usize {
    stores.pool.pool().num_idle()
}

/// Which of Postgres's processes answers: one a connection.
async fn who(stores: &PgStores) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&stores.pool).await.unwrap()
}

#[test]
fn one_thing_after_another_is_asked_on_one_connection_which_is_back_at_the_end() {
    run(async {
        let stores = all_idle().await;
        let all = idle(&stores);
        let shop = ProjectId::parse("prj_shop").unwrap();
        on_one_connection(async {
            let first = who(&stores).await;
            assert_eq!(idle(&stores), all - 1, "between two statements it is nobody else's");
            assert!(stores.claim(&shop, 1).await.unwrap());
            // The first check of a project is kept in a transaction.
            let kept = stores.record(&stores, &shop, &answered(1, 200), None).await.unwrap();
            assert_eq!((kept, idle(&stores)), (Recorded::Kept(None), all - 1));
            assert_eq!(who(&stores).await, first);
        })
        .await;
        assert_eq!(idle(&stores), all);
    });
}

#[test]
fn a_statement_that_fails_keeps_nothing_after_it_from_an_answer_and_no_connection() {
    run(async {
        let stores = all_idle().await;
        let all = idle(&stores);
        on_one_connection(async {
            let failed = sqlx::query("SELECT 1 / 0").execute(&stores.pool).await;
            assert!(failed.unwrap_err().to_string().contains("division by zero"));
            who(&stores).await;
            assert_eq!(idle(&stores), all - 1);
            sqlx::query("SELECT 1 / 0").execute(&stores.pool).await.unwrap_err();
        })
        .await;
        assert_eq!(idle(&stores), all);
    });
}

/// Two statements at once in one of these are not what it is for, and lose nothing.
#[test]
fn two_things_asked_at_once_are_both_answered_and_both_connections_come_back() {
    run(async {
        let stores = all_idle().await;
        let all = idle(&stores);
        let (one, other) = on_one_connection(async { tokio::join!(who(&stores), who(&stores)) }).await;
        assert_ne!(one, other);
        while idle(&stores) < all {
            sleep(LOOKS_AGAIN).await;
        }
    });
}

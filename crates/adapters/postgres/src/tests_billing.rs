//! A team's billing lock on Postgres: held by one holder at a time, asked about from a connection of its own.

use weft_domain::TeamId;
use weft_ports::BillingStore;

use super::{database_url, fresh, on_one_thread};

/// Whether the billing lock of the team `team` is free, asked from another thread on a connection of its own while
/// the caller's thread waits (it takes the lock and lets it go at once if so).
fn free(url: &str, team: &str) -> bool {
    use sqlx::Connection;
    let (url, team) = (url.to_owned(), team.to_owned());
    let ask = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let mut connection = sqlx::PgConnection::connect(&url).await.unwrap();
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('billing:' || $1, 0))")
                .bind(team)
                .fetch_one(&mut connection)
                .await
                .unwrap()
        })
    });
    ask.join().unwrap()
}

#[test]
fn holds_a_teams_billing_lock_until_it_is_given_back_and_no_other_teams() {
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let url = database_url(&stores);
        let team = TeamId::parse("team_a").unwrap();
        let held = stores.lock_billing(&team).await.unwrap();
        assert!(!free(&url, "team_a"), "another holder waits while it is held");
        assert!(free(&url, "team_b"), "each team's lock is its own");
        stores.unlock_billing(held).await;
        assert!(free(&url, "team_a"), "given back");
    });
}

#[test]
fn a_dropped_billing_lock_is_given_back() {
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let url = database_url(&stores);
        let team = TeamId::parse("team_a").unwrap();
        drop(stores.lock_billing(&team).await.unwrap());
        // sqlx sends a dropped transaction's ROLLBACK when the connection is next used or returned; asking again on
        // the pool takes that connection back, which lets the lock go.
        drop(stores.lock_billing(&team).await.unwrap());
        let mut freed = false;
        for _ in 0..50 {
            if free(&url, "team_a") {
                freed = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(freed, "a dropped lock does not keep the team's billing locked");
    });
}

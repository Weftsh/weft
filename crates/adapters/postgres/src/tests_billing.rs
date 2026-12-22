//! A team's billing lock on Postgres: held by one holder at a time, asked about from a connection of its own, and
//! waited for with none of the pool's.

use std::sync::Arc;
use std::time::Duration;

use weft_domain::{TeamBilling, TeamId};
use weft_ports::{BillingStore, BillingStoreError, MOST_WAIT_FOR_BILLING};

use super::{database_url, fresh, on_one_thread, reconnect, run};
use crate::PgStores;
use crate::turns::Turns;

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

/// Another control plane holds the lock, as one that waits for Stripe does, and more of the team's deploys end here than
/// the pool has connections: everyone else is answered as ever.
#[test]
fn so_many_waiting_for_a_teams_lock_keep_no_connection_from_others() {
    run(async {
        let (theirs, ()) = fresh().await;
        let ours = PgStores::connect_with_max_connections(&database_url(&theirs), 3).await.unwrap();
        let team = TeamId::parse("team_a").unwrap();
        let held = theirs.lock_billing(&team).await.unwrap();
        let ends = (0..MOST_WAIT_FOR_BILLING + 4).map(|_| {
            let (ours, team) = (ours.clone(), team.clone());
            tokio::spawn(async move {
                let lock = ours.lock_billing(&team).await?;
                ours.unlock_billing(lock).await;
                Ok(())
            })
        });
        let ends: Vec<_> = ends.collect();
        // Each has asked for its turn.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let another = TeamId::parse("team_b").unwrap();
        let read = tokio::time::timeout(Duration::from_secs(2), ours.billing(&another)).await;
        assert_eq!(read, Ok(Ok(None)), "another team's plan was not read");
        theirs.unlock_billing(held).await;
        let mut told = Vec::new();
        for end in ends {
            told.push(end.await.unwrap());
        }
        // One asks Postgres, the most that may wait for it, and the rest report again.
        let busy = told.iter().filter(|told| **told == Err(BillingStoreError::Busy)).count();
        assert_eq!((busy, told.iter().filter(|told| told.is_ok()).count()), (3, 1 + MOST_WAIT_FOR_BILLING));
    });
}

/// Nobody who asks waits for as long as another control plane may keep the lock, neither the one that asks Postgres for
/// it nor the one that waits behind that one; and neither keeps it from the next.
#[test]
fn a_lock_another_control_plane_keeps_is_waited_for_so_long_and_no_longer() {
    run(async {
        let (theirs, ()) = fresh().await;
        let mut turns = Turns::of_a_pool(PgStores::DEFAULT_MAX_CONNECTIONS);
        turns.within = Duration::from_millis(150);
        let ours = PgStores { billing_turns: Arc::new(turns), ..reconnect(&theirs).await };
        let team = TeamId::parse("team_a").unwrap();
        let held = theirs.lock_billing(&team).await.unwrap();
        let both = tokio::join!(ours.lock_billing(&team), ours.lock_billing(&team));
        assert!(matches!(both, (Err(BillingStoreError::Busy), Err(BillingStoreError::Busy))), "{both:?}");
        theirs.unlock_billing(held).await;
        ours.unlock_billing(ours.lock_billing(&team).await.unwrap()).await;
        theirs.unlock_billing(theirs.lock_billing(&team).await.unwrap()).await;
    });
}

/// What a team does under its lock takes connections of its own: were every one held by a lock, none would ever end.
#[test]
fn the_locks_of_many_teams_leave_connections_for_what_is_done_under_them() {
    run(async {
        let (stores, ()) = fresh().await;
        let ours = PgStores::connect_with_max_connections(&database_url(&stores), 4).await.unwrap();
        let teams = (0..12).map(|n| {
            let ours = ours.clone();
            tokio::spawn(async move {
                let team = TeamId::parse(&format!("team_{n}")).unwrap();
                let lock = ours.lock_billing(&team).await?;
                tokio::time::sleep(Duration::from_millis(10)).await;
                assert_eq!(ours.billing(&team).await?, None);
                ours.save_billing(&lock, &TeamBilling::new(team)).await?;
                ours.unlock_billing(lock).await;
                Ok::<_, BillingStoreError>(())
            })
        });
        let teams: Vec<_> = teams.collect();
        let all = async {
            for team in teams {
                team.await.unwrap().unwrap();
            }
        };
        assert!(tokio::time::timeout(Duration::from_secs(5), all).await.is_ok(), "they wait for one another");
    });
}

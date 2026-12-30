//! A team's billing lock on Postgres: held by one holder at a time, asked about from a connection of its own, and
//! waited for with none of the pool's.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::billing::STRIPE_EVENT_LEASE;
use weft_domain::{TeamBilling, TeamId, Timestamp};
use weft_ports::{BillingStore, BillingStoreError, MOST_WAIT_FOR_BILLING, StripeEventStore};
use weft_testkit::stripe_event_store::updated;
use weft_testkit::time_that_ran::Limit;

use super::{database_url, fresh, on_one_thread, reconnect, run, smallest};
use crate::PgStores;
use crate::locks::NotHad;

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
        let within = Duration::from_secs(60);
        let limit = Limit::of(within);
        loop {
            let last = limit.is_over();
            if free(&url, "team_a") {
                break;
            }
            assert!(
                !last,
                "a dropped lock keeps the team's billing locked: it is still held after {within:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
}

/// Another control plane holds the lock, as one that waits for Stripe does, and more of the team's deploys end here than
/// the pool has connections: everyone else is answered as ever.
#[test]
fn so_many_waiting_for_a_teams_lock_keep_no_connection_from_others() {
    run(async {
        let (theirs, ()) = fresh().await;
        let ours = PgStores::connect_sharing(&database_url(&theirs), smallest()).await.unwrap();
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
        let read = Limit::of(Duration::from_secs(2)).wait_for(ours.billing(&another)).await;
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
        let ours = reconnect(&theirs).await;
        let team = TeamId::parse("team_a").unwrap();
        let held = theirs.lock_billing(&team).await.unwrap();
        let ask = || ours.locks.take_among("billing:team_a", 8, Duration::from_millis(150));
        let both = tokio::join!(ask(), ask());
        assert!(matches!(both, (Err(NotHad::Busy), Err(NotHad::Busy))), "{both:?}");
        theirs.unlock_billing(held).await;
        ours.unlock_billing(ours.lock_billing(&team).await.unwrap()).await;
        theirs.unlock_billing(theirs.lock_billing(&team).await.unwrap()).await;
    });
}

/// Checkouts of as many teams as there are locks wait for Stripe, and another team's finished deploy goes live all the
/// same; but not before its own team's checkout is done.
#[test]
fn a_finished_deploy_waits_for_no_other_teams_checkout() {
    run(async {
        let (stores, ()) = fresh().await;
        let teams: Vec<_> =
            (0..stores.shares.locks()).map(|n| TeamId::parse(&format!("team_{n}")).unwrap()).collect();
        let mut held = Vec::new();
        for team in &teams {
            held.push(stores.lock_billing(team).await.unwrap());
        }
        let soon = Duration::from_secs(3);
        let deploying = TeamId::parse("team_deploying").unwrap();
        let had = Limit::of(soon).wait_for(stores.lock_billing_for_a_deploy(&deploying)).await;
        stores.unlock_billing(had.expect("it waited for a checkout").unwrap()).await;
        // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which it must not be had.
        let own = tokio::time::timeout(
            Duration::from_millis(100),
            stores.lock_billing_for_a_deploy(teams.first().unwrap()),
        );
        assert!(own.await.is_err(), "that team's own checkout is under way");
    });
}

/// What a team does under its lock takes connections of its own: were every one held by a lock, none would ever end.
#[test]
fn the_locks_of_many_teams_leave_connections_for_what_is_done_under_them() {
    run(async {
        let (stores, ()) = fresh().await;
        let ours = PgStores::connect_sharing(&database_url(&stores), smallest()).await.unwrap();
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
        let ended = Limit::of(Duration::from_secs(5)).wait_for(all).await;
        assert!(ended.is_ok(), "they wait for one another");
    });
}

/// Two control planes, each asking many times at once: an event handed to both would be handled twice at one moment.
#[test]
fn events_asked_for_at_once_by_two_control_planes_go_to_one_each() {
    run(async {
        let (ours, ()) = fresh().await;
        let theirs = reconnect(&ours).await;
        let now = Timestamp::from_millis(1_000_000_000);
        for n in 0..20 {
            let event = updated(&format!("evt_{n}"), &format!("sub_{n}"));
            let (here, there) = tokio::join!(ours.keep_event(&event, now), theirs.keep_event(&event, now));
            assert!(here.unwrap() != there.unwrap(), "delivered to both, and kept once");
        }
        let asked: Vec<_> = (0..40)
            .map(|n| {
                let stores = if n % 2 == 0 { ours.clone() } else { theirs.clone() };
                tokio::spawn(async move { stores.take_event(now, STRIPE_EVENT_LEASE).await.unwrap() })
            })
            .collect();
        let mut taken = Vec::new();
        for one in asked {
            taken.extend(one.await.unwrap().map(|taken| taken.event.id));
        }
        let each: BTreeSet<String> = taken.iter().cloned().collect();
        assert_eq!(each.len(), taken.len(), "{taken:?}");
        while let Some(left) = ours.take_event(now, STRIPE_EVENT_LEASE).await.unwrap() {
            taken.push(left.event.id);
        }
        assert_eq!(taken.len(), 20, "and none is left out");
    });
}

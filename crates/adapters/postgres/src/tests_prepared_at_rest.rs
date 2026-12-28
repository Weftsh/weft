//! What an idle connection learns (`crate::prepared_at_rest`). That a deploy then prepares nothing, that this has half
//! of the idle connections at once and for how many trips, and that the program starts it, are held in
//! `bins/control-plane/src/http/database_trips_writes_rested_tests.rs`.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{Connection, PgConnection, Row as _};
use tokio::time::{Instant, sleep, timeout};
use weft_testkit::{heard_on_every_thread, traced_through};

use crate::connections::Connections;
use crate::pool::LOCK;
use crate::prepared::{AHEAD, open};
use crate::prepared_at_rest::{
    AT_REST, Refused, at_once, look_after, options, round, turn, waits_as_before, waits_less,
};
use crate::shares::Shares;
use crate::tests::{empty, run};
use crate::tests_idle_connections::{SOON, open_all, quiet};
use crate::{PgStores, Times};

/// With a round every half a second.
const TIMES: Times = Times {
    gives_up: Duration::from_secs(10),
    lives: Duration::from_secs(30),
    trusted: Duration::from_secs(30),
};

/// The fewest connections, all of them there from the start: the pool then opens none beside those it keeps, which would
/// be without what the others have.
fn shares() -> Shares {
    Shares::of(Shares::FEWEST).unwrap().all_kept()
}

/// Every statement that is prepared on `connection`. Asked as text, which prepares none.
async fn prepared(connection: &mut PgConnection) -> BTreeSet<String> {
    let all =
        sqlx::raw_sql("SELECT statement FROM pg_prepared_statements").fetch_all(connection).await.unwrap();
    all.iter().map(|row| row.get(0)).collect()
}

/// Which of `list` are not in `there`.
fn missing(list: &[(&'static str, &str)], there: &BTreeSet<String>) -> Vec<&'static str> {
    list.iter().filter(|(_, sql)| !there.contains(*sql)).map(|(what, _)| *what).collect()
}

/// Runs `many` statements that no store has.
async fn others(connection: &mut PgConnection, many: usize) {
    for number in 0..many {
        // nosemgrep: sql-built-at-run-time -- a number
        let other = sqlx::AssertSqlSafe(format!("SELECT {number}"));
        sqlx::query(other).execute(&mut *connection).await.unwrap();
    }
}

/// Waits until `many` connections are idle and have every statement, with nobody asking.
async fn all_rested(stores: &PgStores, many: u32) {
    let rested = async {
        loop {
            quiet(stores, many).await;
            let mut idle: Vec<_> = std::iter::from_fn(|| stores.pool.pool().try_acquire()).collect();
            let mut without = 0;
            for connection in &mut idle {
                let there = prepared(connection).await;
                without += missing(&AT_REST, &there).len() + missing(&AHEAD, &there).len();
            }
            if without == 0 && idle.len() >= many as usize {
                return;
            }
            drop(idle);
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(SOON, rested).await.expect("an idle connection stays without a statement");
}

#[test]
fn connections_opened_after_the_first_round_have_the_statements_with_nobody_asking() {
    assert!(Times::default().lives / 60 <= Duration::from_secs(30), "a minute has to be enough");
    run(async {
        let stores = PgStores::connect_timed(&empty().await, Shares::default(), TIMES).await.unwrap();
        let stores = stores.prepares_at_rest();
        all_rested(&stores, stores.shares.kept()).await;
        open_all(&stores).await;
        all_rested(&stores, stores.shares.all()).await;
    });
}

/// Decision 0268: of two or more that are idle one at least is left to a caller, and nine, which a control plane has when
/// all but the one that listens are idle, have a turn each in the time of two.
#[test]
fn half_of_the_idle_connections_are_prepared_at_once() {
    assert_eq!([0, 1, 2, 3, 4, 5, 9, 40].map(at_once), [1, 1, 1, 2, 2, 3, 5, 20]);
}

/// A call may be waiting for it, so what is prepared at rest is not prepared here.
#[test]
fn a_connection_just_opened_has_what_is_prepared_ahead_and_nothing_else() {
    run(async {
        let url = empty().await;
        let _stores = PgStores::connect(&url).await.unwrap();
        let mut connection = PgConnection::connect(&url).await.unwrap();
        open(&mut connection, Duration::from_secs(10)).await.unwrap();
        let there = prepared(&mut connection).await;
        assert!(missing(&AHEAD, &there).is_empty(), "{there:?}");
        let how_long_it_waits_for_a_lock = 1;
        assert_eq!(there.len(), AHEAD.len() + how_long_it_waits_for_a_lock, "{there:?}");
    });
}

#[test]
fn a_connection_that_ran_many_others_has_them_still_or_after_the_next_round() {
    run(async {
        let stores = PgStores::connect_timed(&empty().await, shares(), TIMES).await.unwrap();
        let stores = stores.prepares_at_rest();
        let kept = stores.shares.kept();
        all_rested(&stores, kept).await;
        let mut connection = stores.pool.pool().acquire().await.unwrap();
        others(&mut connection, 90).await;
        let there = prepared(&mut connection).await;
        assert_eq!((missing(&AT_REST, &there), missing(&AHEAD, &there)), (vec![], vec![]), "after 90 others");
        others(&mut connection, stores.keeps).await;
        assert_eq!(
            missing(&AT_REST, &prepared(&mut connection).await).len(),
            AT_REST.len(),
            "after as many as it keeps"
        );
        connection.return_to_pool().await;
        all_rested(&stores, kept).await;
    });
}

/// As when a release beside this one changed a table: of the statements, a plan's alone reads this one.
#[test]
fn a_statement_that_cannot_be_prepared_is_said_once_and_the_others_are_prepared() {
    heard_on_every_thread();
    run(async {
        let url = empty().await;
        let shares = shares();
        let stores = PgStores::connect_sharing(&url, shares).await.unwrap();
        quiet(&stores, shares.kept()).await;
        // One connection is idle, so every round is on it.
        let _held: Vec<_> = (1..shares.kept()).map(|_| stores.pool.pool().try_acquire().unwrap()).collect();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        sqlx::query("ALTER TABLE billing RENAME TO kept_elsewhere").execute(&mut admin).await.unwrap();
        let mut said = BTreeSet::new();
        let rounds = async {
            for _ in 0..3 {
                round(&stores.pool, stores.keeps, &mut said).await;
            }
        };
        let ((), heard) = traced_through(rounds).await;
        let heard: Vec<_> = heard.iter().filter(|event| event.level == "WARN").collect();
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert_eq!(heard[0].fields["what"], "a team's plan");
        assert!(heard[0].fields["error"].contains("billing"), "{heard:?}");
        let without = async || {
            let mut connection = stores.pool.pool().try_acquire().unwrap();
            let there = prepared(&mut connection).await;
            connection.return_to_pool().await;
            missing(&AT_REST, &there)
        };
        assert_eq!(without().await, ["a team's plan"]);

        sqlx::query("ALTER TABLE kept_elsewhere RENAME TO billing").execute(&mut admin).await.unwrap();
        round(&stores.pool, stores.keeps, &mut said).await;
        assert_eq!(without().await, [""; 0], "once the table is there again");
    });
}

/// The most a turn waits is a fifth of a second for one table that is locked, and its ten trips: less than a second.
/// Nothing here is held to that by the clock: a call would wait a minute for the lock, and a turn is far from it.
#[test]
fn a_locked_table_keeps_a_connection_from_callers_for_one_short_wait_a_turn() {
    run(async {
        let url = empty().await;
        let _stores = PgStores::connect(&url).await.unwrap();
        let (to, keeps) = options(&url).unwrap();
        let mut connection = PgConnection::connect_with(&to).await.unwrap();
        let minute = Duration::from_secs(60);
        open(&mut connection, minute).await.unwrap();
        let waits = async |connection: &mut PgConnection| -> String {
            sqlx::raw_sql("SHOW lock_timeout").fetch_one(connection).await.unwrap().get(0)
        };
        waits_less(&mut connection).await.unwrap();
        assert_eq!(waits(&mut connection).await, "200ms");
        waits_as_before(&mut connection).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let mut holds = admin.begin().await.unwrap();
        sqlx::query("LOCK TABLE jobs").execute(&mut *holds).await.unwrap();

        let mut refused = Mutex::new(Refused::default());
        let mut more = true;
        while more {
            let (began, before) = (Instant::now(), refused.get_mut().unwrap().failed.len());
            more = turn(&mut connection, minute, keeps, &refused).await.unwrap();
            assert!(began.elapsed() < minute / 3, "a turn waited as long as a call does");
            let failed = &refused.get_mut().unwrap().failed;
            assert!(failed.len() <= before + 1, "a turn waited more than once: {failed:?}");
            assert_eq!(waits(&mut connection).await, "1min", "its callers wait for a lock as long as ever");
        }
        let of_jobs = [
            "a deploy's build",
            "how much a project has asked for",
            "the build that stands for a deploy",
            "what a claim looks at",
            "the jobs not ended, and those untold",
            "the jobs of some deployments",
            "the jobs that can be handed out",
            "a job that is being handed out",
            "a job",
            "a job that is being changed",
            "a job's lease written",
            "that a job's end was told",
        ];
        assert_eq!(missing(&AT_REST, &prepared(&mut connection).await), of_jobs);

        holds.rollback().await.unwrap();
        refused.get_mut().unwrap().failed.clear();
        while turn(&mut connection, minute, keeps, &refused).await.unwrap() {}
        assert_eq!(missing(&AT_REST, &prepared(&mut connection).await), [""; 0]);
    });
}

#[test]
fn as_many_statements_are_kept_as_the_address_says_and_none_prepared_that_would_not_be() {
    run(async {
        let url = empty().await;
        assert_eq!(options(&url).unwrap().1, 100 + AT_REST.len());
        for (keeps, prepares) in [(0, 0), (AHEAD.len() + AT_REST.len() - 1, 0), (100, AT_REST.len() - 1)] {
            let url = format!("{url}?sslmode=disable&statement-cache-capacity={keeps}");
            let shares = shares();
            let stores = PgStores::connect_timed(&url, shares, TIMES).await.unwrap();
            quiet(&stores, shares.kept()).await;
            if prepares == 0 {
                let ends = look_after(stores.pool.clone(), stores.keeps, TIMES.lives / 60);
                timeout(SOON, ends).await.expect("it goes on with nothing to prepare");
            } else {
                round(&stores.pool, stores.keeps, &mut BTreeSet::new()).await;
            }
            quiet(&stores, shares.kept()).await;
            let mut connection = stores.pool.pool().try_acquire().unwrap();
            let mut there = prepared(&mut connection).await;
            // The connection that migrated took a lock in the same words: it has this one either way.
            there.remove(LOCK);
            assert_eq!(AT_REST.len() - missing(&AT_REST, &there).len(), prepares, "with {keeps}");
            others(&mut connection, 120).await;
            assert_eq!(connection.cached_statements_size(), keeps);
        }
    });
}

/// On the smallest cache that has room for the statements, other calls push them out as fast as they are prepared. Here
/// they do between any two passes, as the one connection is given back.
#[test]
fn a_round_ends_while_callers_push_out_what_it_prepares_and_the_next_one_goes_on() {
    run(async {
        let url = empty().await;
        let _stores = PgStores::connect(&url).await.unwrap();
        let fewest = AHEAD.len() + AT_REST.len() + 1;
        let (to, keeps) = options(&format!("{url}?statement-cache-capacity={fewest}")).unwrap();
        let passes = Arc::new(AtomicUsize::new(0));
        let busy = Arc::new(AtomicBool::new(true));
        let (counted, callers) = (passes.clone(), busy.clone());
        let pool = PgPoolOptions::new().max_connections(1).after_release(move |connection, _| {
            // A round without a bound ends too, once the callers do, and is then found to have made too many.
            let pass = counted.fetch_add(1, Ordering::SeqCst) + 1;
            let pushes_out = callers.load(Ordering::SeqCst) && pass <= 2 * AT_REST.len();
            Box::pin(async move {
                if pushes_out {
                    others(connection, fewest).await;
                }
                Ok(true)
            })
        });
        let pool = Connections::new(pool.connect_with(to).await.unwrap(), Duration::from_secs(10));
        while pool.idle() == 0 {
            sleep(Duration::from_millis(5)).await;
        }

        passes.store(0, Ordering::SeqCst);
        round(&pool, keeps, &mut BTreeSet::new()).await;
        assert_eq!(passes.load(Ordering::SeqCst), AT_REST.len(), "passes of one round");

        busy.store(false, Ordering::SeqCst);
        round(&pool, keeps, &mut BTreeSet::new()).await;
        let mut connection = pool.pool().try_acquire().unwrap();
        assert_eq!(missing(&AT_REST, &prepared(&mut connection).await), [""; 0], "once the callers are gone");
    });
}

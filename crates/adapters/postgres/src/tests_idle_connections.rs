//! When a connection is asked whether it is still there, and how many stay open while nobody asks (decision 0244): on
//! databases whose connections are cut, or that restart. `tests_silent_connections` has those that stop answering.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sqlx::pool::PoolConnection;
use sqlx::{Error, PgPool, Postgres};
use tokio::time::{Instant, sleep};
use weft_testkit::time_that_ran::Limit;

use crate::shares::Shares;
use crate::tests::{empty, run};
use crate::{PgStores, Times};

/// Longer than anything here takes on a busy machine.
pub(crate) const SOON: Duration = Duration::from_secs(20);

/// Whether what began at `asked` took less than `most`, a time the code is held to.
pub(crate) fn in_time(asked: Instant, most: Duration) -> bool {
    // ast-grep-ignore: test-limit-counts-a-halt -- the code's own times go by the real clock.
    asked.elapsed() < most
}

/// Somebody else's connection to the server that the database at `url` is on, and that database's name.
pub(crate) async fn beside(url: &str) -> (PgPool, String) {
    let name = url.rsplit_once('/').unwrap().1.to_owned();
    (PgPool::connect(&std::env::var("WEFT_TEST_DATABASE_URL").unwrap()).await.unwrap(), name)
}

/// The server's processes for the connections to `name`.
pub(crate) async fn processes(admin: &PgPool, name: &str) -> BTreeSet<i32> {
    let pids = sqlx::query_scalar("SELECT pid FROM pg_stat_activity WHERE datname = $1").bind(name);
    pids.fetch_all(admin).await.unwrap().into_iter().collect()
}

/// Cuts every connection to `name`, and returns once the server has none of them. A new one may be there by then.
async fn cut(admin: &PgPool, name: &str) {
    let cuts = "SELECT pid, pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1";
    let ended: Vec<(i32, bool)> = sqlx::query_as(cuts).bind(name).fetch_all(admin).await.unwrap();
    let ended = ended.into_iter().map(|(pid, _)| pid).collect();
    let gone = async {
        while !processes(admin, name).await.is_disjoint(&ended) {
            sleep(Duration::from_millis(5)).await;
        }
    };
    Limit::of(SOON).wait_for(gone).await.expect("a connection was not cut");
}

async fn accepts(admin: &PgPool, name: &str, yes: bool) {
    let statement = format!("ALTER DATABASE {name} ALLOW_CONNECTIONS {yes}");
    // nosemgrep: sql-built-at-run-time -- a yes or no, and the name `empty` made up for the database
    sqlx::query(sqlx::AssertSqlSafe(statement)).execute(admin).await.unwrap();
}

pub(crate) async fn read(stores: &PgStores) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar("SELECT 1").fetch_one(&stores.pool).await
}

/// Waits until no connection is in use and `many` are open, or more: a call that finds none idle opens another.
pub(crate) async fn quiet(stores: &PgStores, many: u32) {
    quiet_beside(stores, 0, many).await;
}

/// The same, beside `used` that stay in use.
pub(crate) async fn quiet_beside(stores: &PgStores, used: u32, many: u32) {
    let settled = async {
        while stores.pool.size() < many
            || stores.pool.pool().num_idle() + used as usize != stores.pool.size() as usize
        {
            sleep(Duration::from_millis(5)).await;
        }
    };
    let settled = Limit::of(SOON).wait_for(settled).await;
    settled.unwrap_or_else(|_| panic!("{} open, {} idle", stores.pool.size(), stores.pool.pool().num_idle()));
}

/// Waits, no longer than a call does for a place, until no more than `many` have one: a silent connection's place is
/// free again. One that is still opening has a place too, so how long that takes is no part of this wait. `many` is
/// never what the pool keeps: sqlx looks at how many there are and then counts another, so two that refill it at once
/// open more, and those stay.
pub(crate) async fn freed(stores: &PgStores, many: u32, gives_up: Duration) {
    let freed = async {
        while stores.pool.size() > many {
            sleep(Duration::from_millis(5)).await;
        }
    };
    let freed = Limit::of(gives_up).wait_for(freed).await;
    freed.unwrap_or_else(|_| panic!("a place is not free: {} are taken, not {many}", stores.pool.size()));
}

/// Holds every connection there may be at the same time. One that was not opened in the time a call has is asked for
/// again: how long that takes is the machine's to say, and a place that is kept from others is never had.
pub(crate) async fn hold_all(stores: &PgStores) -> Vec<PoolConnection<Postgres>> {
    let mut held = Vec::new();
    let holds = async {
        while held.len() < stores.shares.all() as usize {
            match stores.pool.pool().acquire().await {
                Ok(connection) => held.push(connection),
                Err(Error::PoolTimedOut) => {}
                Err(error) => panic!("{error}"),
            }
        }
    };
    let holds = Limit::of(SOON).wait_for(holds).await;
    assert!(holds.is_ok(), "{} of {} can be had", held.len(), stores.shares.all());
    held
}

/// Opens every connection there may be, and gives them all back.
pub(crate) async fn open_all(stores: &PgStores) {
    drop(hold_all(stores).await);
    quiet(stores, stores.shares.all()).await;
}

#[test]
fn a_connection_cut_while_it_sat_idle_is_replaced_and_its_caller_answered() {
    run(async {
        let times = Times { trusted: Duration::from_millis(200), ..Times::default() };
        let url = empty().await;
        let stores = PgStores::connect_timed(&url, Shares::default(), times).await.unwrap();
        open_all(&stores).await;
        let (admin, name) = beside(&url).await;
        cut(&admin, &name).await;
        sleep(times.trusted * 2).await;
        for _ in 0..stores.shares.all() {
            assert_eq!(read(&stores).await.unwrap(), 1);
        }
    });
}

/// sqlx's own pass over idle connections takes each and puts it back unasked, and `idle_for` starts again. One is made
/// as often as a connection's life is long: at one second here, between the last use and the read.
#[test]
fn a_maintenance_pass_does_not_make_a_connection_nobody_used_trusted_again() {
    run(async {
        let times =
            Times { lives: Duration::from_secs(1), trusted: Duration::from_millis(500), ..Times::default() };
        let url = empty().await;
        let stores = PgStores::connect_timed(&url, Shares::default(), times).await.unwrap();
        assert_eq!(read(&stores).await.unwrap(), 1);
        // One still being opened would come after the cut.
        quiet(&stores, stores.shares.kept()).await;
        let (admin, name) = beside(&url).await;
        cut(&admin, &name).await;
        sleep(Duration::from_millis(1100)).await;
        for _ in 0..stores.shares.all() {
            assert_eq!(read(&stores).await.unwrap(), 1);
        }
        let options = stores.pool.pool().options();
        assert_eq!((options.get_max_lifetime(), options.get_idle_timeout()), (None, None), "a pass is made");
    });
}

/// The restart is played on this test's database alone, since others use the server: its connections are cut and new
/// ones refused for a moment. Nothing sat idle for long, so what is dead is found by who uses it, once each.
#[test]
fn after_a_restart_each_connection_fails_one_call_at_most() {
    run(async {
        let url = empty().await;
        let stores = PgStores::connect(&url).await.unwrap();
        let all = stores.shares.all() as usize;
        let (admin, name) = beside(&url).await;
        open_all(&stores).await;

        // Under calls that never stop.
        let back = Arc::new(AtomicBool::new(false));
        let callers: Vec<_> = (0..all * 2)
            .map(|_| {
                let (stores, back) = (stores.clone(), Arc::clone(&back));
                tokio::spawn(async move {
                    let (mut answered, mut failed) = (0, 0);
                    while answered < 20 {
                        let since = back.load(Ordering::Relaxed);
                        match read(&stores).await {
                            Ok(_) if since => answered += 1,
                            Err(_) if since => failed += 1,
                            _ => {}
                        }
                        sleep(Duration::from_millis(1)).await;
                    }
                    failed
                })
            })
            .collect();
        sleep(Duration::from_millis(100)).await;
        accepts(&admin, &name, false).await;
        cut(&admin, &name).await;
        sleep(Duration::from_millis(200)).await;
        accepts(&admin, &name, true).await;
        back.store(true, Ordering::Relaxed);
        let mut failures = 0;
        for caller in callers {
            failures +=
                Limit::of(SOON).wait_for(caller).await.expect("a caller was never answered again").unwrap();
        }
        assert!(failures <= all, "{failures} calls failed once the database was back");

        // And with nobody calling while it was down: every connection is dead, and none is handed out twice.
        open_all(&stores).await;
        cut(&admin, &name).await;
        let mut failures = 0;
        for _ in 0..all * 3 {
            failures += usize::from(read(&stores).await.is_err());
        }
        assert!((1..=all).contains(&failures), "{failures} calls failed for {all} dead connections");
        assert_eq!(read(&stores).await.unwrap(), 1);
    });
}

#[test]
fn a_quiet_pool_keeps_its_number_open_after_start_and_after_the_old_ones_are_closed() {
    run(async {
        for most in [Shares::FEWEST, 10, 30] {
            let times = Times { lives: Duration::from_millis(500), ..Times::default() };
            let url = empty().await;
            let shares = Shares::of(most).unwrap();
            let stores = PgStores::connect_timed(&url, shares, times).await.unwrap();
            let (admin, name) = beside(&url).await;
            // The reads below come one at a time and need no more than two: the rest are there because they are kept.
            // They are looked at while all are held: on a busy machine the first is too old by the time the last is open,
            // and is closed as it is given back.
            let mut held = Vec::new();
            for _ in 0..shares.all() {
                held.push(stores.pool.pool().acquire().await.unwrap());
            }
            let first = processes(&admin, &name).await;
            // Or more: one the migrations grew too old for may still be on its way out.
            assert!(first.len() >= shares.all() as usize, "{} seen of {}", first.len(), shares.all());
            drop(held);
            sleep(times.lives).await;
            let replaced = async {
                while !processes(&admin, &name).await.is_disjoint(&first) {
                    read(&stores).await.unwrap();
                }
            };
            Limit::of(SOON).wait_for(replaced).await.expect("an old connection was kept");
            quiet(&stores, shares.kept()).await;
        }
        let stores = PgStores::connect(&empty().await).await.unwrap();
        quiet(&stores, Shares::default().kept()).await;
    });
}

/// Without what looks after the idle ones, so nothing but the statement gives them back.
#[test]
fn a_statement_by_itself_closes_an_old_connection_as_it_gives_it_back() {
    run(async {
        let times = Times { lives: Duration::from_millis(500), ..Times::default() };
        let url = empty().await;
        let stores = PgStores::connect_timed(&url, Shares::default(), times).await.unwrap();
        quiet(&stores, stores.shares.kept()).await;
        let (admin, name) = beside(&url).await;
        let PgStores { pool, _keeps: looks_after, .. } = stores;
        drop(looks_after);
        let old = processes(&admin, &name).await;
        // One of them may still be on its way into the pool, and old only later.
        let closed = async {
            while !processes(&admin, &name).await.is_disjoint(&old) {
                sqlx::query("SELECT 1").execute(&pool).await.unwrap();
            }
        };
        Limit::of(SOON).wait_for(closed).await.expect("an old connection was kept");
    });
}

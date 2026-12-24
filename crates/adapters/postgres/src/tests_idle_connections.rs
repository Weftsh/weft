//! When a connection is asked whether it is still there, and how many stay open while nobody asks (decision 0244): on
//! databases whose connections are cut, that restart, or that stop answering without a word.

use std::collections::BTreeSet;
use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sqlx::PgPool;
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use crate::shares::Shares;
use crate::tests::{empty, run};
use crate::{PgStores, Times};

/// Longer than anything here takes on a busy machine.
const SOON: Duration = Duration::from_secs(20);

/// Somebody else's connection to the server that the database at `url` is on, and that database's name.
async fn beside(url: &str) -> (PgPool, String) {
    let name = url.rsplit_once('/').unwrap().1.to_owned();
    (PgPool::connect(&std::env::var("WEFT_TEST_DATABASE_URL").unwrap()).await.unwrap(), name)
}

/// The server's processes for the connections to `name`.
async fn processes(admin: &PgPool, name: &str) -> BTreeSet<i32> {
    let pids = sqlx::query_scalar("SELECT pid FROM pg_stat_activity WHERE datname = $1").bind(name);
    pids.fetch_all(admin).await.unwrap().into_iter().collect()
}

/// Cuts every connection to `name`, and returns once the server has none.
async fn cut(admin: &PgPool, name: &str) {
    let ended = sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1");
    ended.bind(name).execute(admin).await.unwrap();
    let gone = async {
        while !processes(admin, name).await.is_empty() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(SOON, gone).await.expect("a connection was not cut");
}

async fn accepts(admin: &PgPool, name: &str, yes: bool) {
    let statement = format!("ALTER DATABASE {name} ALLOW_CONNECTIONS {yes}");
    // nosemgrep: sql-built-at-run-time -- a yes or no, and the name `empty` made up for the database
    sqlx::query(sqlx::AssertSqlSafe(statement)).execute(admin).await.unwrap();
}

async fn read(stores: &PgStores) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar("SELECT 1").fetch_one(&stores.pool).await
}

/// Waits until no connection is in use and `many` are open, or more: a call that finds none idle opens another.
async fn quiet(stores: &PgStores, many: u32) {
    let settled = async {
        while stores.pool.size() < many || stores.pool.num_idle() != stores.pool.size() as usize {
            sleep(Duration::from_millis(5)).await;
        }
    };
    let settled = timeout(SOON, settled).await;
    settled.unwrap_or_else(|_| panic!("{} open, {} idle", stores.pool.size(), stores.pool.num_idle()));
}

/// Opens every connection there may be, and gives them all back.
async fn open_all(stores: &PgStores) {
    let mut held = Vec::new();
    for _ in 0..stores.shares.all() {
        held.push(stores.pool.acquire().await.unwrap());
    }
    drop(held);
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
        let (admin, name) = beside(&url).await;
        cut(&admin, &name).await;
        sleep(Duration::from_millis(1100)).await;
        for _ in 0..stores.shares.all() {
            assert_eq!(read(&stores).await.unwrap(), 1);
        }
        let options = stores.pool.options();
        assert_eq!((options.get_max_lifetime(), options.get_idle_timeout()), (None, None), "a pass is made");
    });
}

/// A connection that a network between forgot: what is sent on it is never answered, nor refused.
#[test]
fn a_connection_that_stopped_answering_is_replaced_while_its_caller_still_waits() {
    run(async {
        let url = empty().await;
        let (base, name) = url.rsplit_once('/').unwrap();
        let (user, server) = base.rsplit_once('@').unwrap();
        let server = server.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let through = format!("{user}@{}/{name}", listener.local_addr().unwrap());
        let (silence, silent) = watch::channel(());
        tokio::spawn(async move {
            while let Ok((mut theirs, _)) = listener.accept().await {
                let mut postgres = TcpStream::connect(&server).await.unwrap();
                let mut silent = silent.clone();
                silent.mark_unchanged();
                tokio::spawn(async move {
                    tokio::select! {
                        _ = copy_bidirectional(&mut theirs, &mut postgres) => return,
                        _ = silent.changed() => {}
                    }
                    // Both ends stay open, and nothing passes.
                    pending::<()>().await;
                    drop((theirs, postgres));
                });
            }
        });
        let times = Times {
            gives_up: Duration::from_secs(4),
            trusted: Duration::from_millis(100),
            ..Times::default()
        };
        let stores = PgStores::connect_timed(&through, Shares::default(), times).await.unwrap();
        quiet(&stores, stores.shares.kept()).await;
        silence.send(()).unwrap();
        sleep(times.trusted * 2).await;
        assert_eq!(read(&stores).await.unwrap(), 1);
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
        let (back, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let callers: Vec<_> = (0..all * 2)
            .map(|_| {
                let (stores, back, done) = (stores.clone(), Arc::clone(&back), Arc::clone(&done));
                tokio::spawn(async move {
                    let (mut answered, mut failed) = (0, 0);
                    while !done.load(Ordering::Relaxed) {
                        let since = back.load(Ordering::Relaxed);
                        match read(&stores).await {
                            Ok(_) if since => answered += 1,
                            Err(_) if since => failed += 1,
                            _ => {}
                        }
                        sleep(Duration::from_millis(1)).await;
                    }
                    (answered, failed)
                })
            })
            .collect();
        sleep(Duration::from_millis(100)).await;
        accepts(&admin, &name, false).await;
        cut(&admin, &name).await;
        sleep(Duration::from_millis(200)).await;
        accepts(&admin, &name, true).await;
        back.store(true, Ordering::Relaxed);
        sleep(Duration::from_millis(500)).await;
        done.store(true, Ordering::Relaxed);
        let mut failures = 0;
        for caller in callers {
            let (answered, failed) = caller.await.unwrap();
            assert!(answered > 0, "a caller was never answered again");
            failures += failed;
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
            open_all(&stores).await;
            let first = processes(&admin, &name).await;
            sleep(times.lives).await;
            let replaced = async {
                while !processes(&admin, &name).await.is_disjoint(&first) {
                    read(&stores).await.unwrap();
                }
            };
            timeout(SOON, replaced).await.expect("an old connection was kept");
            quiet(&stores, shares.kept()).await;
        }
        let stores = PgStores::connect(&empty().await).await.unwrap();
        quiet(&stores, Shares::default().kept()).await;
    });
}

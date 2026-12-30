//! Every connection the control plane opens, on a database that allows no more than it was told it may open: a role held
//! to that number, as a small database, or the pooler in front of one, holds it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::time::{Instant, sleep};
use weft_domain::TeamId;
use weft_ports::{BillingStore, ChangeFeed, EdgeStore};
use weft_testkit::time_that_ran::Limit;

use crate::shares::Shares;
use crate::tests::{empty, run};
use crate::tests_idle_connections::quiet;
use crate::{PgStores, Times, Trouble};

/// Longer than any answer here takes on a busy machine, and shorter than a call waits for a connection.
const SOON: Duration = Duration::from_secs(5);

/// An empty database of a role's own that may open `most` connections: its address, as that role.
pub(crate) async fn allowing(most: u32) -> String {
    let url = empty().await;
    let (base, name) = url.rsplit_once('/').unwrap();
    let admin = sqlx::PgPool::connect(&url).await.unwrap();
    for statement in [
        format!("CREATE ROLE {name} LOGIN PASSWORD 'made-up' CONNECTION LIMIT {most}"),
        format!("ALTER DATABASE {name} OWNER TO {name}"),
        format!("ALTER SCHEMA public OWNER TO {name}"),
    ] {
        // nosemgrep: sql-built-at-run-time -- a number, and the name `empty` made up for the database
        sqlx::query(sqlx::AssertSqlSafe(statement)).execute(&admin).await.unwrap();
    }
    admin.close().await;
    let host = base.rsplit_once('@').unwrap().1;
    format!("postgres://{name}:made-up@{host}/{name}")
}

fn team(n: usize) -> TeamId {
    TeamId::parse(&format!("team_{n}")).unwrap()
}

#[test]
fn ten_connections_are_opened_at_most_unless_told_otherwise() {
    run(async {
        let url = empty().await;
        let stores = PgStores::connect(&url).await.unwrap();
        assert_eq!(stores.pool.pool().options().get_max_connections(), 10);
        let stores = PgStores::connect_sharing(&url, Shares::of(6).unwrap()).await.unwrap();
        assert_eq!(stores.pool.pool().options().get_max_connections(), 6);
    });
}

/// As many calls at once as there are connections, each a few milliseconds long.
async fn all_at_once(stores: &PgStores) -> Vec<sqlx::Error> {
    let calls = (0..stores.shares.all()).map(|_| {
        let pool = stores.pool.clone();
        tokio::spawn(async move { sqlx::query("SELECT pg_sleep(0.02)").execute(&pool).await })
    });
    let calls: Vec<_> = calls.collect();
    let mut failed = Vec::new();
    for call in calls {
        failed.extend(call.await.unwrap().err());
    }
    failed
}

/// The stores' calls had opened every connection the database allows, so a team's lock had none: the look at its edge,
/// its checkout and its finished deploy failed for the first half hour, and only the log said so.
#[test]
fn a_lock_is_had_once_the_stores_have_opened_every_connection_there_is() {
    run(async {
        for most in [Shares::FEWEST, 6, 10] {
            let stores =
                PgStores::connect_sharing(&allowing(most).await, Shares::of(most).unwrap()).await.unwrap();
            let _listening = stores.change_feed().listen(Arc::new(|_| {})).await.unwrap();
            assert!(all_at_once(&stores).await.is_empty());
            let edge =
                Limit::of(SOON).wait_for(stores.lock_edge(&team(0))).await.expect("no connection").unwrap();
            let checkout = Limit::of(SOON)
                .wait_for(stores.lock_billing(&team(1)))
                .await
                .expect("no connection")
                .unwrap();
            let deploy = Limit::of(SOON)
                .wait_for(stores.lock_billing_for_a_deploy(&team(2)))
                .await
                .expect("no connection");
            // With every lock held that may be, what their holders ask is answered.
            let answered =
                Limit::of(SOON).wait_for(all_at_once(&stores)).await.expect("the stores wait for the locks");
            assert!(answered.is_empty(), "{answered:?}");
            stores.unlock_edge(edge).await;
            stores.unlock_billing(checkout).await;
            stores.unlock_billing(deploy.unwrap()).await;
        }
    });
}

/// What production did 30 minutes after each start, with 30 minutes made two seconds: the stores' connections grew old
/// and were closed, the locks' pool took their places at the database and kept them, and from then on calls waited ten
/// seconds for a connection and were refused.
/// They wait as long here: a busy machine takes over half a second to open ten anew, and with the fault a call waits in
/// vain however long.
#[test]
fn calls_are_answered_still_once_the_first_connections_are_too_old() {
    run(async {
        let most = 10;
        let times = Times { lives: Duration::from_secs(2), ..Times::default() };
        let shares = Shares::of(most).unwrap();
        let stores = PgStores::connect_timed(&allowing(most).await, shares, times).await.unwrap();
        let _listening = stores.change_feed().listen(Arc::new(|_| {})).await.unwrap();
        assert!(all_at_once(&stores).await.is_empty());
        let done = Arc::new(AtomicBool::new(false));
        // The looks at three teams' edges, one for each cloud, again and again.
        let looks: Vec<_> = (0..3)
            .map(|n| {
                let (stores, done) = (stores.clone(), Arc::clone(&done));
                tokio::spawn(async move {
                    let mut failed = Vec::new();
                    while !done.load(Ordering::Relaxed) {
                        match stores.lock_edge(&team(n)).await {
                            Ok(held) => {
                                sleep(Duration::from_millis(100)).await;
                                stores.unlock_edge(held).await;
                            }
                            Err(error) => failed.push(error.to_string()),
                        }
                        sleep(Duration::from_millis(100)).await;
                    }
                    failed
                })
            })
            .collect();
        let started = Instant::now();
        let mut refused = Vec::new();
        // ast-grep-ignore: test-limit-counts-a-halt -- how long it goes on, past the 2 s they live.
        while started.elapsed() < Duration::from_secs(5) {
            let failed = all_at_once(&stores).await;
            refused.extend(failed.iter().map(|error| (started.elapsed().as_millis(), error.to_string())));
            sleep(Duration::from_millis(50)).await;
        }
        done.store(true, Ordering::Relaxed);
        assert!(refused.is_empty(), "{} calls refused, the first {:?}", refused.len(), refused.first());
        for look in looks {
            assert_eq!(look.await.unwrap(), Vec::<String>::new(), "a look at an edge had no lock");
        }
    });
}

/// Each kind of failure, made to happen, is told from the others by what the stores say of it.
#[test]
fn a_failure_is_known_for_the_kind_it_is() {
    run(async {
        let times =
            Times { gives_up: Duration::from_secs(1), lives: Duration::from_secs(60), ..Times::default() };
        let url = allowing(6).await;
        let six = PgStores::connect_timed(&url, Shares::of(6).unwrap(), times).await.unwrap();
        let mut held = Vec::new();
        for _ in 0..6 {
            held.push(six.pool.pool().acquire().await.unwrap());
        }
        let refused = |stores: &PgStores, error: &dyn std::fmt::Display| stores.trouble(&error.to_string());
        let error = six.billing(&team(0)).await.unwrap_err();
        assert_eq!(refused(&six, &error), Trouble::NoConnectionFree, "{error}");
        // Another connection than the database allows, asked for by who does not try again.
        let error = <sqlx::PgConnection as sqlx::Connection>::connect(&url).await.unwrap_err();
        assert_eq!(refused(&six, &error), Trouble::ConnectionRefused, "{error}");

        // Told that it may open ten where its database allows six.
        let ten = PgStores::connect_timed(&allowing(6).await, Shares::default(), times).await.unwrap();
        // One still being given back from being opened is not free, and a seventh is refused.
        quiet(&ten, ten.shares.kept()).await;
        for _ in 0..6 {
            held.push(ten.pool.pool().acquire().await.unwrap());
        }
        let error = ten.billing(&team(0)).await.unwrap_err();
        assert_eq!(refused(&ten, &error), Trouble::NoConnectionGiven, "{error}");

        // Asked on a connection whose caller waits as long as it takes, so that only Postgres can end the wait. The
        // stores' own calls end by themselves soon after Postgres gives up, and would read as a lost connection where
        // its answer is later than that.
        let url = empty().await;
        let spare = PgStores::connect(&url).await.unwrap();
        let mut holds = spare.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE billing").execute(&mut *holds).await.unwrap();
        let mut waits = <sqlx::PgConnection as sqlx::Connection>::connect(&url).await.unwrap();
        sqlx::query("SET lock_timeout = '250ms'").execute(&mut waits).await.unwrap();
        let error = sqlx::query("SELECT team FROM billing").execute(&mut waits).await.unwrap_err();
        // In the words the stores keep of it.
        let error = crate::billing::unavailable(error);
        assert_eq!(refused(&spare, &error), Trouble::LockNotHad, "{error}");
        holds.rollback().await.unwrap();

        let error = sqlx::query("SELECT nothing").execute(&spare.pool).await.unwrap_err();
        assert_eq!(refused(&spare, &error), Trouble::Other, "{error}");
    });
}

//! What a connection has seen before anyone is handed it (`crate::prepared`). That each call then makes no more trips on
//! a new connection than on an old one is counted in `bins/control-plane/src/http/database_trips_tests.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sqlx::{Connection, PgConnection};
use tokio::time::{Instant, sleep};
use weft_domain::{TeamId, Timestamp};
use weft_ports::AccountStore;
use weft_testkit::time_that_ran::Limit;
use weft_testkit::traced_through;

use crate::connections::Connections;
use crate::prepared::{AHEAD, open};
use crate::shares::Shares;
use crate::tests::{empty, run};
use crate::tests_connections::allowing;
use crate::tests_idle_connections::{SOON, beside, in_time, processes, quiet, read};
use crate::{PgStores, Times, migrate};

const NOW: Timestamp = Timestamp::from_millis(1);

/// The statements prepared on `connection` that are prepared ahead: the name each has there, by its text.
async fn ahead(connection: &mut PgConnection) -> BTreeMap<String, String> {
    let all: Vec<(String, String)> = sqlx::query_as("SELECT statement, name FROM pg_prepared_statements")
        .fetch_all(connection)
        .await
        .unwrap();
    all.into_iter().filter(|(text, _)| AHEAD.iter().any(|(_, sql)| sql == text)).collect()
}

/// Asserts that whoever is handed a connection of `stores` finds every statement on it, on all there may be at once.
async fn all_prepared(stores: &PgStores, when: &str) {
    let mut held = Vec::new();
    for _ in 0..stores.shares.all() {
        let mut connection = stores.pool.pool().acquire().await.unwrap();
        assert_eq!(ahead(&mut connection).await.len(), AHEAD.len(), "{when}, connection {}", held.len());
        held.push(connection);
    }
}

#[test]
fn every_connection_has_the_statements_once_the_schema_was_made_or_brought_up_to_date() {
    run(async {
        let stores = PgStores::connect(&empty().await).await.unwrap();
        all_prepared(&stores, "on an empty database").await;

        let url = empty().await;
        let before = Connections::to(&url).await;
        migrate::migrate_first(&before, migrate::COUNT - 1).await;
        let stores = PgStores::connect(&url).await.unwrap();
        all_prepared(&stores, "a migration behind").await;
    });
}

/// As beside others on the same database, or an instance that is on its way out. Those that waited for the schema had
/// every connection there was, and the one that was to make it had none. Which of them came first was chance.
#[test]
fn a_control_plane_starts_where_the_database_allows_fewer_connections_than_it_keeps() {
    run(async {
        for most in 2..=Shares::default().kept() {
            for start in 0..5 {
                let stores = PgStores::connect(&allowing(most).await).await;
                let stores = stores.unwrap_or_else(|error| panic!("start {start} with {most}: {error}"));
                assert_eq!(read(&stores).await.unwrap(), 1);
            }
        }
    });
}

/// A connection keeps the 100 statements used last, and the stores have many more.
#[test]
fn a_connection_that_ran_many_other_statements_has_these_still() {
    run(async {
        let stores = PgStores::connect(&empty().await).await.unwrap();
        for at_once in [150, 1] {
            let mut ran = 0;
            while ran < 150 * stores.shares.kept() {
                let mut connection = stores.pool.pool().acquire().await.unwrap();
                for _ in 0..at_once {
                    ran += 1;
                    // nosemgrep: sql-built-at-run-time -- a number
                    let other = sqlx::AssertSqlSafe(format!("SELECT {ran} + {at_once}"));
                    sqlx::query(other).execute(&mut *connection).await.unwrap();
                }
            }
            all_prepared(&stores, &format!("after others, {at_once} at once")).await;
        }
    });
}

/// The same where each is asked by itself, through what gives its connection back after one (`Connections`).
#[test]
fn a_connection_that_ran_many_statements_by_themselves_has_these_still() {
    run(async {
        let stores = PgStores::connect(&empty().await).await.unwrap();
        // One connection is left, so every statement below is on it.
        let mut held = Vec::new();
        for _ in 1..stores.shares.all() {
            held.push(stores.pool.pool().acquire().await.unwrap());
        }
        for number in 0..150 {
            // nosemgrep: sql-built-at-run-time -- a number
            let other = sqlx::AssertSqlSafe(format!("SELECT {number}"));
            sqlx::query(other).execute(&stores.pool).await.unwrap();
        }
        let mut connection = stores.pool.pool().acquire().await.unwrap();
        assert_eq!(ahead(&mut connection).await.len(), AHEAD.len());
    });
}

/// With nobody asking, so no caller is there to wait for the new ones.
#[test]
fn connections_that_grow_old_in_a_quiet_pool_are_replaced_by_prepared_ones_before_a_call() {
    run(async {
        let url = empty().await;
        // The fewest there can be: one that is kept beside the one that would listen.
        let shares = Shares::of(Shares::FEWEST).unwrap();
        let times = Times { lives: Duration::from_secs(2), ..Times::default() };
        let stores = PgStores::connect_timed(&url, shares, times).await.unwrap();
        quiet(&stores, shares.kept()).await;
        let (admin, name) = beside(&url).await;
        let first = processes(&admin, &name).await;
        let replaced = async {
            while !processes(&admin, &name).await.is_disjoint(&first) {
                sleep(Duration::from_millis(20)).await;
            }
        };
        Limit::of(SOON)
            .wait_for(replaced)
            .await
            .expect("an old connection waits for a caller to be replaced");

        quiet(&stores, shares.kept()).await;
        let mut connection = stores.pool.pool().try_acquire().expect("a caller would wait for a connection");
        assert_eq!(ahead(&mut connection).await.len(), AHEAD.len());
    });
}

/// A caller runs what was prepared, and prepares nothing: the text and the types of what it gives are the same.
#[test]
fn the_calls_run_what_was_prepared() {
    run(async {
        let stores = PgStores::connect(&empty().await).await.unwrap();
        // One connection is left, so every call below is on it.
        let mut held = Vec::new();
        for _ in 1..stores.shares.all() {
            held.push(stores.pool.pool().acquire().await.unwrap());
        }
        let prepared = async || {
            let mut connection = stores.pool.pool().acquire().await.unwrap();
            let all: Vec<String> = sqlx::query_scalar("SELECT name FROM pg_prepared_statements")
                .fetch_all(&mut *connection)
                .await
                .unwrap();
            all.into_iter().collect::<BTreeSet<_>>()
        };
        prepared().await;
        let before = prepared().await;
        let team = TeamId::parse("team_shop").unwrap();
        let name = weft_domain::ProjectSlug::parse("shop").unwrap();
        assert!(stores.session_with_teams("nobody").await.unwrap().is_none());
        stores.server_list(&team, NOW, NOW).await.unwrap();
        stores.made_in_clouds(&team).await.unwrap();
        stores.project_list(&team, NOW).await.unwrap();
        stores.project_deployments(&team, &name, NOW, NOW).await.unwrap();
        assert_eq!(prepared().await, before);
    });
}

/// As when a release beside this one changed a table: of the statements, `projects.list`'s alone reads this one.
#[test]
fn a_statement_that_cannot_be_prepared_is_said_and_the_rest_is_used() {
    run(async {
        let url = empty().await;
        let old = PgStores::connect(&url).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let away = "ALTER TABLE storage_connections RENAME TO kept_elsewhere";
        sqlx::query(away).execute(&mut admin).await.unwrap();

        let mut connection = PgConnection::connect(&url).await.unwrap();
        let (opened, said) = traced_through(open(&mut connection, Duration::from_secs(10))).await;
        opened.unwrap();
        assert_eq!(ahead(&mut connection).await.len(), AHEAD.len() - 1);
        let said: Vec<_> = said.iter().filter(|event| event.level == "WARN").collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].fields["what"], "projects.list and projects.get");
        assert!(said[0].fields["error"].contains("storage_connections"), "{said:?}");

        // Its call is refused as it is on a connection from before, and the others are answered.
        let new = PgStores::connect(&url).await.unwrap();
        let team = TeamId::parse("team_shop").unwrap();
        let refused =
            async |stores: &PgStores| stores.project_list(&team, NOW).await.unwrap_err().to_string();
        assert_eq!(refused(&new).await, refused(&old).await);
        new.server_list(&team, NOW, NOW).await.unwrap();
        assert_eq!(read(&new).await.unwrap(), 1);

        // Once the table is there again, so is the answer, on the connections that went without the statement.
        let back = "ALTER TABLE kept_elsewhere RENAME TO storage_connections";
        sqlx::query(back).execute(&mut admin).await.unwrap();
        new.project_list(&team, NOW).await.unwrap();
    });
}

/// With these tables locked, opening another takes two seconds and a half.
#[test]
fn a_call_that_finds_none_idle_takes_one_given_back_before_one_that_is_still_opened() {
    run(async {
        let url = empty().await;
        let stores = PgStores::connect(&url).await.unwrap();
        quiet(&stores, stores.shares.kept()).await;
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let mut holds = admin.begin().await.unwrap();
        sqlx::query("LOCK TABLE sessions, projects, team_cloud_accounts").execute(&mut *holds).await.unwrap();
        let mut held: Vec<_> = std::iter::from_fn(|| stores.pool.pool().try_acquire()).collect();
        let asked = Instant::now();
        let call = tokio::spawn({
            let stores = stores.clone();
            async move { read(&stores).await }
        });
        sleep(Duration::from_millis(100)).await;
        assert!(!call.is_finished(), "it found a connection");
        held.pop();
        assert_eq!(call.await.unwrap().unwrap(), 1);
        assert!(in_time(asked, Duration::from_secs(2)), "it waited {:?}", asked.elapsed());
        // The one it left is there for the next.
        let many = stores.shares.kept() + 1;
        let opened = async {
            while stores.pool.size() < many || stores.pool.pool().num_idle() < 2 {
                sleep(Duration::from_millis(5)).await;
            }
        };
        Limit::of(SOON).wait_for(opened).await.expect("the one that was opened is gone");
    });
}

/// Someone who asks for another table does not wait for the lock.
#[test]
fn a_locked_table_holds_no_new_connection_up() {
    run(async {
        let url = empty().await;
        let _stores = PgStores::connect(&url).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let mut holds = admin.begin().await.unwrap();
        sqlx::query("LOCK TABLE storage_connections").execute(&mut *holds).await.unwrap();
        let mut connection = PgConnection::connect(&url).await.unwrap();
        open(&mut connection, Duration::from_secs(20)).await.unwrap();
        assert_eq!(ahead(&mut connection).await.len(), AHEAD.len() - 1);
        let limit: String = sqlx::query_scalar("SHOW lock_timeout").fetch_one(&mut connection).await.unwrap();
        assert_eq!(limit, "20s", "what its callers wait for a lock is as ever");
    });
}

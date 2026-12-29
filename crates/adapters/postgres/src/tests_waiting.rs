//! Which statements wait for a lock, for the tests that put two callers beside each other.

use sqlx::{Connection, PgConnection};
use tokio::task::JoinHandle;

use crate::PgStores;
use crate::prepared::prepare;
use crate::server_list::LIST;
use crate::tests::{database_url, fresh, run};

/// How many callers wait for a lock that another transaction holds, in the database of `stores`.
///
/// Not a connection that prepares a statement nobody asked for yet, as each does while it is opened and at rest
/// (`crate::prepared`, `crate::prepared_at_rest`). Preparing waits for nothing but a whole table, and there it is the
/// first statement of its transaction, so both began at once. A caller that is to be counted as it waits for a table a
/// test has locked is therefore in a transaction it began before; one that waits for a row, or for a lock of Weft's own,
/// always counts.
pub(crate) async fn waiting(stores: &PgStores) -> i64 {
    let callers = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                   AND wait_event_type = 'Lock' AND NOT (wait_event = 'relation' AND xact_start = query_start)";
    sqlx::query_scalar(callers).fetch_one(&stores.pool).await.unwrap()
}

/// Until `many` callers wait for a lock that another transaction holds, or `ends` is over without waiting.
pub(crate) async fn until_waiting<T>(stores: &PgStores, many: i64, ends: &JoinHandle<T>) {
    while !ends.is_finished() && waiting(stores).await < many {
        tokio::task::yield_now().await;
    }
}

/// Until the process `pid` waits for a lock, whatever for.
async fn until_it_waits(stores: &PgStores, pid: i32) {
    let waits = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE pid = $1 AND wait_event_type = 'Lock')";
    while !sqlx::query_scalar::<_, bool>(waits).bind(pid).fetch_one(&stores.pool).await.unwrap() {
        tokio::task::yield_now().await;
    }
}

async fn process(connection: &mut PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(connection).await.unwrap()
}

/// The pool opens connections whenever it likes, and each prepares statements before anyone has it (`crate::prepared`).
/// Until 29 December 2026 one of those was taken for the caller a test waited for, which then had not begun. Here it
/// waits for as long as the table is locked, and not for half a second.
#[test]
fn a_connection_that_is_being_opened_is_no_caller_that_waits() {
    run(async {
        let (stores, ()) = fresh().await;
        let url = database_url(&stores);
        let mut holds = stores.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE servers IN ACCESS EXCLUSIVE MODE").execute(&mut *holds).await.unwrap();

        let mut opened = PgConnection::connect(&url).await.unwrap();
        let pid = process(&mut opened).await;
        let opening = tokio::spawn(async move { prepare(&mut opened, LIST, &[]).await.unwrap().is_none() });
        until_it_waits(&stores, pid).await;
        assert_eq!(waiting(&stores).await, 0, "it was taken for a caller");

        // A caller that waits for the same table, in a transaction.
        let mut calls = PgConnection::connect(&url).await.unwrap();
        let pid = process(&mut calls).await;
        let calling = tokio::spawn(async move {
            let mut tx = calls.begin().await.unwrap();
            sqlx::query("SELECT 1 FROM servers").execute(&mut *tx).await.unwrap();
        });
        until_it_waits(&stores, pid).await;
        assert_eq!(waiting(&stores).await, 1, "the caller, and not the connection");

        holds.commit().await.unwrap();
        calling.await.unwrap();
        assert!(opening.await.unwrap(), "it prepared the statement");
    });
}

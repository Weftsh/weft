//! What a connection has seen before anyone is handed it (decision 0268). The first time a connection sees a statement,
//! preparing it is one more trip to the database, and the pool hands its connections out in turn: with few visitors,
//! many a call would meet one that has not seen its statements. So those of the calls a visitor waits for most are
//! prepared as it is opened, and one that grew old is replaced while nobody waits.

use std::time::Duration;

use sqlx::error::DatabaseError;
use sqlx::postgres::PgTypeInfo;
use sqlx::{Connection, Error, Executor, PgConnection, PgPool, SqlStr};
use tokio::task::JoinSet;

use crate::connections::answered;
use crate::prepared_at_rest::has_room;
use crate::{
    accounts, activity, deployments_live, idempotency, project_deployments, project_list, server_list,
};

/// What is prepared, by what a person would look for in the log. Each is the constant its call runs. A call that is to
/// make no more trips on a new connection than on an old one has all its statements here, and is in `FRESH` in
/// `bins/control-plane/src/http/database_trips_tests.rs`, or in `FRESH_WRITES` in `database_trips_writes_fresh_tests.rs`
/// beside it: each finds one that is missing.
pub(crate) const AHEAD: [(&str, &str); 9] = [
    ("the sign-in check", accounts::SIGN_IN_CHECK),
    ("servers.list", server_list::LIST),
    ("servers.list, those made in clouds", server_list::MADE),
    ("projects.list and projects.get", project_list::LIST),
    ("deployments.list", project_deployments::PAGE),
    ("a promote and a rollback, whose reads are the two above", deployments_live::MOVE_ALIAS),
    ("the activity log's entry of a call that writes", activity::LOG),
    ("a write's idempotency key taken", idempotency::TAKE),
    ("a write's answer kept under its key", idempotency::ANSWER),
];

const LOCK_TIMEOUT: &str = "SELECT set_config('lock_timeout', $1, false)";

tokio::task_local! {
    /// Set while the connection that migrates is opened.
    pub(crate) static MIGRATES: ();
}

/// Whether the connection being opened is the one that migrates.
pub(crate) fn migrates() -> bool {
    MIGRATES.try_with(|()| ()).is_ok()
}

/// Readies a new connection, within `gives_up`. A statement that cannot be prepared, as when another release changed its
/// table, is said in the log and left to its own call: the others are prepared, and the connection is used.
pub(crate) async fn open(connection: &mut PgConnection, gives_up: Duration) -> Result<(), Error> {
    let opens = async {
        // Whoever waits for this connection may ask for another table than one that is locked just now.
        // Set once connected, not as it connects: poolers in front of a database refuse start-up settings.
        sqlx::query(LOCK_TIMEOUT).bind("500").execute(&mut *connection).await?;
        for (what, sql) in AHEAD {
            if let Some(error) = prepare(connection, sql, &[]).await? {
                tracing::warn!(what, %error, "a new connection is used without a statement it could not prepare");
            }
        }
        // The last of all: by the second time, the test that counts trips knows that the connection is open.
        let limit = gives_up.as_millis().to_string();
        sqlx::query(LOCK_TIMEOUT).bind(limit).execute(&mut *connection).await.map(|_| ())
    };
    answered(gives_up, opens).await
}

/// Prepares what is no longer, as a connection is given back that has as many as it `keeps`, those used last: the stores
/// have many more. `AT_REST` waits until nobody uses the connection (`prepared_at_rest`). No trip where all are there,
/// and they count as just used. With fewer it forgot none, and one that could not be prepared is not asked for each time:
/// if its table is locked, that would wait. One that fails here is said by its own call.
pub(crate) async fn again(connection: &mut PgConnection, keeps: usize) -> Result<(), Error> {
    if !has_room(keeps) || connection.cached_statements_size() < keeps {
        return Ok(());
    }
    for (_, sql) in AHEAD {
        prepare(connection, sql, &[]).await?;
    }
    Ok(())
}

/// Why Postgres would not prepare `sql`, whose first values are of `types`, if it would not. An error where the
/// connection is lost.
pub(crate) async fn prepare(
    connection: &mut PgConnection,
    sql: &'static str,
    types: &[PgTypeInfo],
) -> Result<Option<Box<dyn DatabaseError>>, Error> {
    match connection.prepare_with(SqlStr::from_static(sql), types).await {
        Ok(_) => Ok(None),
        Err(Error::Database(error)) => Ok(Some(error)),
        Err(error) => Err(error),
    }
}

/// Opens `many` connections side by side, for as long as what this returns is there: the pool alone opens those it keeps
/// one after the other, and a call that finds none idle opens another.
pub(crate) fn beside(pool: &PgPool, many: u32) -> JoinSet<()> {
    let mut opens = JoinSet::new();
    for _ in 0..many {
        let pool = pool.clone();
        opens.spawn(async move {
            // One that cannot be had now is opened by the pool, or by a call, which says why it could not.
            if let Ok(mut opened) = pool.acquire().await {
                opened.return_to_pool().await;
            }
        });
    }
    opens
}

/// Gives each idle connection of `pool` back again, one after the other and many times within `lives`: it is asked
/// whether it is still there, and one that is too old is closed and another opened in its place, before a caller needs
/// it. Never ends by itself.
pub(crate) async fn look_after(pool: PgPool, lives: Duration) {
    loop {
        tokio::time::sleep(lives / 60).await;
        // The one idle longest comes first, and goes to the end.
        for _ in 0..pool.num_idle() {
            let Some(mut idle) = pool.try_acquire() else { break };
            idle.return_to_pool().await;
        }
    }
}

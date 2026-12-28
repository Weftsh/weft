//! What a connection learns while nobody uses it (decision 0268). A deploy waits for more statements than may be prepared
//! while a connection is opened, for which a call may be waiting (`crate::prepared`). So these are prepared on one that is
//! idle, a few at a time.

use std::collections::BTreeSet;
use std::str::FromStr as _;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgTypeInfo};
use sqlx::{Connection, Error, Executor, PgConnection, Postgres, Row as _, SqlStr, Type};
use tokio::time::sleep;

use crate::connections::{Connections, answered};
use crate::prepared::{AHEAD, prepare};
use crate::{
    api_tokens, app_keys, app_states, billing, changes, deployments_history, deployments_removed,
    deployments_row, env, figures, install_keys, installations, job_details, job_inserts, jobs, keyed, logs,
    members, moves, pool, project_deletion, projects, rollouts, routing_look, server_lines, server_rows,
    spreads, storage, uploads, webhooks,
};

/// What is prepared, as in `AHEAD`: by what a person would look for in the log, each the constant its call runs. Those of
/// a deploy's call come first, then what its server says and asks. A call that is to prepare nothing once a control plane
/// has been up for a moment has all its statements here or there, and is in
/// `bins/control-plane/src/http/database_trips_writes_rested_tests.rs`, which finds one that is missing.
pub(crate) const AT_REST: [(&str, &str); 61] = [
    ("a call's API token", api_tokens::BY_DIGEST),
    ("the members of a token's team", members::OF_TEAM),
    ("a team's plan", billing::OF_TEAM),
    ("a deploy's revision", deployments_row::ADD),
    ("a project's turn to queue a build", job_inserts::TURN),
    ("a deploy's build", job_inserts::ADD_BUILD),
    ("how much a project has asked for", job_inserts::ASKED_FOR),
    ("the build that stands for a deploy", job_inserts::STANDS),
    ("what tells the other control planes of a change", changes::ANNOUNCE),
    ("the check of a server's key", install_keys::OWN_KEY),
    ("which key a server called with", keyed::KEY_SERVER),
    ("a server's word", server_rows::CALLED),
    ("the release going out", rollouts::CURRENT),
    ("the servers seen since", server_rows::SEEN_SINCE),
    ("what a claim looks at", routing_look::LOOK),
    ("which deployments were removed", deployments_removed::REMOVED),
    ("which deployments are building", deployments_removed::BUILDING),
    ("the jobs not ended, and those untold", jobs::UNENDED),
    ("the jobs of some deployments", jobs::BY_KEYS),
    ("a project held against its deletion", project_deletion::HOLD),
    ("the pool's lock", pool::LOCK),
    ("an app's place and its memory", figures::PLACE),
    ("where an app is spread to", spreads::COUNTING),
    ("the jobs that can be handed out", job_inserts::WAITING),
    ("a job that is being handed out", jobs::LOCKED_BY_KEY),
    ("a project's variables", env::OF_PROJECT),
    ("an app key's rotation", app_keys::PRODUCTION),
    ("an app key's generation written", app_keys::GIVE),
    ("an app key's generation", app_keys::GIVEN),
    ("which key an app holds", keyed::REVISION_KEY),
    ("which key an app is given", keyed::KEY_REVISION),
    ("a team's GitHub App installations", installations::OF_TEAM),
    ("what a build is handed with", job_details::DETAILS),
    ("the servers that send their lines", server_lines::ON),
    ("a team's projects", projects::OF_TEAM),
    ("log lines added", logs::ADD),
    ("the oldest log lines taken out", logs::DROP_OLDEST),
    ("whether log lines start a build", logs::STARTING),
    ("a build's log lines added", logs::ADD_TO_BUILDS),
    ("a build's oldest log lines taken out", logs::DROP_OLDEST_OF_BUILDS),
    ("the log lines of the oldest builds taken out", logs::DROP_OLDEST_BUILDS),
    ("a server's routing table", routing_look::TABLE),
    ("a job", job_inserts::BY_ID),
    ("a job that is being changed", job_inserts::LOCKED),
    ("a job's lease written", job_inserts::WRITE),
    ("a project", projects::BY_ID),
    ("a deployment", deployments_row::ONE),
    ("a deployment's end written", deployments_row::SET_STATUS),
    ("what a deployment runs", deployments_row::SET_RUNNING),
    ("a project's deployments, with what production serves", deployments_history::HISTORY),
    ("the memory that deploys say", figures::SAYS_OF),
    ("the webhooks that listen for an event", webhooks::LISTENING),
    ("a team's bucket", storage::OF_TEAM),
    ("a deployment's upload", uploads::OF_REVISION),
    ("that a job's end was told", jobs::TOLD),
    ("which deployments a server's word names", deployments_removed::KNOWN),
    ("a server's word on its apps", app_states::KEEP_WORD),
    ("what a server's apps do", app_states::ADD_APPS),
    ("where some apps are spread to", spreads::OF_PROJECTS),
    ("a team's moves", moves::of_team::MOVING),
    ("what a server's apps did before", app_states::DROP_APPS),
];

/// How many statements a connection keeps beside `AT_REST`, those used last: sqlx's own number.
const OTHERS: usize = 100;

/// How to connect to the database at `url`, and how many statements each connection keeps: as many as `url` says, where
/// it does.
pub(crate) fn options(url: &str) -> Result<(PgConnectOptions, usize), Error> {
    let options = PgConnectOptions::from_str(url)?;
    let mut settings = url.split_once('?').map_or("", |(_, settings)| settings).split('&');
    let said = settings.rfind(|setting| setting.starts_with("statement-cache-capacity="));
    if let Some((_, said)) = said.and_then(|setting| setting.split_once('=')) {
        return Ok((options, said.parse().map_err(|error| Error::Configuration(Box::new(error)))?));
    }
    let keeps = OTHERS + AT_REST.len();
    Ok((options.statement_cache_capacity(keeps), keeps))
}

/// Whether a connection that keeps so many statements has room for all that are prepared: `AHEAD`, `AT_REST`, and the one
/// it is opened with.
pub(crate) fn has_room(keeps: usize) -> bool {
    keeps > AHEAD.len() + AT_REST.len()
}

/// The trips one turn on a connection may take to prepare statements. With the look whether one is missing, the two that
/// change how long it waits for a lock, and the ping it is given back with, that makes ten.
const TRIPS: usize = 6;

/// Prepares `AT_REST` on the idle connections of `pool`, each of which `keeps` so many statements: now, and in rounds from
/// then on, `every` so often. The first rounds follow each other sooner, as a start still opens connections. Never ends
/// by itself.
pub(crate) async fn look_after(pool: Connections, keeps: usize, every: Duration) {
    if !has_room(keeps) {
        return;
    }
    let mut said = BTreeSet::new();
    let mut next = Duration::from_secs(1).min(every);
    loop {
        round(&pool, keeps, &mut said).await;
        sleep(next).await;
        next = (next * 2).min(every);
    }
}

/// Goes over the idle connections, one at a time, until none of them is without a statement that can be prepared. Each is
/// given back after its turn, so a call that finds no other waits for no more than that. A statement that failed is left
/// for the next round, and so is what callers push out meanwhile: a turn prepares one at least or finds that it cannot,
/// so as many passes as there are statements are enough. `said` is what the log has, by the connection.
pub(crate) async fn round(pool: &Connections, keeps: usize, said: &mut BTreeSet<(i32, &'static str)>) {
    let mut failed = BTreeSet::new();
    for _ in 0..AT_REST.len() {
        let mut more = false;
        // The one idle longest comes first, and goes to the end.
        for _ in 0..pool.idle() {
            let Some(mut lent) = pool.take_idle() else { break };
            match turn(lent.connection(), pool.pings_within(), keeps, &mut failed, said).await {
                Ok(left) => {
                    more |= left;
                    lent.back().await;
                }
                Err(error) => {
                    tracing::warn!(%error, "an idle connection to the database failed, and is closed");
                    lent.close();
                }
            }
        }
        if !more {
            return;
        }
    }
}

/// Prepares what `connection` is without, and says whether something is left for another turn: after `TRIPS`, or once it
/// waited for a table that is locked. No trip where all are there. After an error the connection is not to be used.
pub(crate) async fn turn(
    connection: &mut PgConnection,
    within: Duration,
    keeps: usize,
    failed: &mut BTreeSet<&'static str>,
    said: &mut BTreeSet<(i32, &'static str)>,
) -> Result<bool, Error> {
    let mut wanted = Vec::new();
    for (what, sql) in AT_REST.into_iter().filter(|(_, sql)| !failed.contains(sql)) {
        // Once one is missing the others are prepared without a look, which takes no trip either where they are there.
        if !wanted.is_empty() || !answered(within, is_there(connection, sql)).await? {
            wanted.push((what, sql));
        }
    }
    if wanted.is_empty() {
        return Ok(false);
    }
    let process = answered(within, waits_less(connection)).await?;
    let (mut trips, mut left) = (0, false);
    for (what, sql) in wanted {
        // It is prepared, the names of its columns are read, and a connection that is full forgets another for it.
        trips += if connection.cached_statements_size() < keeps { 2 } else { 3 };
        if trips > TRIPS {
            left = true;
            break;
        }
        let Some(error) = answered(within, prepare(connection, sql, &types_of(sql))).await? else {
            said.remove(&(process, sql));
            continue;
        };
        failed.insert(sql);
        if said.insert((process, sql)) {
            tracing::warn!(what, %error, "an idle connection is without a statement it could not prepare");
        }
        if error.code().as_deref() == Some(LOCKED) {
            left = true;
            break;
        }
    }
    answered(within, waits_as_before(connection)).await?;
    Ok(left)
}

/// The types of the first values of `sql`, where Postgres cannot tell them from its text: it takes the time `$4` of a
/// server's word for a text, by the `CASE` it stands in. The call itself always says what it binds.
fn types_of(sql: &str) -> Vec<PgTypeInfo> {
    if sql != server_rows::CALLED {
        return Vec::new();
    }
    let text = <str as Type<Postgres>>::type_info;
    vec![text(), text(), text(), <i64 as Type<Postgres>>::type_info()]
}

/// Whether `sql` is prepared on `connection`. No trip where it is: sqlx finds it before it looks at the types it is given.
/// Where it is not, sqlx asks Postgres for the type, of which there is none, and goes no further. So this waits for no
/// lock, unlike preparing it.
async fn is_there(connection: &mut PgConnection, sql: &'static str) -> Result<bool, Error> {
    let none = [PgTypeInfo::with_name("weft_no_such_type")];
    match connection.prepare_with(SqlStr::from_static(sql), &none).await {
        Ok(_) => Ok(true),
        Err(Error::TypeNotFound { .. }) => Ok(false),
        Err(error) => Err(error),
    }
}

/// What Postgres says of a statement that waited too long for a lock.
const LOCKED: &str = "55P03";

/// Has `connection` wait for a lock for a fifth of a second and not as long as a call does, which it keeps for
/// `waits_as_before`: the number of its process. Both are asked as text, one trip each, and so take no place among the
/// statements it keeps.
pub(crate) async fn waits_less(connection: &mut PgConnection) -> Result<i32, Error> {
    let rows = connection
        .fetch_all(
            "SELECT set_config('weft.lock_timeout', current_setting('lock_timeout'), false); \
             SELECT set_config('lock_timeout', '200ms', false), pg_backend_pid() AS process",
        )
        .await?;
    rows.last().ok_or(Error::RowNotFound)?.try_get("process")
}

pub(crate) async fn waits_as_before(connection: &mut PgConnection) -> Result<(), Error> {
    let before = "SELECT set_config('lock_timeout', current_setting('weft.lock_timeout'), false)";
    connection.execute(before).await.map(|_| ())
}

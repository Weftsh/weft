//! How a project's freeze, memory, build settings, access grantees and stop are kept in the projects table.

use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{PgConnection, Postgres};
use weft_domain::{
    AccessPolicy, FreezeAfter, Grantee, MemoryFigure, ProjectBuild, ProjectId, RevisionId, RootDirectory,
    ServerId, Stop, Timestamp,
};
use weft_ports::{ProjectStoreError, Settings};

use crate::rows::Columns;
use crate::{PgStores, timestamp};

/// When an environment freezes, as kept: a week of minutes fits an `integer` many times over.
pub(crate) fn stored(after: FreezeAfter) -> Option<i32> {
    after.stored().map(|minutes| i32::try_from(minutes).unwrap_or(i32::MAX))
}

/// The memory an environment gets, as kept: 65,536 megabytes fit an `integer` many times over.
pub(crate) fn megabytes(figure: MemoryFigure) -> Option<i32> {
    figure.stored().map(|megabytes| i32::try_from(megabytes).unwrap_or(i32::MAX))
}

/// A project's own build settings, as kept: JSON with a key for each one set, or null for none.
pub(crate) fn build_settings(build: &ProjectBuild) -> Option<String> {
    (!build.is_empty()).then(|| serde_json::to_string(build).unwrap_or_default())
}

/// A project's own build settings from what is kept of them: settings that fail each deploy, naming themselves, where this
/// release cannot read them.
pub(crate) fn build(kept: Option<&str>) -> ProjectBuild {
    let Some(kept) = kept else { return ProjectBuild::default() };
    serde_json::from_str(kept).unwrap_or_else(|_| ProjectBuild::unreadable())
}

/// The root directory of a project or of a build of it, from what is kept: one no repository has, where this release
/// cannot read it.
pub(crate) fn root(kept: Option<&str>) -> Option<RootDirectory> {
    let kept = kept?;
    RootDirectory::parse(kept).unwrap_or_else(|_| Some(RootDirectory::unreadable(kept)))
}

/// A policy as kept: who it lets in, as people name them, space-separated; `None` for the default. Someone named in
/// words this release cannot read is let in by nothing, and still named.
pub(crate) fn access(grantees: Option<&str>, protect_production: bool, private: bool) -> AccessPolicy {
    let Some(grantees) = grantees else {
        return AccessPolicy { protect_production, private, ..AccessPolicy::default() };
    };
    let grantees: Vec<Grantee> = grantees
        .split_whitespace()
        .map(|who| Grantee::parse(who).unwrap_or_else(|_| Grantee::Unread(who.to_owned())))
        .collect();
    AccessPolicy { private, ..AccessPolicy::from_grantees(&grantees, protect_production) }
}

/// Who `access` lets in, as kept.
pub(crate) fn grantees(access: &AccessPolicy) -> String {
    access.grantees().iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
}

/// Keeps what of `now` is not as it was, `had`, in the row of `project`, which `tx` holds. The rest is not written: what
/// this release read of it may be less than what a newer one kept there.
pub(crate) async fn keep(
    tx: &mut PgConnection,
    project: &ProjectId,
    had: &Settings,
    now: &Settings,
) -> sqlx::Result<()> {
    if now.access != had.access {
        let access = &now.access;
        sqlx::query(
            "UPDATE projects SET access_grantees = $2, protect_production = $3, private = $4 WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(grantees(access))
        .bind(access.protect_production)
        .bind(access.private)
        .execute(&mut *tx)
        .await?;
    }
    if now.freeze != had.freeze {
        sqlx::query(
            "UPDATE projects SET freeze_previews_minutes = $2, freeze_production_minutes = $3 WHERE id = $1",
        )
        .bind(project.as_str())
        .bind(stored(now.freeze.previews))
        .bind(stored(now.freeze.production))
        .execute(&mut *tx)
        .await?;
    }
    if now.memory != had.memory {
        sqlx::query("UPDATE projects SET memory_production_mb = $2, memory_previews_mb = $3 WHERE id = $1")
            .bind(project.as_str())
            .bind(megabytes(now.memory.production))
            .bind(megabytes(now.memory.previews))
            .execute(&mut *tx)
            .await?;
    }
    if now.build != had.build {
        sqlx::query("UPDATE projects SET build_settings = $2 WHERE id = $1")
            .bind(project.as_str())
            .bind(build_settings(&now.build))
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

/// Where a stop names a server or a person in words this release cannot read. As a server it is waited for, and none
/// has it as its id, so nobody is told that nothing of the project runs any more while that is not known.
const UNREAD: &str = "cannot-be-read";

/// That a project is stopped, from its row. Only a row that says it is not is one that runs: whatever else this release
/// cannot read of a stop, the project is stopped, and `start` ends that.
pub(crate) fn stopped<R: Columns>(row: &R) -> Option<Stop> {
    let at = match row.column::<Option<i64>>("stopped_at") {
        Ok(at) => timestamp(at?),
        Err(_) => Timestamp::from_millis(0),
    };
    let text = |name: &str| row.column::<Option<String>>(name).ok().flatten();
    let waits = row.column::<Vec<String>>("stop_waits").unwrap_or_else(|_| vec![UNREAD.to_owned()]);
    Some(Stop {
        number: stops(row),
        by: text("stopped_by").unwrap_or_else(|| UNREAD.to_owned()),
        at,
        starts_with: text("stop_starts_with").and_then(|revision| RevisionId::parse(&revision).ok()),
        waits: waits
            .iter()
            .filter_map(|server| ServerId::parse(server).or_else(|_| ServerId::parse(UNREAD)).ok())
            .collect(),
    })
}

/// How many times a project was stopped, from its row, which while it is stopped is that stop's number. Zero where this
/// release cannot read it.
pub(crate) fn stops<R: Columns>(row: &R) -> u64 {
    row.column::<i64>("stops").ok().and_then(|stops| u64::try_from(stops).ok()).unwrap_or(0)
}

/// What ends a stop. How many there were, `stops`, stays.
macro_rules! start {
    () => {
        "UPDATE projects SET stopped_at = NULL, stopped_by = NULL, stop_starts_with = NULL, stop_waits = '{}' \
         WHERE id = $1 AND stopped_at IS NOT NULL"
    };
}

pub(crate) const START: &str = start!();

pub(crate) const STARTED_BY: &str = concat!(start!(), " AND stop_starts_with = $2");

const STARTS_WITH: &str = "UPDATE projects SET stop_starts_with = $2 \
     WHERE id = $1 AND stopped_at IS NOT NULL AND stops = $3 AND stop_starts_with IS NOT DISTINCT FROM $4 \
     AND stop_starts_with IS DISTINCT FROM $2";

pub(crate) const ENDED_ON: &str = "UPDATE projects SET stop_waits = array_remove(stop_waits, $2) \
     WHERE id = $1 AND stopped_at IS NOT NULL AND stops = $3 AND $2 = ANY (stop_waits)";

/// Whether `write`, one of those, changed the project's row.
pub(crate) async fn changed(
    write: Query<'_, Postgres, PgArguments>,
    stores: &PgStores,
) -> Result<bool, ProjectStoreError> {
    let done = write.execute(&stores.pool).await.map_err(crate::projects::unavailable)?;
    Ok(done.rows_affected() > 0)
}

/// Notes `revision` as the deploy that starts `project`, if the stop `number` stands and `over` is still noted there.
pub(crate) async fn starts_with(
    stores: &PgStores,
    project: &ProjectId,
    revision: &RevisionId,
    number: u64,
    over: Option<&RevisionId>,
) -> Result<bool, ProjectStoreError> {
    // A number no stop can have is of none.
    let Ok(number) = i64::try_from(number) else { return Ok(false) };
    let write = sqlx::query(STARTS_WITH)
        .bind(project.as_str())
        .bind(revision.as_str())
        .bind(number)
        .bind(over.map(RevisionId::as_str));
    changed(write, stores).await
}

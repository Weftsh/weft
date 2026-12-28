//! Stopping a project (decision 1829, `specs/tla/ProjectStop.tla`), in one transaction: the project's row is taken first, so
//! a placement, a move or a spread of it (`project_deletion::held`) comes wholly before the stop or after it. The servers
//! are read once the row is there, so one that such a booking puts the project on is asked too.

use weft_domain::{ProjectSlug, Standing, Stop, Stopping, TeamId, Timestamp};
use weft_ports::ProjectStoreError;

use crate::projects::unavailable;
use crate::projects_fields::stopped;
use crate::{PgStores, corrupt, millis};

/// Stops the project `$1` for every server of the team `$2` but those of the standing `$3`, by `$4` at `$5`.
const STOP: &str = "UPDATE projects SET stops = stops + 1, stopped_by = $4, stopped_at = $5, stop_starts_with = NULL, \
     stop_waits = ARRAY(SELECT id FROM servers WHERE team = $2 AND standing <> $3 ORDER BY id) \
     WHERE id = $1 RETURNING stops, stopped_at, stopped_by, stop_starts_with, stop_waits";

/// The same project stopped again, with no deploy to start it: the number alone moves.
const AGAIN: &str = "UPDATE projects SET stops = stops + 1 \
     WHERE id = $1 RETURNING stops, stopped_at, stopped_by, stop_starts_with, stop_waits";

impl PgStores {
    /// Stops the team's project `name`; another team's is never found.
    pub async fn stop_project(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
        by: &str,
        at: Timestamp,
    ) -> Result<Stopping, ProjectStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let found: Option<(String, bool)> = sqlx::query_as(
            "SELECT id, stopped_at IS NOT NULL AND stop_starts_with IS NULL FROM projects \
             WHERE team = $1 AND name = $2 FOR UPDATE",
        )
        .bind(team.as_str())
        .bind(name.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(unavailable)?;
        let Some((id, again)) = found else { return Ok(Stopping::NoProject) };
        let write = if again {
            sqlx::query(AGAIN).bind(id)
        } else {
            sqlx::query(STOP)
                .bind(id)
                .bind(team.as_str())
                .bind(Standing::Retired.as_str())
                .bind(by)
                .bind(millis(at))
        };
        let row = write.fetch_one(&mut *tx).await.map_err(unavailable)?;
        let stop: Stop =
            stopped(&row).ok_or_else(|| unavailable(corrupt("projects", "a stop that is none")))?;
        tx.commit().await.map_err(unavailable)?;
        Ok(if again { Stopping::Again(stop) } else { Stopping::Stopped(stop) })
    }
}

#[cfg(test)]
#[path = "tests_project_stops.rs"]
mod tests;

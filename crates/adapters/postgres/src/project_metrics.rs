//! What `metrics.get` shows of one project, in one statement (decision 0265, `crate::gathered`): its minutes, and what is
//! routed of it, by which its fullest instances are told apart.

use weft_domain::{ProjectSlug, Revision, RevisionId, TeamId};
use weft_ports::{MetricRow, MetricStoreError};

use crate::deployments::{newest_routed, revision_columns};
use crate::deployments_row::{self, revision};
use crate::gathered::{gathered, id_of_the_project, of_the_project, rows};
use crate::metrics::{Row, minute_columns, row, signed, unavailable};
use crate::{PgStores, corrupt, readable};

/// The minutes asked for of a project of a team, and what is routed of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectMetrics {
    /// By minute, then revision, then server.
    pub rows: Vec<MetricRow>,
    /// Whether the deployment asked for is one of the project's; not so where none was asked for.
    pub known: bool,
    /// The deployment its production serves, and the newest ready one of each of its branches
    /// (`DeploymentStore::routed`).
    pub production: Option<RevisionId>,
    pub ready: Vec<Revision>,
}

/// The minutes since `$2`, of the deployment `$4` alone unless it is null.
pub(crate) const PAGE: &str = concat!(
    "SELECT EXISTS (SELECT 1 FROM projects WHERE team = $1 AND name = $3), ",
    gathered!(
        minute_columns!(),
        concat!(
            "metric_minutes WHERE ",
            of_the_project!(),
            " AND minute >= $2 AND revision = COALESCE($4::text, revision)"
        ),
        "minute, revision COLLATE \"C\", server COLLATE \"C\""
    ),
    ", EXISTS (SELECT 1 FROM revisions WHERE ",
    of_the_project!(),
    " AND id = $4), (SELECT current FROM aliases WHERE ",
    of_the_project!(),
    "), ",
    gathered!(revision_columns!(), newest_routed!(id_of_the_project!("$3")), "seq DESC"),
);

/// In the order `PAGE` selects them.
type Gathered = (bool, Option<String>, bool, Option<String>, Option<String>);

impl PgStores {
    /// The minutes of `team`'s project called `name` since `since`, of `deployment` or of all, and what is routed of the
    /// project, as it all stood at one moment. None where the team has no such project.
    pub async fn project_metrics(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
        deployment: Option<&RevisionId>,
        since: u64,
    ) -> Result<Option<ProjectMetrics>, MetricStoreError> {
        let (found, minutes, known, current, ready): Gathered = sqlx::query_as(PAGE)
            .bind(team.as_str())
            .bind(signed(since))
            .bind(name.as_str())
            .bind(deployment.map(RevisionId::as_str))
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        if !found {
            return Ok(None);
        }
        let serving = |(id,): (String,)| RevisionId::parse(&id).map_err(|e| corrupt("aliases", e));
        Ok(Some(ProjectMetrics {
            rows: rows::<Row>(minutes.as_deref()).map_err(unavailable)?.into_iter().map(row).collect(),
            known,
            production: readable(current.map(|id| (id,)), serving).pop(),
            ready: readable(rows::<deployments_row::Row>(ready.as_deref()).map_err(unavailable)?, revision),
        }))
    }
}

#[cfg(test)]
#[path = "project_metrics_tests.rs"]
mod tests;

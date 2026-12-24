//! What `deployments.list` shows of one project besides what the list of projects holds (`crate::project_list`), in one
//! statement however many deployments it has (decision 0265, `crate::gathered`).

use std::collections::BTreeMap;

use weft_domain::{
    DiskWrites, ProductionAlias, ProjectSlug, Revision, ServerApps, TeamId, Timestamp, WaitingRemoval,
};
use weft_ports::DeploymentStoreError;

use crate::app_states::{self, WordRow, word_columns, word_order, word_rows};
use crate::deleted_branches::{WaitingRow, waiting, waiting_columns};
use crate::deployments::{AliasRow, alias, alias_columns, revision_columns};
use crate::deployments_row::{Row, revision, unavailable};
use crate::disk_writes;
use crate::gathered::{gathered, rows};
use crate::{PgStores, millis, readable};

/// The deployments of a project of a team, and what the team's servers say. Where the team has no project of the name,
/// that is `words` alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectDeployments {
    /// The newest first.
    pub revisions: Vec<Revision>,
    pub alias: ProductionAlias,
    /// What each deployment wrote to its servers' disks, by its id.
    pub writes: BTreeMap<String, DiskWrites>,
    /// The removals that wait for its deleted branches, by branch (decision 0258).
    pub waiting: BTreeMap<String, WaitingRemoval>,
    /// What the team's servers said of all their apps.
    pub words: Vec<ServerApps>,
}

/// The one project the statement is about: the team's (`$1`), by its name (`$3`).
macro_rules! of_the_project {
    () => {
        "project = (SELECT id FROM projects WHERE team = $1 AND name = $3)"
    };
}

/// What servers said counts since `$2`, and what was measured of their disks since `$4`.
pub(crate) const PAGE: &str = concat!(
    "SELECT ",
    gathered!(revision_columns!(), concat!("revisions WHERE ", of_the_project!()), "seq DESC"),
    ", ",
    gathered!(alias_columns!(), concat!("aliases WHERE ", of_the_project!()), "project"),
    ", ",
    gathered!(
        "revision, writes",
        concat!("disk_writes WHERE ", of_the_project!(), " AND at >= $4"),
        "revision COLLATE \"C\", server COLLATE \"C\""
    ),
    ", ",
    gathered!(
        waiting_columns!(),
        concat!("preview_removals WHERE ", of_the_project!()),
        "branch COLLATE \"C\""
    ),
    ", ",
    gathered!(word_columns!(), concat!("(", word_rows!(), ") words"), word_order!()),
);

/// One text a table, in the order `PAGE` selects them.
type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

impl PgStores {
    /// The deployments of `team`'s project called `name`, as it all stood at one moment, with what servers said of their
    /// apps since `words_since`, and what was measured of their disks since `writes_since`.
    pub async fn project_deployments(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
        words_since: Timestamp,
        writes_since: Timestamp,
    ) -> Result<ProjectDeployments, DeploymentStoreError> {
        let (revisions, aliases, writes, removals, words): Gathered = sqlx::query_as(PAGE)
            .bind(team.as_str())
            .bind(millis(words_since))
            .bind(name.as_str())
            .bind(millis(writes_since))
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        let aliases: Vec<AliasRow> = rows(aliases.as_deref()).map_err(unavailable)?;
        Ok(ProjectDeployments {
            revisions: readable(rows::<Row>(revisions.as_deref()).map_err(unavailable)?, revision),
            // Whole, or not at all, as by itself: without it no deployment would be shown as production's.
            alias: aliases.into_iter().next().map(alias).transpose()?.unwrap_or_default(),
            writes: disk_writes::by_revision(rows(writes.as_deref()).map_err(unavailable)?),
            waiting: waiting(rows::<WaitingRow>(removals.as_deref()).map_err(unavailable)?),
            words: app_states::words(rows::<WordRow>(words.as_deref()).map_err(unavailable)?),
        })
    }
}

#[cfg(test)]
#[path = "project_deployments_tests.rs"]
mod tests;

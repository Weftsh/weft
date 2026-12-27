//! What a team's apps serve, for its servers' routing tables, in one statement however much the team has (decision 0265,
//! `crate::gathered`).

use serde::de::DeserializeOwned;
use weft_domain::{ProjectId, ServerApps, TeamId, Timestamp};
use weft_ports::{DeploymentStoreError, PublishedName, Routed};

use crate::app_states::{WordRow, word_columns, word_order, word_rows};
use crate::deployments::{newest_routed, revision_columns};
use crate::deployments_row::{Row, routed, unavailable};
use crate::gathered::{gathered, of_the_team, rows};
use crate::published_names::published_name_columns;
use crate::{PgStores, app_states, millis, published_names};

/// What a team's apps serve, all of it the team's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingServing {
    /// What each project asked about routes, in the order they were asked about (`DeploymentStore::routed`).
    pub routed: Vec<Routed>,
    /// The team's published names (`PublishedNameStore::published_names_of`).
    pub names: Vec<PublishedName>,
    /// What its servers last said of their apps; nothing for a team with no spread.
    pub words: Vec<ServerApps>,
}

/// The team is `$1`, and its servers' words are those said since `$2`: thousands of rows, that only a team with a spread
/// has a use for. A production is what its alias names, never joined with the builds: it is served though its build's row
/// does not read back.
macro_rules! serving {
    () => {
        concat!(
            gathered!(revision_columns!(), newest_routed!(of_the_team!()), "seq DESC"),
            ", ",
            gathered!(
                "project, current",
                concat!("aliases WHERE ", of_the_team!(), " AND current IS NOT NULL"),
                "project"
            ),
            ", ",
            gathered!(
                word_columns!(),
                concat!(
                    "(",
                    word_rows!(),
                    ") words WHERE EXISTS (SELECT 1 FROM spreads WHERE ",
                    of_the_team!(),
                    ")"
                ),
                word_order!()
            ),
            ", ",
            gathered!(published_name_columns!(), "published_names WHERE team = $1", "name COLLATE \"C\""),
        )
    };
}

pub(crate) const SERVING: &str = concat!("SELECT ", serving!());

/// One text a table, in the order `serving` selects them.
type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>);

impl PgStores {
    /// What `projects`, of `team`, serve, with what the team's servers said since `since`. The statement asks by team: the
    /// builds and productions of a project that is not among `projects` are left out here.
    pub async fn routing_serving(
        &self,
        team: &TeamId,
        projects: &[ProjectId],
        since: Timestamp,
    ) -> Result<RoutingServing, DeploymentStoreError> {
        let all: Gathered = sqlx::query_as(SERVING)
            .bind(team.as_str())
            .bind(millis(since))
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        read(projects, &all)
    }
}

fn read(projects: &[ProjectId], all: &Gathered) -> Result<RoutingServing, DeploymentStoreError> {
    let (ready, production, words, names) = all;
    Ok(RoutingServing {
        routed: routed(projects, of::<Row>(ready.as_deref())?, of(production.as_deref())?),
        names: published_names::read(of::<published_names::Row>(names.as_deref())?),
        words: app_states::words(of::<WordRow>(words.as_deref())?),
    })
}

/// A table's rows, of its text.
fn of<R: DeserializeOwned>(gathered: Option<&str>) -> Result<Vec<R>, DeploymentStoreError> {
    rows(gathered).map_err(unavailable)
}

#[cfg(test)]
#[path = "routing_serving_tests.rs"]
mod tests;

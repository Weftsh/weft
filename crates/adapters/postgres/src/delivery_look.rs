//! What a server's claim for background jobs looks at, in one statement however many projects the team has (decisions
//! 0057 and 0265, `crate::gathered`): whose jobs it delivers, and when the next of them is to be looked at.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{Project, ProjectId, RevisionId, ServerId, TeamId, Timestamp};
use weft_ports::{BackgroundJobError, DeploymentStoreError};

use crate::background_jobs::{next_time, still_open, unavailable};
use crate::deployments::{AliasRow, alias, alias_columns};
use crate::gathered::{gathered, gathered_by_name, of_the_team, rows};
use crate::pool::{PlacementRow, placement_columns};
use crate::projects::project_columns;
use crate::{PgStores, abuse, pool, projects, readable, timestamp};

/// Whose jobs a server delivers, and when it is to claim them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeliveryLook {
    /// The team's projects whose production is placed on the server, but for those taken down or stopped and those whose
    /// row in `aliases` does not read back: a claim counts an attempt, and which key their jobs go with is not known.
    pub projects: Vec<Project>,
    /// The deployment that the production of each of them serves, if it serves one.
    pub serves: BTreeMap<ProjectId, RevisionId>,
    /// When the first of their jobs comes due, or its delivery's lease runs out (`BackgroundJobStore::next_due`).
    pub next: Option<Timestamp>,
}

impl DeliveryLook {
    /// Whether a claim at `now` may find something: a job that is due, or one whose lease ran out.
    #[must_use]
    pub fn due(&self, now: Timestamp) -> bool {
        self.next.is_some_and(|next| next <= now)
    }
}

/// The production the team (`$1`) has on the server (`$2`).
macro_rules! placed_here {
    () => {
        concat!("placements WHERE ", of_the_team!(), " AND server = $2 AND environment = 'production'")
    };
}

/// The projects of that production, which are the team's.
macro_rules! here {
    () => {
        concat!("ANY (ARRAY(SELECT project FROM ", placed_here!(), "))")
    };
}

/// The time is by project, so that a job counts only where its project is among those told.
pub(crate) const LOOK: &str = concat!(
    "SELECT ",
    gathered_by_name!(project_columns!(), concat!("projects WHERE team = $1 AND id = ", here!()), "o.name"),
    ", ",
    gathered!(placement_columns!(), placed_here!(), "project"),
    ", ",
    gathered!(
        "project, taken_by, reason, taken_at",
        concat!("takedowns WHERE down AND project = ", here!()),
        "project"
    ),
    ", ",
    gathered!(
        "project, next",
        concat!(
            "(SELECT project, ",
            next_time!(),
            " AS next FROM background_jobs WHERE project = ",
            here!(),
            " AND ",
            still_open!(),
            " GROUP BY project) o"
        ),
        "project"
    ),
    ", ",
    gathered!(
        concat!("project, json_build_array(", alias_columns!(), ")"),
        concat!("aliases WHERE project = ", here!()),
        "project"
    )
);

/// One text a table, in the order `LOOK` selects them.
type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

impl PgStores {
    /// Whose jobs `server` of `team` delivers and when it is to claim them, as it all stood at one moment.
    pub async fn delivery_look(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<DeliveryLook, BackgroundJobError> {
        let all: Gathered = sqlx::query_as(LOOK)
            .bind(team.as_str())
            .bind(server.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        looked(&all).map_err(unavailable)
    }
}

fn looked(
    (projects, placements, takedowns, times, aliases): &Gathered,
) -> Result<DeliveryLook, serde_json::Error> {
    let named: Vec<serde_json::Map<String, serde_json::Value>> = rows(projects.as_deref())?;
    let mut projects = readable(&named, projects::project);
    let placed = readable(rows::<PlacementRow>(placements.as_deref())?, pool::placed);
    let down = readable(rows(takedowns.as_deref())?, abuse::takedown);
    let aliases: Vec<(String, AliasRow)> = rows(aliases.as_deref())?;
    let mut unread: BTreeSet<String> = aliases.iter().map(|(project, _)| project.clone()).collect();
    let current = |(project, row)| Ok::<_, DeploymentStoreError>((project, alias(row)?.current().cloned()));
    let current: BTreeMap<String, Option<RevisionId>> = readable(aliases, current).into_iter().collect();
    unread.retain(|project| !current.contains_key(project));
    projects.retain(|project| {
        project.stopped.is_none()
            && !unread.contains(project.id.as_str())
            && placed.iter().any(|placement| placement.project == project.id)
            && !down.iter().any(|takedown| takedown.project == project.id)
    });
    let times: Vec<(String, Option<i64>)> = rows(times.as_deref())?;
    let told = |id: &str| projects.iter().any(|project| project.id.as_str() == id);
    let next = times.iter().filter(|(project, _)| told(project)).filter_map(|(_, at)| *at).min();
    let serves = projects.iter().filter_map(|project| {
        let revision = current.get(project.id.as_str())?.clone()?;
        Some((project.id.clone(), revision))
    });
    let serves = serves.collect();
    Ok(DeliveryLook { projects, serves, next: next.map(timestamp) })
}

#[cfg(test)]
#[path = "delivery_look_tests.rs"]
mod tests;

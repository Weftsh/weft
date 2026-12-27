//! All that `projects.list` shows of a team, in one statement however much the team has (decision 0265,
//! `crate::gathered`): its projects, where each stands, and what says at which address production is shown and why a
//! build waits.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use weft_domain::abuse::Takedown;
use weft_domain::{
    CustomDomain, EdgeRecord, Job, Move, Placement, Prebuild, ProductionAlias, Project, ProjectId, Revision,
    RevisionId, ServerRecord, Spread, TeamId, Timestamp,
};
use weft_ports::{DeploymentStoreError, ProjectStoreError, Standing};

use crate::deployments::{
    AliasRow, alias, alias_columns, joined_revision_columns, newest_routed, revision_columns,
};
use crate::deployments_row::{Row, revision, stood};
use crate::edges::{EdgeRow, edge_columns};
use crate::gathered::{gathered, gathered_by_name, of_the_team, rows};
use crate::jobs::{job_columns, read_job};
use crate::moves::{MoveRow, holds_room, in_flight, move_columns};
use crate::pool::{PlacementRow, placement_columns};
use crate::projects::{project_columns, unavailable};
use crate::server_rows::{ServerRow, server_columns};
use crate::spreads::{SpreadRow, spread_columns};
use crate::{PgStores, corrupt, readable};
use crate::{abuse, deployments_row, domains, edges, moves, pool, projects, server_rows, spreads};

/// What a team's list of projects is made of, all of it the team's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectList {
    pub projects: Vec<Project>,
    /// Where each of `projects` stands, in their order.
    pub stands: Vec<Standing>,
    /// How each project's production is pointed, of those that ever had one.
    pub aliases: BTreeMap<ProjectId, ProductionAlias>,
    pub takedowns: Vec<Takedown>,
    pub domains: Vec<(CustomDomain, ProjectId)>,
    pub edge: Option<EdgeRecord>,
    pub servers: Vec<ServerRecord>,
    pub placements: Vec<Placement>,
    pub spreads: Vec<Spread>,
    /// The moves in flight.
    pub moving: Vec<Move>,
    /// The newest ready deployment of each branch of the projects a booked move is of (`DeploymentStore::routed`).
    pub routed: Vec<Revision>,
    /// The jobs that wait (`JobQueue::waiting`), then those under a live lease (`JobQueue::leased`).
    pub waiting: Vec<Job>,
    pub leased: Vec<Job>,
    /// Of the deploys among those jobs, what became of their prebuilds, and which of their deployments have not ended.
    pub prebuilds: BTreeMap<RevisionId, Prebuild>,
    pub building: BTreeSet<RevisionId>,
    /// Whether the team has a bucket connected.
    pub bucket: bool,
}

/// The builds of the team that have not ended.
macro_rules! open_builds {
    () => {
        concat!("jobs WHERE ", of_the_team!(), " AND state IN ('queued', 'leased') AND kind = 'build'")
    };
}

/// The team is `$1`. The newest deployment is looked up for each project: of all its deployments, only that is read.
pub(crate) const LIST: &str = concat!(
    "SELECT ",
    gathered_by_name!(project_columns!(), "projects WHERE team = $1", "o.name"),
    ", ",
    gathered!(
        joined_revision_columns!(),
        "projects p CROSS JOIN LATERAL (SELECT * FROM revisions WHERE project = p.id ORDER BY seq DESC LIMIT 1) r \
         WHERE p.team = $1",
        "r.project"
    ),
    ", ",
    gathered!(
        joined_revision_columns!(),
        concat!(
            "aliases a JOIN revisions r ON r.project = a.project AND r.id = a.current WHERE a.",
            of_the_team!()
        ),
        "r.project"
    ),
    ", ",
    gathered!(
        "project, taken_by, reason, taken_at",
        concat!("takedowns WHERE down AND ", of_the_team!()),
        "taken_at DESC, project"
    ),
    ", ",
    gathered!("domain, project", concat!("domains WHERE ", of_the_team!()), "domain"),
    ", ",
    gathered!(edge_columns!(), "edges WHERE team = $1", "team"),
    ", ",
    gathered!(server_columns!(), "servers WHERE team = $1", "id"),
    ", ",
    gathered!(placement_columns!(), concat!("placements WHERE ", of_the_team!()), "project, environment"),
    ", ",
    gathered!(spread_columns!(), concat!("spreads WHERE ", of_the_team!()), "made_at, project, server"),
    ", ",
    gathered!(move_columns!(), concat!("moves WHERE team = $1 AND ", in_flight!()), "booked_at, id"),
    ", ",
    gathered!(
        revision_columns!(),
        newest_routed!(concat!(
            "project = ANY (ARRAY(SELECT project FROM moves WHERE team = $1 AND ",
            holds_room!(),
            "))"
        )),
        "seq DESC"
    ),
    ", ",
    gathered_by_name!(
        concat!(job_columns!(), ", seq"),
        concat!("jobs WHERE ", of_the_team!(), " AND state IN ('queued', 'leased')"),
        "o.seq"
    ),
    ", ",
    gathered_by_name!(
        concat!(job_columns!(), ", seq"),
        concat!(
            "jobs WHERE ",
            of_the_team!(),
            " AND work_key = ANY (ARRAY(SELECT 'prebuild:' || revision FROM ",
            open_builds!(),
            "))"
        ),
        "o.seq"
    ),
    ", ",
    gathered!(
        concat!("project, json_build_array(", alias_columns!(), ")"),
        concat!("aliases WHERE ", of_the_team!()),
        "project"
    ),
    ", ",
    gathered!(
        "id",
        concat!(
            "revisions WHERE ",
            of_the_team!(),
            " AND status = 'building' AND id = ANY (ARRAY(SELECT revision FROM ",
            open_builds!(),
            "))"
        ),
        "id"
    ),
    ", EXISTS (SELECT 1 FROM storage_connections WHERE team = $1)"
);

/// One text a table, in the order `LIST` selects them, and whether there is a bucket.
type Gathered = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
);

impl PgStores {
    /// What `team`'s list of projects is made of, as it all stood at one moment, its jobs' leases judged at `now`.
    pub async fn project_list(
        &self,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<ProjectList, ProjectStoreError> {
        let all: Gathered =
            sqlx::query_as(LIST).bind(team.as_str()).fetch_one(&self.pool).await.map_err(unavailable)?;
        listed(&all, now).map_err(unavailable)
    }
}

fn listed(all: &Gathered, now: Timestamp) -> Result<ProjectList, serde_json::Error> {
    let (projects, newest, production, takedowns, domains, edge, servers, ..) = all;
    let (.., placements, spreads, moving, routed, open, prebuilds, aliases, building, bucket) = all;
    let projects = readable(&named(projects.as_deref())?, projects::project);
    let ids = projects.iter().map(|project| &project.id);
    let (waiting, others): (Vec<Job>, Vec<Job>) =
        readable(&named(open.as_deref())?, read_job).into_iter().partition(|job| job.lease.claimable(now));
    let prebuilds = readable(&named(prebuilds.as_deref())?, read_job);
    let id = |(id,): (String,)| RevisionId::parse(&id).map_err(|e| corrupt("revisions", e));
    let pointed = |(project, row): (String, AliasRow)| {
        let project =
            ProjectId::parse(&project).map_err(|e| deployments_row::unavailable(corrupt("aliases", e)))?;
        Ok::<_, DeploymentStoreError>((project, alias(row)?))
    };
    Ok(ProjectList {
        aliases: readable(rows(aliases.as_deref())?, pointed).into_iter().collect(),
        stands: stood(ids, rows(newest.as_deref())?, rows(production.as_deref())?),
        projects,
        takedowns: readable(rows(takedowns.as_deref())?, abuse::takedown),
        domains: readable(rows(domains.as_deref())?, domains::owned),
        edge: readable(rows::<EdgeRow>(edge.as_deref())?, edges::edge).pop(),
        servers: readable(rows::<ServerRow>(servers.as_deref())?, server_rows::record),
        placements: readable(rows::<PlacementRow>(placements.as_deref())?, pool::placed),
        spreads: readable(rows::<SpreadRow>(spreads.as_deref())?, spreads::read),
        moving: readable(rows::<MoveRow>(moving.as_deref())?, moves::read),
        routed: readable(rows::<Row>(routed.as_deref())?, revision),
        waiting,
        leased: others.into_iter().filter(|job| job.lease.holder(now).is_some()).collect(),
        prebuilds: prebuilds
            .iter()
            .map(|job| (job.kind.revision().clone(), Prebuild::of(job, now)))
            .collect(),
        building: readable(rows(building.as_deref())?, id).into_iter().collect(),
        bucket: *bucket,
    })
}

fn named(gathered: Option<&str>) -> Result<Vec<Map<String, Value>>, serde_json::Error> {
    rows(gathered)
}

#[cfg(test)]
#[path = "project_list_tests.rs"]
mod tests;

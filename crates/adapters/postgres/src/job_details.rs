//! What a server is told with a build beside its variables, in one statement however much its team has (decision 0265,
//! `crate::gathered`). All of it is of one moment, so the figure of the app's memory is what `specs/tla/AppMemory.tla` and
//! `SpreadTable.tla` ask of reads made in turn. It holds no secret: the team's bucket and the variables are read by
//! themselves.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use weft_domain::{
    AppSay, CustomDomain, Move, Placement, ProductionAlias, ProjectId, Revision, RevisionId, Spread, TeamId,
    Upload,
};
use weft_ports::Routed;

use crate::deployments::{AliasRow, alias, alias_columns, newest_routed, revision_columns};
use crate::deployments_row::{Row, revision, routed};
use crate::figures::{SayRow, say_columns, says};
use crate::gathered::{gathered, gathered_by_name, ids_of_the_team, of_the_team, rows};
use crate::moves::{MoveRow, in_flight, move_columns};
use crate::pool::{PlacementRow, placed, placement_columns};
use crate::routing_look::Texts;
use crate::spreads::{SpreadRow, spread_columns};
use crate::uploads::upload_columns;
use crate::{PgStores, domains, moves, readable, spreads, uploads};

/// What a team's stores hold of one of its builds, as the build is handed to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobDetails {
    /// The deployments of its project, the newest first, and which of them production serves.
    pub revisions: Vec<Revision>,
    pub alias: ProductionAlias,
    /// The deploys that have the say over the memory of its project's apps, and where those are and go.
    pub says: Vec<AppSay>,
    pub placements: Vec<Placement>,
    pub spreads: Vec<Spread>,
    /// The team's moves in flight.
    pub moving: Vec<Move>,
    /// The domains of the team's projects, and what each project asked about routes, in the order they were asked about.
    pub domains: Vec<(CustomDomain, ProjectId)>,
    pub routed: Vec<Routed>,
    /// The folder it was deployed from, if it was.
    pub folder: Option<Upload>,
}

/// The build's own project, by its id, if it is the team's.
macro_rules! of_its_project {
    () => {
        "project = (SELECT id FROM projects WHERE team = $1 AND id = $2)"
    };
}

/// The team is `$1`, the build's project `$2` and its deployment `$3`.
pub(crate) const DETAILS: &str = concat!(
    "SELECT ",
    gathered!(revision_columns!(), concat!("revisions WHERE ", of_its_project!()), "seq DESC"),
    ", ",
    gathered!(alias_columns!(), concat!("aliases WHERE ", of_its_project!()), "project"),
    ", ",
    gathered!(
        say_columns!(),
        concat!("placements WHERE say_deploy IS NOT NULL AND ", of_its_project!()),
        "project, environment"
    ),
    ", ",
    gathered!(placement_columns!(), concat!("placements WHERE ", of_its_project!()), "project, environment"),
    ", ",
    gathered!(spread_columns!(), concat!("spreads WHERE ", of_its_project!()), "made_at, project, server"),
    ", ",
    gathered!(move_columns!(), concat!("moves WHERE team = $1 AND ", in_flight!()), "booked_at, id"),
    ", ",
    gathered!("domain, project", concat!("domains WHERE ", of_the_team!()), "domain"),
    ", ",
    gathered!(revision_columns!(), newest_routed!(ids_of_the_team!()), "seq DESC"),
    ", ",
    gathered!(
        "project, current",
        concat!("aliases WHERE ", of_the_team!(), " AND current IS NOT NULL"),
        "project"
    ),
    ", ",
    gathered_by_name!(
        upload_columns!(),
        "uploads WHERE team = $1 AND project = $2 AND deployed = $3",
        "o.id"
    ),
);

impl PgStores {
    /// What `team`'s stores hold of the build of `its` deployment, and what each of `projects`, the team's, routes.
    /// The build's own row, production's alias and the folder fail it where they do not read back, as each does by itself:
    /// without its row a rebuild would lose the Node of its first build, without its folder a deploy would be built from
    /// its repository. A build with no row is told of none.
    pub async fn job_details(
        &self,
        team: &TeamId,
        its: (&ProjectId, &RevisionId),
        projects: &[ProjectId],
    ) -> Result<JobDetails, String> {
        let row = sqlx::query(DETAILS)
            .bind(team.as_str())
            .bind(its.0.as_str())
            .bind(its.1.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(said)?;
        let mut texts = Texts::of(&row);
        let mut own = Ok(());
        let revisions = readable(next::<Row>(&mut texts)?, |row| {
            let is_own = row.id == its.1.as_str();
            revision(row).inspect_err(|error| {
                if is_own {
                    own = Err(said(error));
                }
            })
        });
        own?;
        let production = next::<AliasRow>(&mut texts)?.into_iter().next();
        Ok(JobDetails {
            revisions,
            alias: production.map(alias).transpose().map_err(said)?.unwrap_or_default(),
            says: says(next::<SayRow>(&mut texts)?),
            placements: readable(next::<PlacementRow>(&mut texts)?, placed),
            spreads: readable(next::<SpreadRow>(&mut texts)?, spreads::read),
            moving: readable(next::<MoveRow>(&mut texts)?, moves::read),
            domains: readable(next(&mut texts)?, domains::owned),
            routed: routed(projects, next::<Row>(&mut texts)?, next(&mut texts)?),
            folder: next::<Map<String, Value>>(&mut texts)?
                .first()
                .map(uploads::read)
                .transpose()
                .map_err(said)?,
        })
    }
}

/// The rows of the next table, of its text.
fn next<R: DeserializeOwned>(texts: &mut Texts<'_>) -> Result<Vec<R>, String> {
    let gathered: Option<String> = texts.next().map_err(said)?;
    rows(gathered.as_deref()).map_err(said)
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "job_details_tests.rs"]
mod tests;

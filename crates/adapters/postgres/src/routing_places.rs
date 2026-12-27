//! Where a team's apps are and where they go, for its servers' routing tables, in one statement however much the team has
//! (decision 0265, `crate::gathered`). All of it is of one moment: a failover is read as before it or as after it, and
//! never as neither, which would stop the app where it runs (`First` in `specs/tla/SpreadTable.tla`).

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use weft_domain::abuse::Takedown;
use weft_domain::{
    AppSay, CloudServer, CustomDomain, EdgeRecord, EnvTarget, Move, Placement, Project, ProjectId,
    ServerRecord, Spread, Standing, TeamId,
};
use weft_ports::ServerStoreError;

use crate::clouds::cloud_server_columns;
use crate::edges::{EdgeRow, edge_columns};
use crate::figures::{SayRow, say_columns, says};
use crate::gathered::{gathered, gathered_by_name, of_the_team, rows};
use crate::moves::{MoveRow, in_flight, move_columns};
use crate::pool::{PlacementRow, placement_columns};
use crate::projects::project_columns;
use crate::server_list::last_off;
use crate::server_rows::{ServerRow, server_columns};
use crate::servers::unavailable;
use crate::spreads::{SpreadRow, spread_columns};
use crate::{PgStores, abuse, clouds, domains, edges, moves, pool, projects, readable, server_rows, spreads};

/// Where a team's apps are, all of it the team's. What names a project may name one that was taken down, or that does not
/// read back: whoever makes a table leaves those out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingPlaces {
    pub projects: Vec<Project>,
    pub takedowns: Vec<Takedown>,
    pub domains: Vec<(CustomDomain, ProjectId)>,
    /// The deploys that have the say over the memory of its apps (`FigureStore::says_of`).
    pub says: Vec<AppSay>,
    pub placements: Vec<Placement>,
    pub spreads: Vec<Spread>,
    /// The moves in flight.
    pub moving: Vec<Move>,
    /// The newest move of each production with a domain off each server not removed, over or not (`MoveStore::last_off`).
    pub last_off: Vec<Move>,
    pub servers: Vec<ServerRecord>,
    pub edge: Option<EdgeRecord>,
    /// The servers Weft made for the team, whether or not the account they were made in reads back.
    pub made: Vec<CloudServer>,
}

/// The team is `$1`.
pub(crate) const PLACES: &str = concat!(
    "SELECT ",
    gathered_by_name!(project_columns!(), "projects WHERE team = $1", "o.name"),
    ", ",
    gathered!(
        "project, taken_by, reason, taken_at",
        concat!("takedowns WHERE down AND ", of_the_team!()),
        "taken_at DESC, project"
    ),
    ", ",
    gathered!("domain, project", concat!("domains WHERE ", of_the_team!()), "domain"),
    ", ",
    gathered!(
        say_columns!(),
        concat!("placements WHERE say_deploy IS NOT NULL AND ", of_the_team!()),
        "project, environment"
    ),
    ", ",
    gathered!(placement_columns!(), concat!("placements WHERE ", of_the_team!()), "project, environment"),
    ", ",
    gathered!(spread_columns!(), concat!("spreads WHERE ", of_the_team!()), "made_at, project, server"),
    ", ",
    gathered!(move_columns!(), concat!("moves WHERE team = $1 AND ", in_flight!()), "booked_at, id"),
    ", ",
    last_off!("$2", "$3"),
    ", ",
    gathered!(server_columns!(), "servers WHERE team = $1", "id"),
    ", ",
    gathered!(edge_columns!(), "edges WHERE team = $1", "team"),
    ", ",
    gathered!(cloud_server_columns!(), "cloud_servers WHERE team = $1", "id"),
);

/// One text a table, in the order `PLACES` selects them.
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
);

impl PgStores {
    /// Where `team`'s apps are, as it all stood at one moment. An edge that does not read back fails it, as it does
    /// `EdgeStore::edge`: a server told of no edge drops its address.
    pub async fn routing_places(&self, team: &TeamId) -> Result<RoutingPlaces, ServerStoreError> {
        let all: Gathered = sqlx::query_as(PLACES)
            .bind(team.as_str())
            .bind(EnvTarget::Production.as_str())
            .bind(Standing::Retired.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        read(&all)
    }
}

fn read(all: &Gathered) -> Result<RoutingPlaces, ServerStoreError> {
    let (projects, takedowns, domains, said, placements, spreads, moving, last_off, servers, edge, made) =
        all;
    let edge = of::<EdgeRow>(edge.as_deref())?.into_iter().next();
    Ok(RoutingPlaces {
        projects: readable(&of::<Map<String, Value>>(projects.as_deref())?, projects::project),
        takedowns: readable(of(takedowns.as_deref())?, abuse::takedown),
        domains: readable(of(domains.as_deref())?, domains::owned),
        says: says(of::<SayRow>(said.as_deref())?),
        placements: readable(of::<PlacementRow>(placements.as_deref())?, pool::placed),
        spreads: readable(of::<SpreadRow>(spreads.as_deref())?, spreads::read),
        moving: readable(of::<MoveRow>(moving.as_deref())?, moves::read),
        last_off: readable(of::<MoveRow>(last_off.as_deref())?, moves::read),
        servers: readable(of::<ServerRow>(servers.as_deref())?, server_rows::record),
        edge: edge.map(edges::edge).transpose()?,
        made: readable(of(made.as_deref())?, clouds::server),
    })
}

/// A table's rows, of its text.
fn of<R: DeserializeOwned>(gathered: Option<&str>) -> Result<Vec<R>, ServerStoreError> {
    rows(gathered).map_err(unavailable)
}

#[cfg(test)]
#[path = "routing_places_tests.rs"]
mod tests;

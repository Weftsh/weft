//! Where a team's apps are and where they go, for its servers' routing tables, as one statement gathers it with the rest
//! of a table (decision 0265, `routing_look.rs`). All of it is of one moment: a failover is read as before it or as after
//! it, and never as neither, which would stop the app where it runs (`First` in `specs/tla/SpreadTable.tla`).

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use weft_domain::abuse::Takedown;
use weft_domain::{
    AppSay, CloudServer, CustomDomain, EdgeRecord, Move, Placement, Project, ProjectId, ServerRecord, Spread,
};
use weft_ports::ServerStoreError;

use crate::edges::EdgeRow;
use crate::figures::{SayRow, says};
use crate::gathered::rows;
use crate::moves::MoveRow;
use crate::pool::PlacementRow;
use crate::routing_look::Texts;
use crate::server_rows::ServerRow;
use crate::servers::unavailable;
use crate::spreads::SpreadRow;
use crate::{abuse, clouds, domains, edges, moves, pool, projects, readable, server_rows, spreads};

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

/// One text a table, in the order `places!` selects them (`routing_look.rs`).
pub(crate) type Gathered = (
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

pub(crate) fn taken(texts: &mut Texts<'_>) -> Result<Gathered, sqlx::Error> {
    Ok((
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
    ))
}

/// An edge that does not read back fails it, as it does `EdgeStore::edge`: a server told of no edge drops its address.
pub(crate) fn read(all: &Gathered) -> Result<RoutingPlaces, ServerStoreError> {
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

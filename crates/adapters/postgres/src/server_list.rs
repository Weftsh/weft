//! All that `servers.list` shows of a team, in two statements however much the team has (decision 0265, `crate::gathered`).

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use weft_domain::{
    CloudKind, CloudServer, CustomDomain, EnvTarget, Move, Placement, Project, ProjectId, ServerApps,
    ServerHygiene, ServerId, ServerRecord, ShownConnection, Spread, Standing, TeamId, Timestamp,
};
use weft_ports::{CloudStoreError, ServerStoreError};

use crate::app_states::{WordRow, word_columns, word_order, word_rows};
use crate::clouds::cloud_server_columns;
use crate::gathered::{gathered, gathered_by_name, of_the_team, rows};
use crate::moves::{MoveRow, in_flight, move_columns};
use crate::pool::{PlacementRow, placement_columns};
use crate::projects::project_columns;
use crate::server_lines::sending_lines;
use crate::server_rows::{ServerRow, server_columns};
use crate::servers::unavailable;
use crate::spreads::{SpreadRow, spread_columns};
use crate::{PgStores, clouds, domains, hygiene, millis, moves, pool, projects, readable, server_rows};
use crate::{app_states, server_lines, servers, spreads};

/// What a team's list of servers is made of, but for the servers being made in a cloud account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerList {
    pub servers: Vec<ServerRecord>,
    pub projects: Vec<Project>,
    /// Those of `projects`, as all below that name a project.
    pub placements: Vec<Placement>,
    pub spreads: Vec<Spread>,
    pub domains: Vec<(CustomDomain, ProjectId)>,
    /// The newest move of each production with a domain off each server not removed, over or not (`MoveStore::last_off`).
    pub last_off: Vec<Move>,
    /// The moves in flight.
    pub moving: Vec<Move>,
    pub connections: Vec<ShownConnection>,
    pub words: Vec<ServerApps>,
    pub hygiene: Vec<ServerHygiene>,
    /// The servers Weft's own lines may be taken from (`ServerStore::sending_lines`).
    pub sending: BTreeSet<ServerId>,
}

/// The newest move of each production with a domain off each of the team's servers not removed, over or not, gathered.
/// `$production` and `$retired` are the parameters with those two words.
macro_rules! last_off {
    ($production:literal, $retired:literal) => {
        gathered!(
            move_columns!(),
            concat!(
                "(SELECT DISTINCT ON (from_server, project) ",
                move_columns!(),
                " FROM moves WHERE environment = ",
                $production,
                " AND project = ANY (ARRAY(SELECT project FROM domains WHERE ",
                of_the_team!(),
                ")) AND from_server IN (SELECT id FROM servers WHERE team = $1 AND standing <> ",
                $retired,
                ") ORDER BY from_server, project, booked_at DESC, id DESC) newest"
            ),
            "from_server, project"
        )
    };
}
pub(crate) use last_off;

/// The team is `$1`. Whether Weft holds a key for a connected server is asked as yes or no: neither the sealed key nor
/// the server's own leaves the database for a list.
pub(crate) const LIST: &str = concat!(
    "SELECT ",
    gathered!(server_columns!(), "servers WHERE team = $1", "id"),
    ", ",
    gathered_by_name!(project_columns!(), "projects WHERE team = $1", "o.name"),
    ", ",
    gathered!(placement_columns!(), concat!("placements WHERE ", of_the_team!()), "project, environment"),
    ", ",
    gathered!(spread_columns!(), concat!("spreads WHERE ", of_the_team!()), "made_at, project, server"),
    ", ",
    gathered!("domain, project", concat!("domains WHERE ", of_the_team!()), "domain"),
    ", ",
    last_off!("$4", "$5"),
    ", ",
    gathered!(move_columns!(), concat!("moves WHERE team = $1 AND ", in_flight!()), "booked_at, id"),
    ", ",
    gathered!(
        "id, team, host, ssh_user, port, public_key, sealed_key IS NOT NULL, created_at, keep_key, key_mark",
        "server_connections WHERE team = $1",
        "id"
    ),
    ", ",
    gathered!(word_columns!(), concat!("(", word_rows!(), ") words"), word_order!()),
    ", ",
    gathered!("server, at, body", "server_hygiene WHERE team = $1 AND at >= $3", "server COLLATE \"C\""),
    ", ",
    gathered!("id", concat!("servers WHERE ", sending_lines!("$1", "$5")), "id"),
);

/// The kinds of the team's cloud accounts, with no token, and the servers made in them.
pub(crate) const MADE: &str = concat!(
    "SELECT ",
    gathered!(
        "team, provider, region, max_servers, created_at, scaling",
        "team_cloud_accounts WHERE team = $1",
        "provider"
    ),
    ", ",
    gathered!(cloud_server_columns!(), "cloud_servers WHERE team = $1", "id"),
);

/// One text a table, in the order `LIST` selects them.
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

/// A connection without either key: whether Weft holds the sealed one is all that is asked of it.
type ShownRow = (String, String, String, String, i32, Option<String>, bool, i64, bool, i64);

/// An account without its token.
type KindRow = (String, String, String, i32, i64, String);

/// Read as `connection` reads one, with nothing where the sealed key is.
fn shown(
    (id, team, host, user, port, public_key, sealed, created_at, keep_key, key_mark): ShownRow,
) -> Result<ShownConnection, ServerStoreError> {
    let sealed = sealed.then(Vec::new);
    servers::connection((
        id, team, host, user, port, public_key, sealed, None, created_at, keep_key, key_mark,
    ))
    .map(ShownConnection::from)
}

/// Read as `account` reads one, with nothing where its token is.
fn kind_of(
    (team, provider, region, max_servers, created_at, scaling): KindRow,
) -> Result<CloudKind, CloudStoreError> {
    let no_token = Vec::new();
    clouds::account((team, provider, region, max_servers, no_token, created_at, scaling, None, None, None))
        .map(|account| account.kind)
}

impl PgStores {
    /// What `team`'s list of servers is made of, as it all stood at one moment: with what servers said of their apps since
    /// `words_since`, and of themselves since `hygiene_since`.
    pub async fn server_list(
        &self,
        team: &TeamId,
        words_since: Timestamp,
        hygiene_since: Timestamp,
    ) -> Result<ServerList, ServerStoreError> {
        let all: Gathered = sqlx::query_as(LIST)
            .bind(team.as_str())
            .bind(millis(words_since))
            .bind(millis(hygiene_since))
            .bind(EnvTarget::Production.as_str())
            .bind(Standing::Retired.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        listed(&all).map_err(unavailable)
    }

    /// The servers Weft made in `team`'s cloud accounts, asked apart from the rest: the list is shown without them where
    /// they cannot be read.
    pub async fn made_in_clouds(&self, team: &TeamId) -> Result<Vec<CloudServer>, CloudStoreError> {
        let (accounts, made): (Option<String>, Option<String>) = sqlx::query_as(MADE)
            .bind(team.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(clouds::unavailable)?;
        let accounts = rows(accounts.as_deref()).map_err(clouds::unavailable)?;
        let kinds = readable(accounts, kind_of);
        let mut made = readable(rows(made.as_deref()).map_err(clouds::unavailable)?, clouds::server);
        made.retain(|server| kinds.contains(&server.kind));
        Ok(made)
    }
}

fn listed(all: &Gathered) -> Result<ServerList, serde_json::Error> {
    let (
        servers,
        projects,
        placements,
        spreads,
        domains,
        last_off,
        moving,
        connections,
        words,
        hygiene,
        sending,
    ) = all;
    Ok(ServerList {
        servers: readable(rows::<ServerRow>(servers.as_deref())?, server_rows::record),
        projects: readable(&rows::<Map<String, Value>>(projects.as_deref())?, projects::project),
        placements: readable(rows::<PlacementRow>(placements.as_deref())?, pool::placed),
        spreads: readable(rows::<SpreadRow>(spreads.as_deref())?, spreads::read),
        domains: readable(rows(domains.as_deref())?, domains::owned),
        last_off: readable(rows::<MoveRow>(last_off.as_deref())?, moves::read),
        moving: readable(rows::<MoveRow>(moving.as_deref())?, moves::read),
        connections: readable(rows(connections.as_deref())?, shown),
        words: app_states::words(rows::<WordRow>(words.as_deref())?),
        hygiene: readable(rows(hygiene.as_deref())?, hygiene::report),
        sending: readable(rows(sending.as_deref())?, server_lines::id).into_iter().collect(),
    })
}

#[cfg(test)]
#[path = "server_list_tests.rs"]
pub(crate) mod tests;

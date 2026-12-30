//! What a server's claim looks at, in one statement however much its team has (decisions 0043 and 0265,
//! `crate::gathered`): all that its routing table is made of, and whether the queue has anything for a claim to do. The
//! table by itself is one statement too, with the same words.

use serde_json::{Map, Value};
use sqlx::Row as _;
use sqlx::postgres::PgRow;
use weft_domain::{EnvTarget, Job, ProjectId, Standing, TeamId, Timestamp};

use crate::app_states::{word_columns, word_order, word_rows};
use crate::bypass::bypass_columns;
use crate::clouds::cloud_server_columns;
use crate::deployments::{newest_routed, revision_columns};
use crate::edges::edge_columns;
use crate::figures::say_columns;
use crate::gathered::{gathered, gathered_by_name, ids_of_the_team, of_the_team, rows};
use crate::jobs::{job_columns, read_job, untold_before};
use crate::marketplace_list::services_and_links;
use crate::members::member_columns;
use crate::moves::{in_flight, move_columns};
use crate::networks::{network_columns, network_project_columns};
use crate::pool::placement_columns;
use crate::projects::project_columns;
use crate::published_names::published_name_columns;
use crate::server_list::last_off;
use crate::server_rows::server_columns;
use crate::share_links::{revoked_and_named, revoked_columns};
use crate::spreads::spread_columns;
use crate::{
    PgStores, RoutingOpeners, RoutingPlaces, RoutingServing, millis, readable, routing_openers,
    routing_places, routing_serving,
};

/// All that the routing tables of a team's servers are made of, as it stood at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingRead {
    pub places: RoutingPlaces,
    pub openers: RoutingOpeners,
    /// What each of the projects of `places` serves, in their order.
    pub serving: RoutingServing,
}

/// What the queue has for a claim of one of a team's servers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueLook {
    /// The team's jobs that wait (`JobQueue::waiting`), oldest first.
    pub waiting: Vec<Job>,
    /// Whether the team has a bucket connected.
    pub bucket: bool,
    /// Whether any team's job is one that `JobQueue::expire` or `JobQueue::untold` hands out: whichever server claims
    /// next carries it on, as its own may be gone.
    pub to_carry_on: bool,
}

impl QueueLook {
    /// Whether a claim may find something to do, for an agent that `runs` runs or one too old to. If not, it hands out
    /// nothing and changes nothing.
    #[must_use]
    pub fn may_give(&self, runs: bool) -> bool {
        self.to_carry_on || self.waiting.iter().any(|job| runs || !job.kind.is_run())
    }
}

/// Where the team's apps are, in the order of `routing_places::Gathered`.
macro_rules! places {
    () => {
        concat!(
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
            gathered!(
                placement_columns!(),
                concat!("placements WHERE ", of_the_team!()),
                "project, environment"
            ),
            ", ",
            gathered!(
                spread_columns!(),
                concat!("spreads WHERE ", of_the_team!()),
                "made_at, project, server"
            ),
            ", ",
            gathered!(move_columns!(), concat!("moves WHERE team = $1 AND ", in_flight!()), "booked_at, id"),
            ", ",
            last_off!("$3", "$4"),
            ", ",
            gathered!(server_columns!(), "servers WHERE team = $1", "id"),
            ", ",
            gathered!(edge_columns!(), "edges WHERE team = $1", "team"),
            ", ",
            gathered!(cloud_server_columns!(), "cloud_servers WHERE team = $1", "id"),
        )
    };
}

/// Who may open them, in the order of `routing_openers::Gathered`.
macro_rules! openers {
    () => {
        concat!(
            gathered!(
                revoked_columns!(),
                concat!("share_links WHERE ", of_the_team!(), " AND ", revoked_and_named!("$5")),
                "project, id"
            ),
            ", ",
            gathered!(
                bypass_columns!(),
                concat!("bypass_tokens WHERE ", of_the_team!()),
                "project, created_at, id"
            ),
            ", ",
            gathered!(member_columns!(), "members WHERE team = $1", "login COLLATE \"C\""),
            ", ",
            gathered!(network_columns!(), "networks WHERE team = $1", "name"),
            ", ",
            gathered!(network_project_columns!(), "network_projects WHERE team = $1", "network, project"),
        )
    };
}

/// What they serve, in the order of `routing_serving::Gathered`. The servers' words are thousands of rows, that only a
/// team with a spread has a use for. A production is what its alias names, never joined with the builds: it is served
/// though its build's row does not read back. Of a service neither its password nor its bucket's key is asked for.
macro_rules! serving {
    () => {
        concat!(
            gathered!(revision_columns!(), newest_routed!(ids_of_the_team!()), "seq DESC"),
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
            services_and_links!(),
            ", ",
            gathered!(
                "service, server",
                "marketplace_gone WHERE team = $1 AND server = ANY (ARRAY(SELECT id FROM servers WHERE team = $1))",
                "service COLLATE \"C\""
            ),
            ", ",
            gathered!(
                "service, connected_at, CASE WHEN own_bucket THEN (SELECT s.connected_at FROM storage_connections s \
                 WHERE team = $1) END",
                "marketplace_backup_config WHERE team = $1 AND service = ANY (ARRAY(\
                 SELECT id FROM marketplace_services WHERE team = $1 AND work IS NOT NULL))",
                "service COLLATE \"C\""
            ),
            ", ",
            gathered!(published_name_columns!(), "published_names WHERE team = $1", "name COLLATE \"C\""),
        )
    };
}

/// What a routing table is made of. The team is `$1`, its servers' words are those said since `$2`, `$3` is production,
/// `$4` a server that was removed, and a revoked link is named while it runs out after `$5`.
macro_rules! table {
    () => {
        concat!("SELECT ", places!(), ", ", openers!(), ", ", serving!())
    };
}

pub(crate) const TABLE: &str = table!();

/// The same with the queue at the time `$6`: the team's jobs that wait, whether a job of any team ran out of its last
/// attempt (`Lease::ran_out`), whether one ended by `$7` is untold, and whether the team has a bucket. The two of every
/// team are a yes or a no: nothing of another team's leaves the database.
pub(crate) const LOOK: &str = concat!(
    table!(),
    ", ",
    gathered_by_name!(
        concat!(job_columns!(), ", seq"),
        concat!(
            "jobs WHERE ",
            of_the_team!(),
            " AND state IN ('queued', 'leased') AND (state = 'queued' OR lease_until <= $6)"
        ),
        "o.seq"
    ),
    ", EXISTS (SELECT 1 FROM jobs WHERE state = 'leased' AND lease_until <= $6 AND attempts >= max_attempts) \
     OR EXISTS (SELECT 1 FROM jobs WHERE untold_since <= $7)",
    ", EXISTS (SELECT 1 FROM storage_connections WHERE team = $1)"
);

/// The times by which what a table is made of is read.
#[derive(Debug, Clone, Copy)]
pub struct RoutingSince {
    /// The servers' words on their apps are those said since.
    pub words: Timestamp,
    /// The revoked links named are those that run out after.
    pub links: Timestamp,
}

/// A row's columns, one after the other: there are more than a tuple has.
pub(crate) struct Texts<'a> {
    row: &'a PgRow,
    next: usize,
}

impl<'a> Texts<'a> {
    pub(crate) fn of(row: &'a PgRow) -> Self {
        Self { row, next: 0 }
    }

    pub(crate) fn next<T>(&mut self) -> Result<T, sqlx::Error>
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        let at = self.next;
        self.next += 1;
        self.row.try_get(at)
    }
}

impl PgStores {
    /// What the routing tables of `team`'s servers are made of. An edge that does not read back fails it.
    pub async fn routing_read(&self, team: &TeamId, since: RoutingSince) -> Result<RoutingRead, String> {
        let row = sqlx::query(TABLE)
            .bind(team.as_str())
            .bind(millis(since.words))
            .bind(EnvTarget::Production.as_str())
            .bind(Standing::Retired.as_str())
            .bind(millis(since.links))
            .fetch_one(&self.pool)
            .await
            .map_err(said)?;
        table(team, &mut Texts::of(&row))
    }

    /// The same, with what the queue has for a claim of one of its servers at `now`.
    pub async fn routing_look(
        &self,
        team: &TeamId,
        since: RoutingSince,
        now: Timestamp,
    ) -> Result<(RoutingRead, QueueLook), String> {
        let row = sqlx::query(LOOK)
            .bind(team.as_str())
            .bind(millis(since.words))
            .bind(EnvTarget::Production.as_str())
            .bind(Standing::Retired.as_str())
            .bind(millis(since.links))
            .bind(millis(now))
            .bind(untold_before(now))
            .fetch_one(&self.pool)
            .await
            .map_err(said)?;
        let mut texts = Texts::of(&row);
        let read = table(team, &mut texts)?;
        let queue = queue(&read.places, &mut texts, now)?;
        Ok((read, queue))
    }
}

fn table(team: &TeamId, texts: &mut Texts<'_>) -> Result<RoutingRead, String> {
    let places = routing_places::read(&routing_places::taken(texts).map_err(said)?).map_err(said)?;
    let openers = routing_openers::read(team, &routing_openers::taken(texts).map_err(said)?).map_err(said)?;
    let ids: Vec<ProjectId> = places.projects.iter().map(|project| project.id.clone()).collect();
    let serving = routing_serving::read(&ids, &routing_serving::taken(texts).map_err(said)?).map_err(said)?;
    Ok(RoutingRead { places, openers, serving })
}

fn queue(places: &RoutingPlaces, texts: &mut Texts<'_>, now: Timestamp) -> Result<QueueLook, String> {
    let waiting: Option<String> = texts.next().map_err(said)?;
    let waiting: Vec<Map<String, Value>> = rows(waiting.as_deref()).map_err(said)?;
    let mut waiting = readable(&waiting, read_job);
    // A claim asks for the jobs of the projects that read back.
    let ours = |job: &Job| places.projects.iter().any(|project| &project.id == job.kind.app().0);
    waiting.retain(|job| job.lease.claimable(now) && ours(job));
    let (to_carry_on, bucket) = (texts.next().map_err(said)?, texts.next().map_err(said)?);
    Ok(QueueLook { waiting, bucket, to_carry_on })
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "routing_look_tests.rs"]
pub(crate) mod tests;

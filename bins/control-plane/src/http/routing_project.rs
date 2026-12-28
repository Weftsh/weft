//! One project's routes on each of its team's servers, for what is asked about the project alone: where its links lead
//! (`router_links`), and which server is believed of its domains (`domains_tls`). They are those of the servers' own
//! routing tables, by `table_of`, the one place that decides them. Read in as many trips however many servers there are:
//! what the team's list of projects is made of, and what is routed of the project, a statement each (decision 0265), and
//! one more where a domain of the project points by address.

use std::collections::BTreeSet;

use weft_adapter_postgres::{ProjectList, ProjectMetrics};
use weft_contracts::{HostRoute, RoutingTable};
use weft_domain::{Project, ProjectSlug, ServerId, TeamId, Timestamp};
use weft_ports::Routed;

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_read::{TeamReading, lingering};
use super::routing_table::table_of;
use crate::state::{AppState, Stores};

/// What is routed of `team`'s project called `name`; nothing where it has none. It is read with the project's minutes
/// (`metrics.get`), of which none is asked for: the store by itself takes a trip more.
pub(super) async fn routed_of<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    name: &ProjectSlug,
) -> Result<ProjectMetrics, Failure> {
    let read = S::project_metrics(state, team, name, None, u64::MAX).await.map_err(unavailable)?;
    Ok(read.unwrap_or_default())
}

/// What a project's routes are made of. No more of a table can be had from it, as an agent's holds much that is not read
/// here.
#[derive(Debug)]
pub(super) struct ProjectReading {
    read: TeamReading,
    now: Timestamp,
}

impl ProjectReading {
    /// Of `project`, one of those of the team that was `listed`, and what `routed_of` read of it. One taken down has no
    /// routes (decision 0089).
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        listed: &ProjectList,
        project: &Project,
        ProjectMetrics { production, ready, .. }: ProjectMetrics,
    ) -> Result<Self, Failure> {
        let now = state.clock.now();
        let id = &project.id;
        if listed.takedowns.iter().any(|takedown| &takedown.project == id) {
            return Ok(Self { read: TeamReading::default(), now });
        }
        let own = S::domains_of(state, listed, id).await.map_err(unavailable)?;
        let domains: Vec<_> = own.into_iter().map(|domain| (domain, id.clone())).collect();
        // After the moves in flight, as for a whole table.
        let lingering = lingering(state, &domains, &listed.placements, &listed.servers).await?;
        let read = TeamReading {
            projects: vec![project.clone()],
            routed: vec![Routed { project: id.clone(), production, ready }],
            spreads: listed.spreads.clone(),
            placements: listed.placements.clone(),
            domains,
            moving: listed.moving.clone(),
            servers: listed.servers.clone(),
            lingering,
            freeze_previews_after: state.freeze_previews_after,
            platform: state.domains.platform.clone(),
            previews: state.domains.previews.clone(),
            ..TeamReading::default()
        };
        Ok(Self { read, now })
    }

    /// The project's routes for visitors in `server`'s table, but for what only that server's router needs of them: where
    /// their names are published, and which revisions run on the app's other servers. None while it is stopped.
    pub(super) fn routes_on(&self, server: &ServerId) -> Vec<HostRoute> {
        self.table(server).routes
    }

    /// The project's hosts that `server`'s table names: those of its routes there, or, while it is stopped, those that
    /// `server` would serve for it, whose certificates its router keeps.
    pub(super) fn hosts_on(&self, server: &ServerId) -> BTreeSet<String> {
        let RoutingTable { routes, stopped, .. } = self.table(server);
        let stopped = stopped.into_iter().flat_map(|of| of.hosts);
        routes.into_iter().map(|route| route.host).chain(stopped).collect()
    }

    fn table(&self, server: &ServerId) -> RoutingTable {
        table_of(&self.read, Some(server), self.now)
    }
}

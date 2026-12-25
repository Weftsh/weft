//! One project's routes on each of its team's servers, for what is asked about the project alone: where its links lead
//! (`router_links`), and which server is believed of its domains (`domains_tls`). They are those of the servers' own
//! routing tables, by `table_of`, the one place that decides them. Read in as many trips however many servers there are:
//! what the team's list of projects is made of, which comes in one statement (decision 0265), and two of the project.

use weft_adapter_postgres::ProjectList;
use weft_contracts::HostRoute;
use weft_domain::{Project, ServerId, Timestamp};
use weft_ports::DeploymentStore;

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_read::{TeamReading, lingering};
use super::routing_table::table_of;
use crate::state::{AppState, Stores};

/// What a project's routes are made of. No more of a table can be had from it, as an agent's holds much that is not read
/// here.
#[derive(Debug)]
pub(super) struct ProjectReading {
    read: TeamReading,
    now: Timestamp,
}

impl ProjectReading {
    /// Of `project`, one of those of the team that was `listed`. One taken down has no routes (decision 0089).
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        listed: &ProjectList,
        project: &Project,
    ) -> Result<Self, Failure> {
        let now = state.clock.now();
        let id = &project.id;
        if listed.takedowns.iter().any(|takedown| &takedown.project == id) {
            return Ok(Self { read: TeamReading::default(), now });
        }
        let own = S::domains_of(state, listed, id).await.map_err(unavailable)?;
        let domains: Vec<_> = own.into_iter().map(|domain| (domain, id.clone())).collect();
        // Neither waits for the other. Both come after the moves in flight, as for a whole table.
        let (routed, lingering) = tokio::join!(
            state.deployments.routed(std::slice::from_ref(id)),
            lingering(state, &domains, &listed.placements, &listed.servers)
        );
        let read = TeamReading {
            projects: vec![project.clone()],
            routed: routed.map_err(unavailable)?,
            spreads: listed.spreads.clone(),
            placements: listed.placements.clone(),
            domains,
            moving: listed.moving.clone(),
            servers: listed.servers.clone(),
            lingering: lingering?,
            freeze_previews_after: state.freeze_previews_after,
            platform: state.domains.platform.clone(),
            previews: state.domains.previews.clone(),
            ..TeamReading::default()
        };
        Ok(Self { read, now })
    }

    /// The project's routes for visitors in `server`'s table, but for what only that server's router needs of them: where
    /// their names are published, and which revisions run on the app's other servers.
    pub(super) fn routes_on(&self, server: &ServerId) -> Vec<HostRoute> {
        table_of(&self.read, Some(server), self.now).routes
    }
}

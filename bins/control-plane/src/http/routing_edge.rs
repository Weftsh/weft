//! A server's part in its team's edge, in its routing table (decision 0086). An edge server, holder or standby, is
//! given the edge address, for its agent to add to the server, and each of the team's hosts whose app runs on another
//! server, with that server's address, for its router to pass on. Every server of the team is given the edge
//! servers' addresses as forwarders, so its router believes the visitor's address they pass on.

use std::net::IpAddr;

use weft_contracts::{EdgePass, EdgeRole};
use weft_domain::{EnvTarget, Placement, ProjectId, ServerId, ServerRecord, TeamId};
use weft_ports::{EdgeStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The asking server's part in its team's edge.
#[derive(Debug, Default)]
pub(super) struct EdgeParts {
    /// The edge address, while the edge names the asking server.
    address: Option<IpAddr>,
    /// The team's servers, for the address of each that runs an app passed on.
    pub(super) records: Vec<ServerRecord>,
    /// The edge servers other than the asking one.
    forwarders: Vec<IpAddr>,
}

impl EdgeParts {
    /// What `asking` does in `team`'s edge, until its address is given back; nothing for a table no server asks for.
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
    ) -> Result<Self, Failure> {
        let Some(asking) = asking else { return Ok(Self::default()) };
        let Some(edge) = state.servers.edge(team).await.map_err(unavailable)? else {
            return Ok(Self::default());
        };
        let records = state.servers.list(team).await.map_err(unavailable)?;
        let address = |server: &ServerId| records.iter().find(|r| &r.id == server).and_then(|r| r.address);
        let forwarders = [&edge.holder, &edge.standby]
            .into_iter()
            .flatten()
            .filter(|s| *s != asking)
            .filter_map(address)
            .collect();
        let address = edge.names(asking).then_some(edge.address);
        Ok(Self { address, records, forwarders })
    }

    /// Whether the asking server is one of its team's edge servers.
    pub(super) const fn passes(&self) -> bool {
        self.address.is_some()
    }

    /// The asking server's role, with each host in `elsewhere` (with the app that serves it) passed on to the server
    /// that app is placed on, where that server said where it is; and `forwarders` with the edge servers among them.
    pub(super) fn role(
        self,
        elsewhere: &[(String, ProjectId, EnvTarget)],
        placements: &[Placement],
        mut forwarders: Vec<IpAddr>,
    ) -> (Option<EdgeRole>, Vec<IpAddr>) {
        forwarders.extend(self.forwarders.iter().copied());
        forwarders.sort();
        forwarders.dedup();
        let Some(address) = self.address else { return (None, forwarders) };
        let to = |project: &ProjectId, environment: EnvTarget| {
            let placed = placements.iter().find(|p| &p.project == project && p.environment == environment)?;
            self.records.iter().find(|r| r.id == placed.server).and_then(|r| r.address)
        };
        let mut passes: Vec<EdgePass> = elsewhere
            .iter()
            .filter_map(|(host, project, environment)| {
                to(project, *environment).map(|to| EdgePass { host: host.clone(), to })
            })
            .collect();
        passes.sort();
        passes.dedup();
        (Some(EdgeRole { address, passes }), forwarders)
    }
}

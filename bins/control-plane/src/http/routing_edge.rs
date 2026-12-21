//! A server's part in its team's edge, in its routing table (decision 0086). An edge server, holder or standby, is
//! given the edge address, for its agent to add to the server, and each of the team's hosts whose app runs on another
//! server, with that server's address, for its router to pass on. Every server of the team is given the edge
//! servers' addresses as forwarders, so its router believes the visitor's address they pass on. A production spread
//! across the team's servers is passed to each of them in turn (decision 0178, `routing_edge_spreads`).

use std::collections::BTreeMap;
use std::net::IpAddr;

use weft_contracts::{EdgePass, EdgeRole, HostRoute, RouteEnvironment};
use weft_domain::{EnvTarget, Placement, ProjectId, ServerId, ServerRecord, Spread, TeamId};
use weft_ports::{Clock, EdgeStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_edge_spreads::Serving;
use crate::state::{AppState, Stores};

/// The asking server's part in its team's edge.
#[derive(Debug, Default)]
pub(super) struct EdgeParts {
    /// The edge address, while the edge names the asking server.
    address: Option<IpAddr>,
    /// The team's edge address whenever edge mode is on (decision 0086 / 0210): every server's ACME
    /// `addresses` must include it, even when this server is neither holder nor standby.
    pub(super) team_address: Option<IpAddr>,
    /// The team's servers, for the address of each that runs an app passed on.
    pub(super) records: Vec<ServerRecord>,
    /// The edge servers other than the asking one.
    forwarders: Vec<IpAddr>,
    /// The asking server, while the edge names it.
    asking: Option<ServerId>,
    /// The servers serving each of the team's spread productions, for an edge server to pass on in turn.
    serving: Serving,
}

impl EdgeParts {
    /// What `asking` does in `team`'s edge, until its address is given back, with the team's productions placed by
    /// `placements` and spread by `spreads`; nothing for a table no server asks for.
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
        (placements, spreads): (&[Placement], &[Spread]),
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
        let team_address = Some(edge.address);
        let address = edge.names(asking).then_some(edge.address);
        let serving = match address {
            Some(_) => Serving::of(asking, &records, placements, spreads, state.clock.now()),
            None => Serving::default(),
        };
        let asking = address.map(|_| asking.clone());
        Ok(Self { address, team_address, records, forwarders, asking, serving })
    }

    /// Whether the asking server is one of its team's edge servers.
    pub(super) const fn passes(&self) -> bool {
        self.address.is_some()
    }

    /// The asking server's role, with each host in `elsewhere` (with the app that serves it) passed on to the server
    /// that app is placed on, where that server said where it is, or to each server serving it in turn for a spread
    /// production; and each of its own `routes` of a spread production's live build passed on in turn too, a turn
    /// answered here. And `forwarders` with the edge servers among them.
    pub(super) fn role(
        self,
        routes: &[HostRoute],
        elsewhere: &[(String, ProjectId, EnvTarget)],
        placements: &[Placement],
        mut forwarders: Vec<IpAddr>,
    ) -> (Option<EdgeRole>, Vec<IpAddr>) {
        forwarders.extend(self.forwarders.iter().copied());
        forwarders.sort();
        forwarders.dedup();
        let (Some(address), Some(asking)) = (self.address, self.asking.as_ref()) else {
            return (None, forwarders);
        };
        let to = |project: &ProjectId, environment: EnvTarget| {
            let placed = placements.iter().find(|p| &p.project == project && p.environment == environment)?;
            self.records.iter().find(|r| r.id == placed.server).and_then(|r| r.address)
        };
        let in_turn = |host: &str, project: &ProjectId| self.serving.pass(asking, host, project);
        let mut passes: Vec<EdgePass> = elsewhere
            .iter()
            .filter_map(|(host, project, environment)| {
                let spread =
                    (*environment == EnvTarget::Production).then(|| in_turn(host, project)).flatten();
                spread.or_else(|| to(project, *environment).map(|to| EdgePass::to(host.clone(), to)))
            })
            .collect();
        passes.extend(live(routes).filter_map(|(host, project)| in_turn(host, &project)));
        passes.sort();
        passes.dedup();
        (Some(EdgeRole { address, passes }), forwarders)
    }
}

/// Each of `routes` that serves its production's live build here, with its project: production's own names and
/// custom domains, and the preview name of production's branch. A route a move holds or forwards is left out.
fn live(routes: &[HostRoute]) -> impl Iterator<Item = (&str, ProjectId)> {
    let production = routes.iter().filter(|route| route.environment == RouteEnvironment::Production);
    let live: BTreeMap<&str, &str> =
        production.map(|route| (route.project.as_str(), route.revision.as_str())).collect();
    routes.iter().filter_map(move |route| {
        let serves =
            route.moving.is_none() && live.get(route.project.as_str()) == Some(&route.revision.as_str());
        Some((route.host.as_str(), ProjectId::parse(&route.project).ok().filter(|_| serves)?))
    })
}

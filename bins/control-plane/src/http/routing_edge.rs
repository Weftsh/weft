//! A server's part in its team's edge, in its routing table (decision 0086). Each server that may come to hold the edge
//! address (`weft_domain::edge::with_a_part`), and not the holder and the standby alone, is given the address, for its
//! agent to add to the server, and each of the team's hosts whose app runs on another server, with that server's address,
//! for its router to pass on: so it passes on every app from the first connection once the address reaches it, and until
//! the provider has moved the address away from it, whatever became of it meanwhile. Every
//! server of the team is given those servers as forwarders, so its router believes the visitor's address they pass on.
//! A production spread across the team's servers is passed to each of them in turn (decision 0178,
//! `routing_edge_spreads`). The visitors of an app that moves are led to the server it leaves until its move is led,
//! also from the server it moves to, which has no certificate for it yet (`specs/tla/MovedCertificates.tla`).

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

use weft_application::CloudError;
use weft_contracts::{EdgePass, EdgeRole, HostRoute, RouteEnvironment};
use weft_domain::edge::with_a_part;
use weft_domain::{EnvTarget, Placement, ProjectId, ServerId, ServerRecord, Spread, TeamId};
use weft_ports::{Clock, CloudStore, EdgeStore};

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_edge_spreads::Serving;
use crate::state::{AppState, Stores};

/// The asking server's part in its team's edge.
#[derive(Debug, Default)]
pub(super) struct EdgeParts {
    /// The edge address, while the asking server has a part in the edge.
    address: Option<IpAddr>,
    /// The team's edge address whenever edge mode is on (decision 0086 / 0210): every server's ACME
    /// `addresses` must include it, even when this server has no part in the edge.
    pub(super) team_address: Option<IpAddr>,
    /// The servers with a part in the edge, but for the asking one.
    forwarders: BTreeSet<ServerId>,
    /// The asking server, while it has a part in the edge.
    asking: Option<ServerId>,
    /// The servers serving each of the team's spread productions, for an edge server to pass on in turn.
    serving: Serving,
}

impl EdgeParts {
    /// What `asking` does in `team`'s edge, until its address is given back, with the team's productions placed by
    /// `placements`, as visitors are led to them, and spread by `spreads`; nothing for a table no server asks for.
    /// `records` are the team's servers, read before this reads its edge (`with_a_part` says why).
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
        records: &[ServerRecord],
        (placements, spreads): (&[Placement], &[Spread]),
    ) -> Result<Self, Failure> {
        let Some(asking) = asking else { return Ok(Self::default()) };
        let Some(edge) = state.servers.edge(team).await.map_err(unavailable)? else {
            return Ok(Self::default());
        };
        let made = state.clouds.servers(team).await.map_err(CloudError::from)?;
        let mut forwarders = with_a_part(&edge, records, &made);
        let team_address = Some(edge.address);
        let asking = forwarders.take(asking);
        let address = asking.as_ref().map(|_| edge.address);
        let serving = match &asking {
            Some(asking) => Serving::of(asking, records, placements, spreads, state.clock.now()),
            None => Serving::default(),
        };
        Ok(Self { address, team_address, forwarders, asking, serving })
    }

    /// Whether the asking server has a part in its team's edge.
    pub(super) const fn passes(&self) -> bool {
        self.address.is_some()
    }

    /// The asking server's role, with each host in `elsewhere` (with the app that serves it) passed on to the server
    /// that app is placed on, by `placements` as visitors are led to them, where that server said where it is, or to
    /// each server serving it in turn for a spread production; and each of its own `routes` of a spread production's
    /// live build passed on in turn too, a turn answered here. And `forwarders` with the edge's among them. `records`
    /// are the team's servers.
    pub(super) fn role(
        self,
        routes: &[HostRoute],
        elsewhere: &[(String, ProjectId, EnvTarget)],
        (placements, records): (&[Placement], &[ServerRecord]),
        mut forwarders: BTreeSet<ServerId>,
    ) -> (Option<EdgeRole>, BTreeSet<ServerId>) {
        forwarders.extend(self.forwarders.iter().cloned());
        let (Some(address), Some(asking)) = (self.address, self.asking.as_ref()) else {
            return (None, forwarders);
        };
        let to = |project: &ProjectId, environment: EnvTarget| {
            let placed = placements.iter().find(|p| &p.project == project && p.environment == environment)?;
            records.iter().find(|r| r.id == placed.server).and_then(|r| r.address)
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
        // A host of an app that is still to come here is led elsewhere already.
        let led: BTreeSet<&str> = elsewhere.iter().map(|(host, ..)| host.as_str()).collect();
        let here = live(routes).filter(|(host, _)| !led.contains(host));
        passes.extend(here.filter_map(|(host, project)| in_turn(host, &project)));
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

#[cfg(test)]
#[path = "routing_edge_tests.rs"]
mod tests;

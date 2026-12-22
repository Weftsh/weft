//! A moving app's routes in a server's routing table (decision 0071): each says the asking server's part in the
//! move, by its phase, so its agent and router act on it. A production that moved off a server with a custom domain
//! on that server's address is forwarded there, on that domain alone, for as long as the server is the team's.

use std::collections::BTreeMap;
use std::net::IpAddr;

use weft_application::pinned_among;
use weft_contracts::{HostRoute, RouteEnvironment, RouteMove};
use weft_domain::{
    CustomDomain, EnvTarget, MovePart, Placement, ProjectId, RevisionId, ServerId, ServerRecord, TeamId,
};
use weft_ports::{MoveStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The asking server's part in each of its team's apps that moves through it now, and the servers forwarding to it.
#[derive(Debug, Default)]
pub(super) struct Parts {
    parts: BTreeMap<(ProjectId, EnvTarget), RouteMove>,
    /// Each production that moved off the asking server and is forwarded on from it, with the domains forwarded.
    lingering: BTreeMap<ProjectId, (RouteMove, Vec<String>)>,
    /// The addresses of the servers that forward to the asking one, each through a move's forwarding window or for a
    /// custom domain on its address.
    pub(super) forwarders: Vec<IpAddr>,
    /// The team's servers, as read for the moves; none while no move touches the asking server.
    pub(super) records: Vec<ServerRecord>,
}

impl Parts {
    /// What `asking` does in each move of `team`'s that touches it, given its projects' `domains` and where they are
    /// placed; nothing for a table no server asks for. A server forwards to the target's address, so a target that
    /// never said where it is is forwarded to by none.
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
        domains: &[(CustomDomain, ProjectId)],
        placements: &[Placement],
    ) -> Result<Self, Failure> {
        let Some(asking) = asking else { return Ok(Self::default()) };
        let moving = state.servers.moving_in(team).await.map_err(unavailable)?;
        let mine: Vec<_> = moving.into_iter().filter(|m| m.touches(asking)).collect();
        let moving = state.moving(team);
        let pinned = pinned_among(domains, moving.published);
        let lingering = moving.lingering_among(&pinned, placements).await.map_err(unavailable)?;
        let lingering: Vec<_> =
            lingering.into_iter().filter(|l| &l.from == asking || &l.to == asking).collect();
        if mine.is_empty() && lingering.is_empty() {
            return Ok(Self::default());
        }
        let records = state.servers.list(team).await.map_err(unavailable)?;
        let address = |server: &ServerId| records.iter().find(|r| &r.id == server).and_then(|r| r.address);
        let mut parts = BTreeMap::new();
        let mut forwarders = Vec::new();
        let mut forwarded = BTreeMap::new();
        for lingers in lingering {
            if &lingers.to == asking {
                forwarders.extend(address(&lingers.from));
            } else if let Some(to) = address(&lingers.to) {
                let domains = lingers.domains.iter().map(ToString::to_string).collect();
                let part = RouteMove::Forwarding { id: lingers.id.to_string(), to };
                forwarded.insert(lingers.project, (part, domains));
            }
        }
        for moving in mine {
            if moving.forwards_to(asking)
                && let Some(from) = address(&moving.from)
            {
                forwarders.push(from);
            }
            let id = moving.id.to_string();
            let part = match moving.part_of(asking) {
                None => continue,
                Some(MovePart::Arriving) => RouteMove::Arriving { id },
                Some(MovePart::Leaving) => RouteMove::Leaving { id },
                Some(MovePart::Arrived) => RouteMove::Arrived { id },
                Some(MovePart::Forwarding) => {
                    let Some(to) = address(&moving.to) else { continue };
                    RouteMove::Forwarding { id, to }
                }
            };
            parts.insert((moving.project, moving.environment), part);
        }
        forwarders.sort();
        forwarders.dedup();
        Ok(Self { parts, lingering: forwarded, forwarders, records })
    }

    /// The routes the asking server forwards on for `project`'s production, `live`, once it has moved off it: one per
    /// custom domain on its address, and none while a move of it goes through the server now, whose part comes first.
    pub(super) fn forwarded(
        &self,
        project: &ProjectId,
        live: &RevisionId,
        freeze_after_seconds: Option<u64>,
    ) -> Vec<HostRoute> {
        let found =
            self.lingering.get(project).filter(|_| self.part(project, EnvTarget::Production).is_none());
        let Some((part, domains)) = found else { return Vec::new() };
        domains
            .iter()
            .map(|domain| HostRoute {
                host: domain.clone(),
                project: project.to_string(),
                revision: live.to_string(),
                environment: RouteEnvironment::Production,
                freeze_after_seconds,
                moving: Some(part.clone()),
                spread_from: None,
                servers: Vec::new(),
            })
            .collect()
    }

    /// The asking server's part in moving the app `project`'s `environment`, if it moves through it.
    pub(super) fn part(&self, project: &ProjectId, environment: EnvTarget) -> Option<&RouteMove> {
        self.parts.get(&(project.clone(), environment))
    }
}

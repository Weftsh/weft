//! A moving app's routes in a server's routing table (decision 0071): each says the asking server's part in the
//! move, by its phase, so its agent and router act on it. A production that moved off a server with a custom domain
//! on that server's address is forwarded there, on that domain alone, for as long as the server is the team's.

use std::collections::{BTreeMap, BTreeSet};

use weft_application::pinned_among;
use weft_contracts::{HostRoute, RouteEnvironment, RouteMove};
use weft_domain::moves::led::as_led;
use weft_domain::{
    CustomDomain, EnvTarget, Move, MovePart, Placement, ProjectId, RevisionId, ServerId, ServerRecord,
    Spread, TeamId,
};
use weft_ports::{MoveStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_memory::Memory;
use crate::state::{AppState, Stores};

/// The asking server's part in each of its team's apps that moves through it now, and the servers forwarding to it.
#[derive(Debug, Default)]
pub(super) struct Parts {
    parts: BTreeMap<(ProjectId, EnvTarget), RouteMove>,
    /// Each production that moved off the asking server and is forwarded on from it, with the domains forwarded.
    lingering: BTreeMap<ProjectId, (RouteMove, Vec<String>)>,
    /// The servers that forward to the asking one, or may before its next table: each through a move's forwarding
    /// window, or for a custom domain on its address.
    forwarders: BTreeSet<ServerId>,
    /// The team's servers, as read for the moves; none while no move touches the asking server.
    pub(super) records: Vec<ServerRecord>,
    /// Where the team's apps are placed, as visitors are led to them (`as_led`); none for a table no server asks for.
    pub(super) led: Vec<Placement>,
    /// The team's moves that are not over; none for a table no server asks for.
    pub(super) moving: Vec<Move>,
    /// Each app that moves to the asking server and is led to the one it leaves still, with that one.
    coming: BTreeMap<(ProjectId, EnvTarget), ServerId>,
    /// What the asking server sets aside for each app; nothing for a table no server asks for.
    pub(super) memory: Memory,
}

impl Parts {
    /// What `asking` does in each move of `team`'s that touches it, given its projects' `domains` and where they are
    /// placed and spread (`spreads`); nothing for a table no server asks for. A server forwards to the target's
    /// address, so a target that never said where it is is forwarded to by none.
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
        domains: &[(CustomDomain, ProjectId)],
        (placements, spreads): (&[Placement], &[Spread]),
    ) -> Result<Self, Failure> {
        let Some(asking) = asking else { return Ok(Self::default()) };
        let all = state.servers.moving_in(team).await.map_err(unavailable)?;
        let memory = Memory::on(asking, placements, spreads, &all);
        let led = as_led(placements.to_vec(), &all);
        let mine: Vec<_> = all.iter().filter(|m| m.touches(asking)).cloned().collect();
        let moving = state.moving(team);
        let pinned = pinned_among(domains, moving.published);
        let mut lingering = moving.lingering_among(&pinned, placements).await.map_err(unavailable)?;
        // Whoever forwards a production's domains follows it wherever it goes, by a table that says so before the one
        // there does, or after: so both ends of a move list them all through it, and a spread, which a failover makes
        // the home at any time, always (`specs/tla/SpreadMoves.tla`).
        lingering.retain(|l| {
            let production = |m: &Move| m.project == l.project && m.environment == EnvTarget::Production;
            let spread = |s: &Spread| s.project == l.project && &s.server == asking && s.phase.runs();
            [&l.from, &l.to].contains(&asking) || mine.iter().any(production) || spreads.iter().any(spread)
        });
        if mine.is_empty() && lingering.is_empty() {
            return Ok(Self { led, moving: all, memory, ..Self::default() });
        }
        let records = state.servers.list(team).await.map_err(unavailable)?;
        let address = |server: &ServerId| records.iter().find(|r| &r.id == server).and_then(|r| r.address);
        let mut parts = BTreeMap::new();
        let mut forwarders = BTreeSet::new();
        let mut forwarded = BTreeMap::new();
        for lingers in lingering {
            if &lingers.from != asking {
                forwarders.insert(lingers.from);
            } else if let Some(to) = address(&lingers.to) {
                let domains = lingers.domains.iter().map(ToString::to_string).collect();
                let part = RouteMove::Forwarding { id: lingers.id.to_string(), to };
                forwarded.insert(lingers.project, (part, domains));
            }
        }
        // A router with no key takes what the old server sends on here for a visitor's, and one of a release from
        // before keys would pass it back. Such a server leads nobody back.
        let keyed = records.iter().any(|r| &r.id == asking && r.router_key.is_some());
        let mut coming = BTreeMap::new();
        for moving in mine {
            if keyed && &moving.to == asking && (moving.phase.holds_room() || moving.waits_to_be_led()) {
                coming.insert((moving.project.clone(), moving.environment), moving.from.clone());
            }
            if moving.forwards_to(asking) {
                forwarders.insert(moving.from.clone());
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
        Ok(Self { parts, lingering: forwarded, forwarders, records, led, moving: all, coming, memory })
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
                memory_mb: None,
                servers: Vec::new(),
                published: Vec::new(),
            })
            .collect()
    }

    /// The asking server's part in moving the app `project`'s `environment`, if it moves through it.
    pub(super) fn part(&self, project: &ProjectId, environment: EnvTarget) -> Option<&RouteMove> {
        self.parts.get(&(project.clone(), environment))
    }

    /// Whether `project`'s `environment` moves here and its visitors are led to the server it leaves still.
    pub(super) fn comes(&self, project: &ProjectId, environment: EnvTarget) -> bool {
        self.coming.contains_key(&(project.clone(), environment))
    }

    /// The servers forwarding to the asking one, and those an app is still to come here from: each sends visitors, and
    /// an authority's challenge, on to here from the switch, which this table may not say yet, and a router refuses the
    /// channel to a key its table does not list (`specs/tla/MovedCertificates.tla`).
    pub(super) fn forwarding(&self) -> BTreeSet<ServerId> {
        self.forwarders.iter().chain(self.coming.values()).cloned().collect()
    }
}

//! A production spread across its team's servers, in a server's routing table (decision 0178): each route of one the
//! asking server runs as a spread names the app's home, so its agent runs the app's web processes alone; and each
//! route of a production it runs, home or spread, names the app's other serving servers, the home first, with the
//! revisions each one's agent last said run there, so a router whose own replicas are not up sends a visitor on, once,
//! to one that runs the routed revision. A starting or leaving spread is named running nothing: no router sends to
//! it, but each believes the visitors it sends on.

use std::collections::{BTreeMap, BTreeSet};

use weft_contracts::{HostRoute, RouteEnvironment, RouteMove, RouteServer};
use weft_domain::{
    Awake, EnvTarget, Placement, ProjectId, ServerApps, ServerId, ServerRecord, Spread, SpreadPhase,
    Standing, TeamId, Timestamp, failover,
};
use weft_ports::{AppStateStore, Clock, ServerStore, SpreadStore};

use super::agent::unavailable;
use super::app_states::FRESH_MS;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The asking server's part in each of its team's productions that spread.
#[derive(Debug, Default)]
pub(super) struct SpreadParts {
    /// The home of each production the asking server runs as a spread.
    from: BTreeMap<ProjectId, ServerId>,
    /// The other servers serving each production the asking server runs that spreads, the home first.
    servers: BTreeMap<ProjectId, Vec<RouteServer>>,
    /// The team's servers, as read for the spreads; none while no spread touches the asking server.
    pub(super) records: Vec<ServerRecord>,
}

/// The spreads of `team`'s projects that `open` names, for a table `asking` asks for; none for a table no server asks
/// for. A private project never spreads (decision 0167): were a spread of one left over, it would run nowhere but its
/// home.
pub(super) async fn team_spreads<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    asking: Option<&ServerId>,
    open: &[ProjectId],
) -> Result<Vec<Spread>, Failure> {
    if asking.is_none() {
        return Ok(Vec::new());
    }
    let mut spreads = state.servers.spreads_of(open).await.map_err(unavailable)?;
    spreads.retain(|spread| &spread.team == team);
    Ok(spreads)
}

impl SpreadParts {
    /// What `asking` does in each of `team`'s `spreads` (`team_spreads`) that it runs, with `placements` their homes.
    /// Nothing for a table no server asks for.
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
        placements: &[Placement],
        spreads: &[Spread],
    ) -> Result<Self, Failure> {
        let Some(asking) = asking else { return Ok(Self::default()) };
        let homes = touched(asking, placements, spreads);
        if homes.is_empty() {
            return Ok(Self::default());
        }
        let now = state.clock.now();
        let records = state.servers.list(team).await.map_err(unavailable)?;
        let since = Timestamp::from_millis(now.as_millis().saturating_sub(FRESH_MS));
        let words = state.app_states.read(team, since).await?;
        Ok(parted(asking, &homes, spreads, records, &words, now))
    }

    /// Whether the asking server runs `project`'s `environment` as a spread.
    pub(super) fn runs(&self, project: &ProjectId, environment: EnvTarget) -> bool {
        environment == EnvTarget::Production && self.from.contains_key(project)
    }

    /// Marks each of `routes` that serves a spread production's live build here, which its production route names:
    /// with the app's home where the asking server runs it as a spread, and with its other serving servers. A route
    /// this server forwards on, once the app has moved off it, is left as it is.
    pub(super) fn mark(&self, routes: &mut [HostRoute]) {
        if self.from.is_empty() && self.servers.is_empty() {
            return;
        }
        let live: BTreeMap<String, String> = routes
            .iter()
            .filter(|route| route.environment == RouteEnvironment::Production)
            .map(|route| (route.project.clone(), route.revision.clone()))
            .collect();
        for route in routes {
            let forwarded = matches!(route.moving, Some(RouteMove::Forwarding { .. }));
            let Ok(project) = ProjectId::parse(&route.project) else { continue };
            if forwarded || live.get(&route.project) != Some(&route.revision) {
                continue;
            }
            route.spread_from = self.from.get(&project).map(ToString::to_string);
            route.servers = self.servers.get(&project).cloned().unwrap_or_default();
        }
    }
}

/// The homes, among `placements`, of the productions that spread and that `asking` runs: as their home, or as a spread
/// starting, serving or leaving.
fn touched<'a>(asking: &ServerId, placements: &'a [Placement], spreads: &[Spread]) -> Vec<&'a Placement> {
    let runs_here = |project: &ProjectId| {
        spreads.iter().any(|s| &s.project == project && &s.server == asking && s.phase.runs())
    };
    placements
        .iter()
        .filter(|home| home.environment == EnvTarget::Production)
        .filter(|home| spreads.iter().any(|s| s.project == home.project))
        .filter(|home| &home.server == asking || runs_here(&home.project))
        .collect()
}

/// The parts of `asking` in the productions whose `homes` it touches: each spread's home, and each production's other
/// servers, the home first, then its serving spreads, oldest first, then those starting or leaving, named running
/// nothing so that no router sends to them, while the router of each believes the visitors they send on. A server
/// with no address is left out, as is one quiet as long as a failover waits, as Weft's names leave it out (decision
/// 0177); a serving server's revisions are those its agent last said run there, by `words`.
fn parted(
    asking: &ServerId,
    homes: &[&Placement],
    spreads: &[Spread],
    records: Vec<ServerRecord>,
    words: &[ServerApps],
    now: Timestamp,
) -> SpreadParts {
    let cutoff = failover::cutoff(now);
    let reached = |id: &ServerId| {
        let record = records.iter().find(|r| &r.id == id)?;
        let calling = record.standing != Standing::Retired && record.last_seen > cutoff;
        record.address.filter(|_| calling)
    };
    let mut parts = SpreadParts::default();
    for home in homes {
        if &home.server != asking {
            parts.from.insert(home.project.clone(), home.server.clone());
        }
        let of_app = |phase: fn(SpreadPhase) -> bool| {
            let spreads = spreads.iter().filter(move |s| s.project == home.project && phase(s.phase));
            // One that a failover made the home while the table was read is the home alone.
            spreads.map(|s| &s.server).filter(move |server| *server != &home.server)
        };
        let serving = of_app(|phase| phase == SpreadPhase::Serving).map(|server| (server, true));
        // One starting or leaving is named running nothing: never sent to, but believed about what it sends on.
        let sending =
            of_app(|phase| phase.runs() && phase != SpreadPhase::Serving).map(|server| (server, false));
        let others: Vec<RouteServer> = std::iter::once((&home.server, true))
            .chain(serving)
            .chain(sending)
            .filter(|(server, _)| *server != asking)
            .filter_map(|(server, serves)| {
                let address = reached(server)?;
                let runs = if serves { runs(words, server, &home.project) } else { Vec::new() };
                Some(RouteServer { id: server.to_string(), address, runs })
            })
            .collect();
        if !others.is_empty() {
            parts.servers.insert(home.project.clone(), others);
        }
    }
    parts.records = records;
    parts
}

/// The revisions of `project` that `server`'s agent last said run there, awake.
fn runs(words: &[ServerApps], server: &ServerId, project: &ProjectId) -> Vec<String> {
    let said = words.iter().filter(|word| &word.server == server).flat_map(|word| &word.apps);
    let running = said.filter(|app| &app.project == project && app.awake == Awake::Running);
    let revisions: BTreeSet<String> = running.map(|app| app.revision.clone()).collect();
    revisions.into_iter().collect()
}

#[cfg(test)]
#[path = "routing_spreads_tests.rs"]
mod tests;

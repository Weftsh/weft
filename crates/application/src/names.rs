//! Keeping Weft's names in DNS true (decision 0050): the zone worked out from where every team's apps run,
//! and the publisher brought to it, a name at a time.

use std::collections::{BTreeMap, BTreeSet};

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{
    Connection, EdgeRecord, EnvTarget, Move, MoveId, OurDomains, Placement, ProjectId, ServerId,
    ServerRecord, Spread, SpreadPhase, Standing, TeamId, Timestamp, Zone, ZoneChange, app_names, failover,
    moves::led::as_led, production_host, project_scope, spreads, wanted_zone, zone_changes, zone_name,
};
use weft_ports::{
    AbuseStore, AbuseStoreError, ChallengeStore, DeploymentStore, DeploymentStoreError, Dns, DnsError,
    EdgeStore, MoveStore, ProjectStore, ProjectStoreError, PublishedNameStore, Routed, ServerStore,
    ServerStoreError, SpreadStore,
};

use crate::challenges::{ChallengesPass, kept_challenges, publish_challenges};
use crate::names_held::{HeldBack, Whose};
use crate::names_recorded::ToRecord;
use crate::names_refused::{EdgeKept, Stayed};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NamesError {
    #[error("{0}")]
    Dns(#[from] DnsError),
    #[error("where apps run cannot be read right now: {0}")]
    Unavailable(String),
}

impl From<ProjectStoreError> for NamesError {
    fn from(error: ProjectStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<DeploymentStoreError> for NamesError {
    fn from(error: DeploymentStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ServerStoreError> for NamesError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<AbuseStoreError> for NamesError {
    fn from(error: AbuseStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// What one pass did: the names it changed, those it removed first and each in name order, and those the publisher
/// refused, each with why (a name its owner holds at the provider, say), which the next pass tries again; and what it
/// did to the values of DNS-01 challenges (decision 0101).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pass {
    pub changed: Vec<ZoneChange>,
    pub refused: Vec<(ZoneChange, DnsError)>,
    pub challenges: ChallengesPass,
    /// Whose rows do not read back, and why: the names that hang on them stay as they were, at the provider and in the
    /// store's record.
    pub held: BTreeMap<HeldBack, String>,
    /// The teams whose edge's address a refused name still leads to, and how many do: it is not recorded as left.
    pub edges_kept: BTreeMap<TeamId, EdgeKept>,
    /// The moves of which a refused name of the app still leads to the server they leave: not recorded as followed.
    pub moves_kept: BTreeSet<MoveId>,
    /// The leaving spreads of which one still leads to their server: not recorded as left.
    pub spreads_kept: BTreeSet<(ProjectId, ServerId)>,
    /// The zone it brought what is published to, but for the names it held back.
    pub wanted: Zone,
    /// The teams of the names whose record in the store it changed: their servers' routing tables say so (decision 0210).
    pub recorded: BTreeSet<TeamId>,
    /// The calls to the provider's API that listing what was published took.
    pub calls: u32,
}

/// The moves, the leaving spreads and the edges at whose address no name belongs, whose names no pass has yet recorded
/// as pointing where they should.
#[derive(Debug, Default, PartialEq, Eq)]
struct Unrecorded {
    led: Vec<Move>,
    leaving: Vec<(ProjectId, ServerId)>,
    edges: Vec<EdgeRecord>,
}

/// The zone as it should be, and what of each team and project it goes by, for `held_back`.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    zone: Zone,
    /// Whose each of its names is, those that lead nowhere among them.
    pub(crate) names: BTreeMap<String, Whose>,
    /// The address every name of a team with edge mode on points at.
    pub(crate) edges: BTreeMap<TeamId, IpAddr>,
    /// The production name of each project that serves nothing there.
    pub(crate) unserved: BTreeMap<String, Whose>,
    /// Where each server is that has said so, of the teams that have a name.
    pub(crate) servers: BTreeMap<ServerId, IpAddr>,
}

#[derive(Debug)]
pub struct Names<'a, P, D, S, N, A> {
    pub projects: &'a P,
    pub deployments: &'a D,
    pub servers: &'a S,
    pub dns: &'a N,
    /// The projects taken down, whose names the zone leaves out (decision 0089).
    pub abuse: &'a A,
    pub domains: OurDomains<'a>,
    /// Whether a private or local address may be published (`WEFT_DNS_PRIVATE_ADDRESSES`): for a control
    /// plane whose domains are only resolved inside one network.
    pub private: bool,
}

impl<P, D, S, N, A> Names<'_, P, D, S, N, A>
where
    P: ProjectStore,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore + EdgeStore + ChallengeStore + PublishedNameStore,
    N: Dns,
    A: AbuseStore,
{
    /// One pass: what is published is read first, then where apps run, and each name that differs is set or
    /// removed. What it changed, and what the publisher refused. The names to remove go first, a project taken down
    /// among them, so that they never wait on how many others are to be made. A pass that fails part way (the
    /// publisher cannot be reached) leaves the rest for the next, which
    /// reads what is published again rather than trusting what it did (`specs/tla/Names.tla`): another
    /// control plane may have changed it since.
    ///
    /// A pass that finishes records, for each move that was led before it read where apps run, that the app's names
    /// point at its new server from `now`: the leaving router's forwarding window runs from then (decision 0071). A
    /// move led during the pass waits for the next, as this one may have read it before and published the old server
    /// (`specs/tla/MovedCertificates.tla`). Nor is it recorded while a name of the app, one its process in the environment
    /// that moves serves, leads to the server it leaves, as the publisher refused to take it away from there
    /// (`crate::names_refused`): the next pass tries again, for as long as it takes. No other refused name holds it back.
    ///
    /// It records the same for each spread that was leaving before it read where apps run (decision 0178): its
    /// server is out of the names from `now`, and the spread may go once a leaving window has run from then. A refused name
    /// of the production holds it back in the same way. And for each edge at whose address no name belonged before that,
    /// as it was turned off or held by no server, and which has not changed since: the address is given back, and the last
    /// server that carried it destroyed, only once no name leads there. So it is not recorded where the publisher refused
    /// to take a name away from that address, whosever name it is.
    ///
    /// A name that hangs on a row that does not read back stays where it is, and holds back no other (`held_back`). None of
    /// the three is recorded where one of the names it is about was held back: the app's in the environment that moves, the
    /// production's that is spread, any of the edge's team. The old server or the address would be let go while that name
    /// still leads there.
    ///
    /// Last, it brings the store's record of where each name is published to what it found or wrote at the provider, with
    /// no record of a name refused and that of one held back as it was, and writes nothing where that is what the record
    /// says already (decision 0210, `specs/tla/CertificateOrders.tla`). Nothing after it can fail, so whoever is told of
    /// the pass hears whose record it changed.
    ///
    /// The values of DNS-01 challenges go first, since a router waits on them: what is published is read, then
    /// what servers keep, and each value brought in or taken out on its own (`crate::challenges`).
    pub async fn reconcile(&self, now: Timestamp) -> Result<Pass, NamesError> {
        let published = self.dns.listed().await?;
        let challenges = publish_challenges(self.dns, self.servers, published.challenges, now).await?;
        let unrecorded = self.to_record().await?;
        let wanted = self.wanted_by_team(now).await?;
        let mut pass = Pass { challenges, calls: published.calls, ..Pass::default() };
        let changes = zone_changes(&published.names, &wanted.zone, self.domains);
        let held = self.held_back(&changes, &wanted).await?;
        let free = changes.iter().filter(|change| !held.names.contains(change.name.as_str())).cloned();
        let (removed, set): (Vec<_>, Vec<_>) = free.partition(ZoneChange::removes);
        for change in removed.into_iter().chain(set) {
            match self.dns.publish(&change.name, &change.addresses).await {
                Ok(()) => pass.changed.push(change),
                // One name refused (its owner holds it at the provider) holds back no other.
                Err(refused @ DnsError::Refused(_)) => pass.refused.push((change, refused)),
                // A provider that cannot be reached will not take the next name either.
                Err(down @ (DnsError::Unavailable(_) | DnsError::Limited { .. })) => return Err(down.into()),
            }
        }
        let stayed = Stayed { refused: &pass.refused, listed: &published.names, wanted: &wanted };
        for led in unrecorded.led.iter().filter(|led| !held.any_of_app(&led.project, led.environment)) {
            if stayed.app_at(&led.project, led.environment, &led.from) {
                pass.moves_kept.insert(led.id.clone());
                continue;
            }
            self.servers.names_moved(&led.id, now).await?; // conditional-write-dropped: already stamped, or the move ended; the next pass reads again
        }
        let leaving = unrecorded.leaving.iter();
        for (project, server) in leaving.filter(|(of, _)| !held.any_of_app(of, EnvTarget::Production)) {
            if stayed.app_at(project, EnvTarget::Production, server) {
                pass.spreads_kept.insert((project.clone(), server.clone()));
                continue;
            }
            self.servers.names_left(project, server, now).await?; // conditional-write-dropped: already stamped, or the spread moved on; the next pass reads again
        }
        pass.edges_kept = stayed.edges(&unrecorded.edges);
        let left = |edge: &&EdgeRecord| !held.any_of(&edge.team) && !pass.edges_kept.contains_key(&edge.team);
        for edge in unrecorded.edges.iter().filter(left) {
            self.servers.edge_names_left(edge, now).await?; // conditional-write-dropped: already stamped, or the edge moved on; the next pass reads again
        }
        let refused = pass.refused.iter().map(|(change, _)| change.name.as_str()).collect();
        let recorded = self.servers.published_names().await?;
        let to = ToRecord::between(recorded, &wanted.zone, &wanted.names, &refused, &held.names);
        if !to.teams.is_empty() {
            self.servers.record_published(&to.kept, &to.gone).await?;
        }
        pass.recorded = to.teams;
        pass.held = held.why;
        pass.wanted = wanted.zone;
        Ok(pass)
    }

    /// Whether a pass now would find what `last` left, by the stores alone: no name to point elsewhere, no
    /// challenge's value to bring in or take away, nothing to record but what `last` kept for a refused name. Most of
    /// what changes for a team moves no name (a job its app reports, a build that starts), and asking the provider
    /// for all it holds after each would spend what it allows. What someone else changed at the provider is not seen
    /// here: that is for the pass every so often. A pass that held a name back has left something, whatever the
    /// stores say now.
    pub async fn settled(&self, last: &Pass, now: Timestamp) -> Result<bool, NamesError> {
        if !last.held.is_empty() {
            return Ok(false);
        }
        let kept = kept_challenges(self.servers, now).await?;
        let mut unrecorded = self.to_record().await?;
        // Kept for a name that is tried again by the pass every so often, and by no other for this alone.
        unrecorded.led.retain(|led| !last.moves_kept.contains(&led.id));
        unrecorded.leaving.retain(|spread| !last.spreads_kept.contains(spread));
        unrecorded.edges.retain(|edge| !last.edges_kept.get(&edge.team).is_some_and(|kept| kept.is(edge)));
        Ok(unrecorded == Unrecorded::default()
            && kept == last.challenges.published
            && self.wanted(now).await? == last.wanted)
    }

    async fn to_record(&self) -> Result<Unrecorded, NamesError> {
        let led: Vec<Move> = self
            .servers
            .moving()
            .await?
            .into_iter()
            .filter(|m| m.led_at.is_some() && m.names_at.is_none())
            .collect();
        let leaving: Vec<(ProjectId, ServerId)> = self
            .servers
            .spreads()
            .await?
            .into_iter()
            .filter(|s| s.phase == SpreadPhase::Leaving && s.left_at.is_none())
            .map(|s| (s.project, s.server))
            .collect();
        let edges = self.servers.edges().await?.into_iter();
        let edges = edges.filter(|edge| !edge.has_names() && edge.names_left.is_none()).collect();
        Ok(Unrecorded { led, leaving, edges })
    }

    /// The zone as it should be: every project's names on our domains (production while something is live, each
    /// branch's newest ready build), each pointing where the routing table sends it: where the app whose process
    /// serves it is placed (a build of the production branch is production's). An app placed on a server points at
    /// that server, or, until its move there is led, at the one it leaves (decision 0071); one placed nowhere yet is
    /// routed by every server of its team, and points at each of them that is online. A production spread across
    /// servers points at its home and each spread serving it (decision 0178), but for any whose agent has been quiet
    /// as long as a failover waits, and at its home alone when every one of them is. A retired server, or one that
    /// never said where it is, is pointed at by nothing. While a team's edge mode is on, every name of the team
    /// points at its edge address alone (decision 0086), which its edge servers pass on to wherever the app runs; but
    /// while no server can hold the address, it leads nowhere, and each name points at its server again until one
    /// can.
    ///
    /// A project taken down has no names at all (decision 0089): worked out afresh on every pass, so a pass that read
    /// before the takedown and published after it is put right by the next (`specs/tla/Takedown.tla`). Nor has a
    /// private one, which answers only calls from inside its networks (decision 0167).
    pub async fn wanted(&self, now: Timestamp) -> Result<Zone, NamesError> {
        Ok(self.wanted_by_team(now).await?.zone)
    }

    /// The zone as it should be, and what it goes by. Each read is one for every team and project.
    async fn wanted_by_team(&self, now: Timestamp) -> Result<Wanted, NamesError> {
        let down: BTreeSet<ProjectId> =
            self.abuse.taken_down().await?.into_iter().map(|t| t.project).collect();
        let mut projects = self.projects.all().await?;
        projects.retain(|project| !down.contains(&project.id) && !project.access.private);
        let mut servers: BTreeMap<TeamId, Vec<ServerRecord>> = BTreeMap::new();
        let teams: BTreeSet<&TeamId> = projects.iter().map(|project| &project.team).collect();
        let teams: Vec<TeamId> = teams.into_iter().cloned().collect();
        for server in self.servers.list_of(&teams).await? {
            servers.entry(server.team.clone()).or_default().push(server);
        }
        let edges = self.servers.edges().await?.into_iter().filter(EdgeRecord::has_names);
        let addressed =
            servers.values().flatten().filter_map(|server| Some((server.id.clone(), server.address?)));
        let mut wanted = Wanted {
            edges: edges.map(|edge| (edge.team, edge.address)).collect(),
            servers: addressed.collect(),
            ..Wanted::default()
        };
        // In this order, as a routing table reads them: a failover between the two names the app's one live server twice,
        // where the other way round it would name none but the server that failed (`specs/tla/SpreadTable.tla`).
        let spreads = self.servers.spreads().await?;
        // The moves last: an app read on its new server then always comes with a move that has switched.
        let placements = self.servers.placements().await?;
        let placements = as_led(placements, &self.servers.moving().await?);
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let mut routed: BTreeMap<ProjectId, Routed> =
            self.deployments.routed(&ids).await?.into_iter().map(|of| (of.project.clone(), of)).collect();
        let mut names = Vec::new();
        for project in &projects {
            let Some(Routed { production, ready, .. }) = routed.remove(&project.id) else { continue };
            let whose = |runs_as| Whose { team: project.team.clone(), project: project.id.clone(), runs_as };
            if production.is_none() {
                let host = production_host(&project.name, &project_scope(&project.id), self.domains.platform);
                wanted.unserved.insert(zone_name(&host), whose(EnvTarget::Production));
            }
            let team = servers.get(&project.team).map_or(&[][..], Vec::as_slice);
            for name in app_names(&project.name, &project.id, production.as_ref(), &ready, self.domains) {
                let at = match wanted.edges.get(&project.team) {
                    Some(edge) => BTreeSet::from([*edge]),
                    None => named_at(team, &placements, &spreads, &project.id, name.runs_as, now),
                };
                wanted.names.insert(zone_name(&name.host), whose(name.runs_as));
                names.push((name.host, at));
            }
        }
        wanted.zone = wanted_zone(names, self.domains, self.private);
        Ok(wanted)
    }
}

/// Where the app (`project` in `environment`) is reached: its server's address, or, placed nowhere, the
/// addresses of its team's online servers.
pub(crate) fn addresses(
    team: &[ServerRecord],
    placements: &[Placement],
    project: &ProjectId,
    environment: EnvTarget,
    now: Timestamp,
) -> BTreeSet<IpAddr> {
    let placed: Option<&ServerId> =
        placements.iter().find(|p| &p.project == project && p.environment == environment).map(|p| &p.server);
    team.iter()
        .filter(|server| server.standing != Standing::Retired)
        .filter(|server| match placed {
            Some(placed) => &server.id == placed,
            None => server.connection(now) == Connection::Online,
        })
        .filter_map(|server| server.address)
        .collect()
}

/// Where the app's name points: for a production placed on its home, the home and each spread serving it whose agent
/// is calling (not quiet as long as a failover waits), or the home alone when none is; otherwise `addresses`.
fn named_at(
    team: &[ServerRecord],
    placements: &[Placement],
    all: &[Spread],
    project: &ProjectId,
    environment: EnvTarget,
    now: Timestamp,
) -> BTreeSet<IpAddr> {
    let home = placements.iter().find(|p| {
        &p.project == project && p.environment == environment && environment == EnvTarget::Production
    });
    let Some(home) = home else { return addresses(team, placements, project, environment, now) };
    let serving = spreads::serving(home, all);
    let cutoff = failover::cutoff(now);
    let calling: BTreeSet<IpAddr> = team
        .iter()
        .filter(|server| server.standing != Standing::Retired && serving.contains(&server.id))
        .filter(|server| server.last_seen > cutoff)
        .filter_map(|server| server.address)
        .collect();
    if calling.is_empty() { addresses(team, placements, project, environment, now) } else { calling }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;

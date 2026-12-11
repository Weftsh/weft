//! A production spread across its team's servers (decision 0178), at its team's edge (decision 0086): the edge
//! address reaches the holder for every app of the team's, so an edge server passes each host of a spread production
//! to every server serving it in turn, answering its own turn where it serves it, so the spread shares the edge's
//! visitors as it shares those its names send. The servers are those the app's names list: its home and each serving
//! spread whose agent is calling, not quiet as long as a failover waits (decision 0177). An edge server running a spread
//! still starting, or already leaving, passes every visitor on to them and answers none, as no name or router sends to
//! such a spread. Only an edge server whose agent takes spreads is given these turns; an older one passes each host to
//! the app's home alone, as before.

use std::collections::BTreeMap;
use std::net::IpAddr;

use weft_contracts::EdgePass;
use weft_domain::{
    EnvTarget, Placement, ProjectId, ServerId, ServerRecord, Spread, Standing, Timestamp, failover, spreads,
};

/// The servers serving each of the team's spread productions, the home first, each with its address.
#[derive(Debug, Default)]
pub(super) struct Serving(BTreeMap<ProjectId, Vec<(ServerId, IpAddr)>>);

impl Serving {
    /// For the edge server `asking` among the team's `records`: each production placed in `placements` that serves on
    /// one of `spreads` too, or that `asking` runs a spread of, with the servers serving it whose agents are calling.
    /// None for an edge server whose agent does not take spreads.
    pub(super) fn of(
        asking: &ServerId,
        records: &[ServerRecord],
        placements: &[Placement],
        spreads: &[Spread],
        now: Timestamp,
    ) -> Self {
        if !records.iter().any(|r| &r.id == asking && r.takes_spreads) {
            return Self::default();
        }
        let cutoff = failover::cutoff(now);
        let calling = |id: &ServerId| {
            let record = records.iter().find(|r| &r.id == id)?;
            record.address.filter(|_| record.standing != Standing::Retired && record.last_seen > cutoff)
        };
        let mut serving = BTreeMap::new();
        for home in placements.iter().filter(|p| p.environment == EnvTarget::Production) {
            let on = spreads::serving(home, spreads);
            let runs_here =
                spreads.iter().any(|s| s.project == home.project && &s.server == asking && s.phase.runs());
            if on.len() < 2 && !runs_here {
                continue;
            }
            let ordered = std::iter::once(&home.server).chain(on.iter().filter(|id| **id != home.server));
            let servers: Vec<(ServerId, IpAddr)> =
                ordered.filter_map(|id| Some((id.clone(), calling(id)?))).collect();
            if !servers.is_empty() {
                serving.insert(home.project.clone(), servers);
            }
        }
        Self(serving)
    }

    /// The pass of `host`, one of `project`'s production's, from the edge server `asking`: to each other server
    /// serving it in turn, answered here on a turn of its own where `asking` serves it too, and never where its spread
    /// there only starts or leaves. None where no other server serves it, or `project` does not spread.
    pub(super) fn pass(&self, asking: &ServerId, host: &str, project: &ProjectId) -> Option<EdgePass> {
        let servers = self.0.get(project)?;
        let here = servers.iter().any(|(id, _)| id == asking);
        let mut others = servers.iter().filter(|(id, _)| id != asking).map(|(_, address)| *address);
        let to = others.next()?;
        Some(EdgePass { host: host.to_owned(), to, also: others.collect(), here })
    }
}

#[cfg(test)]
#[path = "routing_edge_spreads_tests.rs"]
mod tests;

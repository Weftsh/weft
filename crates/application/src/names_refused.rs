//! Where the names lead whose change the provider refused: where they did. An edge's address is let go only once none of
//! Weft's names leads there (`specs/tla/EdgeGivenBack.tla`), whosever name it is; the server that a move or a spread
//! leaves, only once none of the app's does (`specs/tla/MovedCertificates.tla`).

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;
use std::collections::BTreeMap;

use weft_domain::{EdgeRecord, EnvTarget, ProjectId, ServerId, TeamId, Zone, ZoneChange};
use weft_ports::DnsError;

use crate::names::Wanted;

/// An edge a pass did not record as left, for the names at its address whose change the provider refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeKept {
    /// How many names those are.
    pub names: usize,
    /// The edge as the pass read it (`EdgeRecord::revision`).
    pub revision: u64,
}

impl EdgeKept {
    /// Whether it is `edge` as it stands that was kept, and not as it was before a change of it.
    pub(crate) fn is(&self, edge: &EdgeRecord) -> bool {
        self.revision == edge.revision
    }
}

/// The names a pass left where they led, as the provider refused to change them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stayed<'a> {
    pub(crate) refused: &'a [(ZoneChange, DnsError)],
    /// What the provider listed as the pass began.
    pub(crate) listed: &'a Zone,
    pub(crate) wanted: &'a Wanted,
}

impl<'a> Stayed<'a> {
    /// Those at `address` still: listed there, and their change would have taken them away. A name that is not listed,
    /// its owner's own record, leads nowhere of Weft's.
    fn at(self, address: &IpAddr) -> impl Iterator<Item = &'a str> {
        let there = move |change: &&ZoneChange| {
            self.listed.get(&change.name).is_some_and(|at| at.contains(address))
                && !change.addresses.contains(address)
        };
        self.refused.iter().map(|(change, _)| change).filter(there).map(|change| change.name.as_str())
    }

    /// Which of `edges` have a name at their address still, by team.
    pub(crate) fn edges(self, edges: &[EdgeRecord]) -> BTreeMap<TeamId, EdgeKept> {
        let counted = edges.iter().map(|edge| (edge, self.at(&edge.address).count()));
        let kept = counted.filter(|(_, names)| *names > 0);
        kept.map(|(edge, names)| (edge.team.clone(), EdgeKept { names, revision: edge.revision })).collect()
    }

    /// Whether a name of the app (`project` in `environment`) is at `server` still, which the app leaves. A name that no
    /// app's process serves any more, a removed branch's say, is no app's. No name leads to a server that never said its
    /// address.
    pub(crate) fn app_at(self, project: &ProjectId, environment: EnvTarget, server: &ServerId) -> bool {
        let its = |name| {
            let whose = self.wanted.names.get(name);
            whose.is_some_and(|whose| &whose.project == project && whose.runs_as == environment)
        };
        self.wanted.servers.get(server).is_some_and(|address| self.at(address).any(its))
    }
}

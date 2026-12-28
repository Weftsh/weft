//! Where the names lead whose change the provider refused: where they did. An edge's address is let go only once none of
//! Weft's names leads there (`specs/tla/EdgeGivenBack.tla`), whosever name it is.

use std::collections::BTreeMap;

use weft_domain::{EdgeRecord, TeamId, Zone, ZoneChange};
use weft_ports::DnsError;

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

/// Which of `edges` have a name at their address still, by team: one `listed` there as the pass began, and whose `refused`
/// change would have taken it away. A name that is not listed, its owner's own record, leads nowhere of Weft's.
pub(crate) fn kept(
    edges: &[EdgeRecord],
    refused: &[(ZoneChange, DnsError)],
    listed: &Zone,
) -> BTreeMap<TeamId, EdgeKept> {
    let at = |edge: &EdgeRecord| {
        let there = |change: &ZoneChange| {
            listed.get(&change.name).is_some_and(|at| at.contains(&edge.address))
                && !change.addresses.contains(&edge.address)
        };
        refused.iter().filter(|(change, _)| there(change)).count()
    };
    let counted = edges.iter().map(|edge| (edge, at(edge))).filter(|(_, names)| *names > 0);
    counted.map(|(edge, names)| (edge.team.clone(), EdgeKept { names, revision: edge.revision })).collect()
}

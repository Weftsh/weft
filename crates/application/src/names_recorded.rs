//! What a names pass leaves in the store of where Weft's names are published (decision 0210,
//! `specs/tla/CertificateOrders.tla`): what it found or wrote at the provider, also when it changed nothing there, as the
//! control plane that published a name may have died before it recorded it.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;
use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{TeamId, Zone};
use weft_ports::PublishedName;

/// What brings the record to where the names are.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ToRecord {
    pub(crate) kept: Vec<PublishedName>,
    pub(crate) gone: Vec<(TeamId, String)>,
    /// Whose names those are: the servers of each read their routing table again.
    pub(crate) teams: BTreeSet<TeamId>,
}

impl ToRecord {
    /// From `recorded` to the names of `zone`, each its team's by `teams`, but for those `refused`: of one its owner
    /// holds at the provider, Weft does not know where it leads.
    pub(crate) fn between(
        recorded: Vec<PublishedName>,
        zone: &Zone,
        teams: &BTreeMap<String, TeamId>,
        refused: &BTreeSet<&str>,
    ) -> Self {
        let mut recorded: BTreeMap<(TeamId, String), BTreeSet<IpAddr>> =
            recorded.into_iter().map(|kept| ((kept.team, kept.name), kept.addresses)).collect();
        let mut to = Self::default();
        for (name, addresses) in zone.iter().filter(|(name, _)| !refused.contains(name.as_str())) {
            let Some(team) = teams.get(name) else { continue };
            let (name, team, addresses) = (name.clone(), team.clone(), addresses.clone());
            if recorded.remove(&(team.clone(), name.clone())).as_ref() != Some(&addresses) {
                to.kept.push(PublishedName { name, team, addresses });
            }
        }
        to.gone = recorded.into_keys().collect();
        let gone = to.gone.iter().map(|(team, _)| team);
        to.teams = to.kept.iter().map(|kept| &kept.team).chain(gone).cloned().collect();
        to
    }
}

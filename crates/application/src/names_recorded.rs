//! What a names pass leaves in the store of where Weft's names are published (decision 0210,
//! `specs/tla/CertificateOrders.tla`): what it found or wrote at the provider, also when it changed nothing there, as the
//! control plane that published a name may have died before it recorded it.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;
use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{TeamId, Zone};
use weft_ports::PublishedName;

use crate::names_held::Whose;

/// What brings the record to where the names are.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ToRecord {
    pub(crate) kept: Vec<PublishedName>,
    pub(crate) gone: Vec<(TeamId, String)>,
    /// Whose names those are: the servers of each read their routing table again.
    pub(crate) teams: BTreeSet<TeamId>,
}

impl ToRecord {
    /// From `recorded` to the names of `zone`, each its team's by `names`, but for those `refused`: of one its owner
    /// holds at the provider, Weft does not know where it leads. What is recorded of one `held` back stays as it is.
    pub(crate) fn between(
        recorded: Vec<PublishedName>,
        zone: &Zone,
        names: &BTreeMap<String, Whose>,
        refused: &BTreeSet<&str>,
        held: &BTreeSet<&str>,
    ) -> Self {
        let mut recorded: BTreeMap<(TeamId, String), BTreeSet<IpAddr>> =
            recorded.into_iter().map(|kept| ((kept.team, kept.name), kept.addresses)).collect();
        recorded.retain(|(_, name), _| !held.contains(name.as_str()));
        let mut to = Self::default();
        let known = |name: &str| !refused.contains(name) && !held.contains(name);
        for (name, addresses) in zone.iter().filter(|(name, _)| known(name)) {
            let Some(Whose { team, .. }) = names.get(name) else { continue };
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

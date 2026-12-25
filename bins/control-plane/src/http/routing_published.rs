//! Where Weft has published its own names, in a server's routing table (decision 0210,
//! `specs/tla/CertificateOrders.tla`): each route of a name the last names pass left at the DNS provider carries its
//! addresses, read from the store, so every control plane on it says the same, one just started included.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::atomic::Ordering;

use weft_contracts::HostRoute;
use weft_domain::{TeamId, zone_name};
use weft_ports::PublishedNameStore;

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The addresses each name of a team was published with, by the name.
pub(super) type Published = BTreeMap<String, BTreeSet<IpAddr>>;

/// Where `team`'s names are published. Nothing is read where no publisher is configured: a record left from when one was
/// says nothing of today.
pub(super) async fn published<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<Published, Failure> {
    if !state.names_published.load(Ordering::Relaxed) {
        return Ok(Published::new());
    }
    let recorded = state.servers.published_names_of(team).await.map_err(unavailable)?;
    Ok(recorded.into_iter().map(|kept| (kept.name, kept.addresses)).collect())
}

/// Marks each of a team's `routes` for visitors whose host is among its `published` names with its addresses. A private
/// project's routes are not for this, whatever a record a pass has yet to take away says.
pub(super) fn mark_published(published: &Published, routes: &mut [HostRoute]) {
    for route in routes {
        if let Some(addresses) = published.get(&zone_name(&route.host)) {
            route.published = addresses.iter().copied().collect();
        }
    }
}

#[cfg(test)]
#[path = "routing_published_tests.rs"]
mod tests;

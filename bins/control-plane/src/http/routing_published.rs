//! Where Weft has published its own names, in a server's routing table (decision 0210,
//! `specs/tla/CertificateOrders.tla`): each route of a name the last names pass left at the DNS provider carries its
//! addresses, read from the store, so every control plane on it says the same, one just started included.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use weft_contracts::HostRoute;
use weft_domain::{TeamId, zone_name};
use weft_ports::PublishedNameStore;

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Marks each of `team`'s `routes` for visitors whose host is recorded as published with its addresses. Nothing is read
/// or marked where no publisher is configured: a record left from when one was says nothing of today. A private project's
/// routes are not for this, whatever a record a pass has yet to take away says.
pub(super) async fn mark_published<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    routes: &mut [HostRoute],
) -> Result<(), Failure> {
    if !state.names_published.load(Ordering::Relaxed) {
        return Ok(());
    }
    let recorded = state.servers.published_names_of(team).await.map_err(unavailable)?;
    let recorded: BTreeMap<_, _> = recorded.into_iter().map(|kept| (kept.name, kept.addresses)).collect();
    for route in routes {
        if let Some(addresses) = recorded.get(&zone_name(&route.host)) {
            route.published = addresses.iter().copied().collect();
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "routing_published_tests.rs"]
mod tests;

//! What keeps each of a project's domains without a certificate, as the servers running its production say it (decision
//! 0210): the router's own wait or the authority's refusal, which says more than the control plane's look at HTTPS
//! from outside. A server is believed only of the hosts its own routing table names, so one that runs nothing of a
//! project, or only its previews, says nothing of its domains. A host a certificate in force serves on one of those
//! servers is in no trouble, whatever another waits for.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{CustomDomain, HostTls, Project, Timestamp};

use super::super::app_states;
use super::super::failure::Failure;
use super::super::routing_table::table_for;
use crate::state::{AppState, Stores};

/// Why each of `domains`, `project`'s own, has no certificate, by its name; those with one, or of which no server says
/// anything, are left out.
pub(super) async fn troubles<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    domains: &[CustomDomain],
) -> Result<BTreeMap<String, String>, Failure> {
    if domains.is_empty() {
        return Ok(BTreeMap::new());
    }
    let now = state.clock.now();
    let names: BTreeSet<&str> = domains.iter().map(CustomDomain::as_str).collect();
    let mut said = Vec::new();
    for word in app_states::fresh(state, &project.team).await? {
        let hosts: Vec<HostTls> = word.tls.into_iter().filter(|host| names.contains(host.host())).collect();
        if !hosts.is_empty() {
            said.push((word.server, hosts));
        }
    }
    // Most teams' domains are all well, and need no table read to say so.
    if said.iter().flat_map(|(_, hosts)| hosts).all(|host| host.serves(now)) {
        return Ok(BTreeMap::new());
    }
    let mut believed = Vec::new();
    for (server, hosts) in said {
        let table = table_for(state, &project.team, Some(&server)).await?;
        let routed: BTreeSet<&str> = table.routes.iter().map(|route| route.host.as_str()).collect();
        believed.extend(hosts.into_iter().filter(|host| routed.contains(host.host())));
    }
    Ok(troubles_in(&believed, now))
}

/// What is wrong with each host of `said`, which several servers may have spoken of, at `now`.
fn troubles_in(said: &[HostTls], now: Timestamp) -> BTreeMap<String, String> {
    let served: BTreeSet<&str> = said.iter().filter(|host| host.serves(now)).map(HostTls::host).collect();
    let mut troubles = BTreeMap::new();
    for host in said.iter().filter(|host| !served.contains(host.host())) {
        let why = match (host.trouble(), host.until()) {
            (Some(trouble), _) => trouble.detail.clone(),
            (None, Some(until)) => {
                format!("{}: its certificate ran out on {}", host.host(), until.to_the_minute())
            }
            (None, None) => continue,
        };
        troubles.entry(host.host().to_owned()).or_insert(why);
    }
    troubles
}

#[cfg(test)]
#[path = "domains_tls_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "domains_served_by_tests.rs"]
mod served_by_tests;

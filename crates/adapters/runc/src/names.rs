//! The names a container knows, each shown read-only: the name servers it asks, and the names it knows without
//! asking one, the team's other apps (decision 0167) and services (decision 2051) among them.

use std::path::Path;

use serde_json::Value;

use crate::config::{Common, read_only, read_only_at};

/// Where a container reads which name servers to ask.
pub(crate) const RESOLVER: &str = "/etc/resolv.conf";

/// Where a container reads the names it knows without asking a name server.
pub(crate) const HOSTS: &str = "/etc/hosts";

/// What a container that calls its team's other apps, or its services, by name (a command only its services) is shown at
/// `/etc/hosts`, read-only: the agent's file, which it changes in place as the team's projects change (decision 0167).
pub(crate) fn hosts(common: &Common<'_>) -> Option<Value> {
    common.hosts.map(|hosts| read_only_at(hosts, Path::new(HOSTS)))
}

/// What a container is shown at `/etc/resolv.conf`, read-only: the one made for its network, which asks pasta
/// (`isolation::resolver`); the server's own, where it has one, only for a container a test makes without a network.
pub(crate) fn resolver(common: &Common<'_>) -> Option<Value> {
    let server = Path::new(RESOLVER);
    match common.network {
        Some(joined) => Some(read_only_at(&joined.resolver, server)),
        None => server.exists().then(|| read_only(server)),
    }
}

//! The way from a command to its app's services (decision 2051), for one that runs as the app does (`CommandSpec::services`):
//! made as the app's is, each service on a port of the command's own loopback, by the names in the agent's hosts file.

use weft_ports::{CommandSpec, ServicePort};

use crate::isolation::Forwards;

/// What is forwarded for `spec`, `outward` among it. Where an app starts without a service it can have no way to
/// (`isolation::services`), a command does not start: a migration would run without its database, or against another.
pub(super) fn forwards(spec: &CommandSpec<'_>, outward: Vec<u16>) -> Result<Forwards, String> {
    let mut services = Vec::<ServicePort>::new();
    for to in spec.services.iter().flat_map(|services| &services.ports) {
        // pasta takes a port once.
        let why = if outward.contains(&to.inside) {
            "that port leads elsewhere already"
        } else if services.iter().any(|first| first.inside == to.inside) {
            "another of its services has that port"
        } else {
            services.push(*to);
            continue;
        };
        return Err(format!("it has no way to its service on port {}: {why}", to.inside));
    }
    Ok(Forwards { outward, services, ..Forwards::default() })
}

#[cfg(test)]
#[path = "builds_services_tests.rs"]
pub(crate) mod tests;

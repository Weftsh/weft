//! The routing table's part in a team's services (decision 2051): those the asking server runs, and those linked to a
//! project whose app it runs, each with its links, from where those may call, and the routers of the other servers. This
//! is what lets an app reach a service, on its own server and on another alike. Every server of the team may read it, so
//! it holds no password, no variable and no bucket's key.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use weft_adapter_crypto::sha256_hex;
use weft_contracts::{RouteEnvironment, RoutedService, RoutedServices, ServiceCaller, ServiceLink};
use weft_domain::marketplace::{MarketplaceLink, MarketplaceService, RuntimeSpec, catalog_entry};
use weft_domain::{EnvTarget, ProjectId, ServerId, Timestamp};

use super::routing_calls::{Places, reached};
use super::routing_read::TeamReading;

/// The services section of the table of the server `asking`; absent where it has nothing to do with any, so nothing in a
/// team without one changes. A caller that does not say which server it is runs none (`agent_services::to_run`), and is
/// told of none.
pub(super) fn services(
    read: &TeamReading,
    places: Places<'_>,
    asking: Option<&ServerId>,
    now: Timestamp,
) -> Option<RoutedServices> {
    let asking = asking?;
    // A project taken down is not among the projects at all.
    let up: BTreeSet<&ProjectId> =
        read.projects.iter().filter(|project| project.stopped.is_none()).map(|project| &project.id).collect();
    let mut services = Vec::new();
    let mut linked: BTreeSet<&MarketplaceLink> = BTreeSet::new();
    for service in &read.services.services {
        // One that is on no server yet, or that the catalog has no port for any more, is reached by nobody.
        let (Some(server), Some(runtime)) = (&service.server, runtime(service)) else { continue };
        let links = || service.links.iter().filter(|link| up.contains(&link.project));
        if server != asking && !links().any(|link| callers(places, link).contains(asking.as_str())) {
            continue;
        }
        linked.extend(links());
        services.push(RoutedService {
            id: service.id.to_string(),
            name: service.name.to_string(),
            port: runtime.port,
            server: server.to_string(),
            links: links()
                .map(|link| ServiceLink {
                    project: link.project.to_string(),
                    environment: environment(link.target),
                })
                .collect(),
            address: None,
        });
    }
    let callers: Vec<ServiceCaller> = linked
        .into_iter()
        .map(|link| ServiceCaller {
            project: link.project.to_string(),
            environment: environment(link.target),
            servers: callers(places, link).into_iter().collect(),
        })
        .filter(|caller| !caller.servers.is_empty())
        .collect();
    let mut others: BTreeSet<&str> = services.iter().map(|service| service.server.as_str()).collect();
    others.extend(callers.iter().flat_map(|caller| &caller.servers).map(String::as_str));
    // A router takes a service on a listed server for one on another than its own.
    others.remove(asking.as_str());
    let servers = reached(&read.servers, &others, now);
    let said = RoutedServices { to_run: to_run(read, asking, now), services, callers, servers };
    (said != RoutedServices::default()).then_some(said)
}

/// The servers `link`'s project may call from in its environment: none before it is first placed.
fn callers(places: Places<'_>, link: &MarketplaceLink) -> BTreeSet<String> {
    let (home, also) = places.of(&link.project, link.target);
    home.into_iter().chain(also).collect()
}

fn environment(target: EnvTarget) -> RouteEnvironment {
    match target {
        EnvTarget::Production => RouteEnvironment::Production,
        EnvTarget::Preview => RouteEnvironment::Preview,
    }
}

fn runtime(service: &MarketplaceService) -> Option<&'static RuntimeSpec> {
    catalog_entry(&service.template)?.runtime.as_ref()
}

/// Another text whenever `GET /v1/agent/services` would answer `asking` something else, or a service of its own stands
/// otherwise; `None` while it has nothing to run or remove. It is a digest of what that answer is made of and of no
/// secret: for a password and a bucket's key stand the keys this control plane opens them with, and when the bucket was
/// configured, by the service and, where it is the team's own, by the team.
fn to_run(read: &TeamReading, asking: &ServerId, now: Timestamp) -> Option<String> {
    let mut made_of = String::new();
    for service in read.services.services.iter().filter(|service| service.server.as_ref() == Some(asking)) {
        let mut service = service.clone();
        service.settle(now);
        let bucket = read.services.buckets.iter().find(|(of, ..)| of == &service.id);
        let work = service.work.as_ref().map(|work| (&work.id, work.until, bucket));
        let runs = (&service.image, service.memory_mb, runtime(&service));
        let _ = writeln!(made_of, "{:?}", (&service.id, &service.name, service.status, runs, work));
    }
    for (service, _) in read.services.gone.iter().filter(|(_, server)| server == asking) {
        let _ = writeln!(made_of, "deleted {service}");
    }
    if made_of.is_empty() {
        return None;
    }
    let _ = write!(made_of, "{:?}", (&read.key, &read.keys));
    Some(sha256_hex(made_of.as_bytes()))
}

#[cfg(test)]
#[path = "routing_services_tests.rs"]
mod tests;

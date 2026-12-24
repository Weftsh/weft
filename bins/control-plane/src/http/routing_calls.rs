//! The routing table's part in calls inside a team's private networks (decision 0167): the team's networks, and every
//! app of the projects they hold, with where it runs and the name a call to it is served at. Each router works out a
//! call from these with `weft_domain::network::reach`, the caller's own and the answering one's alike, and carries one
//! to another of the team's servers by the address and router key listed for it.

use std::collections::BTreeSet;

use weft_contracts::{CallNetwork, CallProject, CallServer, Calls, InternalApp, RouteEnvironment};
use weft_domain::network::Network;
use weft_domain::{
    EnvTarget, Move, OurDomains, Placement, Project, ProjectId, ServerId, ServerRecord, Timestamp, app_names,
    holder_of_address,
};
use weft_ports::Routed;

/// The calls section of a team's table, from its projects (with what each routes, in the same order), where their
/// apps are placed and which of them move, its networks and its servers; absent while the team has no network, so
/// nothing in a team without one changes.
pub(super) fn calls(
    projects: &[Project],
    routed: &[Routed],
    (placements, moving): (&[Placement], &[Move]),
    networks: &[Network],
    (servers, now): (&[ServerRecord], Timestamp),
    ours: OurDomains<'_>,
) -> Option<Calls> {
    if networks.is_empty() {
        return None;
    }
    let joined: BTreeSet<&ProjectId> = networks.iter().flat_map(|network| &network.projects).collect();
    let apps: Vec<InternalApp> = projects
        .iter()
        .zip(routed)
        .filter(|(project, _)| joined.contains(&project.id))
        .flat_map(|(project, list)| apps_of(project, list, placements, ours))
        .collect();
    // Both ends of a move all through it: each router reads the switch at a moment of its own, and until then calls the
    // app where it was, or takes the calls of the one that is there now for a stranger's.
    let ends = moving.iter().filter(|m| joined.contains(&m.project)).flat_map(|m| [&m.from, &m.to]);
    let running = apps.iter().filter_map(|app| app.server.as_deref()).chain(ends.map(ServerId::as_str));
    let servers = reached(servers, &running.collect(), now);
    let team = networks.first().map(|network| network.team.to_string()).unwrap_or_default();
    let networks = networks
        .iter()
        .map(|network| CallNetwork {
            name: network.name.to_string(),
            projects: network.projects.iter().map(ToString::to_string).collect(),
            previews_reach_production: network.previews_reach_production,
        })
        .collect();
    Some(Calls {
        team,
        projects: projects
            .iter()
            .map(|project| CallProject { id: project.id.to_string(), name: project.name.to_string() })
            .collect(),
        networks,
        servers,
        apps,
    })
}

/// The servers `running` the apps, or that one moves between, whose agents have said where their router is and the key it
/// proves itself with: a call from another of the team's servers reaches those alone. Two that say one address (each in a private network of its
/// own, say) are both here, as each proves who calls by its own key, the server that is there first, which is the one
/// a router finds by the address; and neither where that one has no key to be found.
fn reached(servers: &[ServerRecord], running: &BTreeSet<&str>, now: Timestamp) -> Vec<CallServer> {
    let mut found: Vec<(bool, CallServer)> = servers
        .iter()
        .filter(|server| running.contains(server.id.as_str()))
        .filter_map(|server| {
            let address = server.address?;
            let there = holder_of_address(address, servers, now).unwrap_or(server);
            there.own_router_key(servers, now)?;
            let router_key = server.own_router_key(servers, now)?.to_owned();
            Some((there.id != server.id, CallServer { id: server.id.to_string(), address, router_key }))
        })
        .collect();
    found.sort_by_key(|(elsewhere, _)| *elsewhere);
    found.into_iter().map(|(_, server)| server).collect()
}

/// A project's apps: production's, and each branch's newest ready build, once each. Production's build also answers
/// at its branch's preview name, as one process (decision 0051): a call reaches it at production's name. A build of the
/// production branch that production does not serve runs as production and calls as it, and no call reaches it.
fn apps_of(
    project: &Project,
    list: &Routed,
    placements: &[Placement],
    ours: OurDomains<'_>,
) -> Vec<InternalApp> {
    let mut apps: Vec<InternalApp> = Vec::new();
    for name in app_names(&project.name, &project.id, list.production.as_ref(), &list.ready, ours) {
        let revision = name.revision.to_string();
        if apps.iter().any(|app| app.revision == revision) {
            continue;
        }
        let live = name.environment == EnvTarget::Production;
        let preview = name.runs_as == EnvTarget::Preview;
        let branch = list.ready.iter().find(|r| r.id == name.revision).map(|r| r.branch.clone());
        let server = placements
            .iter()
            .find(|p| p.project == project.id && p.environment == name.runs_as)
            .map(|p| p.server.to_string());
        apps.push(InternalApp {
            project: project.id.to_string(),
            name: project.name.to_string(),
            revision,
            environment: if preview { RouteEnvironment::Preview } else { RouteEnvironment::Production },
            branch: branch.filter(|_| preview),
            server,
            host: (live || preview).then_some(name.host),
        });
    }
    apps
}

#[cfg(test)]
#[path = "routing_calls_tests.rs"]
mod tests;

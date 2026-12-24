//! The routing table an agent asks for (`GET /v1/agent/routes`), with an `ETag` that is the control plane's own
//! digest of the bytes it sent: a held claim carries it back, and is answered at once when the table has moved
//! since (decision 0043).

use std::collections::BTreeSet;

use axum::extract::{Extension, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{
    BypassDigest, HostRoute, LARGE_TABLE, PreviewSignIn, ProjectAccess, ProjectFirewall, RouteEnvironment,
    RouteMove, RoutesFor, RoutingTable,
};
use weft_domain::{
    CustomDomain, EnvTarget, OurDomains, Project, ProjectId, RevisionId, ServerId, TeamId, app_names,
};
use weft_ports::{
    AbuseStore, BypassStore, DeploymentStore, DomainStore, MoveStore, NetworkStore, Routed, ServerStore,
};

use super::agent::unavailable;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use super::routing_calls::{Places, calls};
use super::routing_edge::EdgeParts;
use super::routing_moves::Parts;
use super::routing_published::mark_published;
use super::routing_routers::{forwarding, routers};
use super::routing_spreads::{SpreadParts, team_spreads};
use crate::state::{AppState, Stores};

pub(super) async fn routes<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Query(asking): Query<RoutesFor>,
) -> Result<Response, Failure> {
    let asking = agent.asking_as(asking.server.as_deref())?;
    let table = table_for(&state, &agent.team, asking.as_ref()).await?;
    let (body, etag) = tagged(&state, &table);
    say_if_large(&agent.team, body.len());
    let mut response =
        ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], body).into_response();
    if let Ok(etag) = HeaderValue::try_from(etag) {
        response.headers_mut().insert(header::ETAG, etag);
    }
    Ok(response)
}

/// Says which team's table is large while its agents still read it: past what one reads, no change reaches it.
fn say_if_large(team: &TeamId, bytes: usize) {
    if bytes > LARGE_TABLE {
        tracing::error!(%team, bytes, "a team's routing table is large: past 10 MB an agent may not read it");
    }
}

/// The table as it is sent, and its `ETag`: a SHA-256 of those bytes, quoted.
pub(super) fn tagged<S: Stores>(state: &AppState<S>, table: &RoutingTable) -> (Vec<u8>, String) {
    let body = serde_json::to_vec(table).unwrap_or_default();
    // Not kept: whoever is sent the digest was sent the table.
    // ast-grep-ignore: digest-of-what-was-not-issued
    let digest = state.tokens.digest(&String::from_utf8_lossy(&body));
    (body, format!("\"{digest}\""))
}

/// Production for every project, on its own host and every custom domain, and the newest ready build of
/// each branch as its preview. A server asking gets only the apps placed on it, those placed nowhere
/// yet (deployed before placement, decision 0024), and those moving through it, each route saying its part in the
/// move, or forwarded on from it once moved, on a custom domain on its address (decision 0071). Everything in it is
/// the team's own (decision 0041), and read in as many reads however many projects the team has and however many
/// servers ask (decision 0162). A private project's routes are kept apart, with the team's networks and the apps in
/// them, for calls inside those networks (decision 0167). A production spread across the team's servers is routed on
/// each of them, each route naming the app's other serving servers (decision 0178).
pub(super) async fn table_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    asking: Option<&ServerId>,
) -> Result<RoutingTable, Failure> {
    let (projects, ids) = routed_projects(state, team).await?;
    // The spreads before the placements: a failover that lands between the two makes a spread's server the home, which
    // is then read as both, and never as neither, which would stop the app there (`specs/tla/SpreadTable.tla`).
    let open: Vec<_> = projects.iter().filter(|p| !p.access.private).map(|p| p.id.clone()).collect();
    let team_spreads = team_spreads(state, team, &open).await?;
    let placements = state.servers.placements_of(&ids).await.map_err(unavailable)?;
    let domains = state.custom_domains.of_projects(&ids).await.map_err(unavailable)?;
    let mut parts = Parts::of(state, team, asking, &domains, (&placements, &team_spreads)).await?;
    // The team's servers, read once for all that names them, and before the edge (`EdgeParts::of`): as the moves read
    // them, where one touches this server.
    let mut servers = match asking {
        Some(_) if parts.records.is_empty() => state.servers.list(team).await.map_err(unavailable)?,
        _ => parts.records.clone(),
    };
    let edge = EdgeParts::of(state, team, asking, &servers, (&parts.led, &team_spreads)).await?;
    let spreads =
        SpreadParts::of(state, team, asking, &servers, (&placements, &team_spreads, &parts.moving)).await?;
    let serves = |project: &ProjectId, environment: EnvTarget| {
        let Some(asking) = asking else { return true };
        parts.part(project, environment).is_some()
            || spreads.runs(project, environment)
            || placements
                .iter()
                .find(|p| &p.project == project && p.environment == environment)
                .is_none_or(|p| &p.server == asking)
    };
    let revoked = state.share_links().named_revoked(&ids).await.map_err(unavailable)?;
    let (access, firewalls) = guards(&projects, &domains, &revoked);
    let routed = state.deployments.routed(&ids).await.map_err(unavailable)?;
    let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    let mut sorted = Sorted::default();
    for (project, list) in projects.iter().zip(&routed) {
        sorted.add(project, list, ours, &serves, &parts, state.freeze_previews_after);
    }
    let Sorted { mut routes, private, mut elsewhere, live_of } = sorted;
    on_domains(domains, &projects, &live_of, (edge.passes(), &parts), &mut routes, &mut elsewhere);
    spreads.mark(&mut routes);
    mark_published(state, team, &mut routes).await?;
    let networks = state.networks.of_team(team).await.map_err(unavailable)?;
    // For a table no server asks for they and the moves are read only for a team with a network, for its calls.
    if asking.is_none() && !networks.is_empty() {
        servers = state.servers.list(team).await.map_err(unavailable)?;
        parts.moving = state.servers.moving_in(team).await.map_err(unavailable)?;
    }
    let now = state.clock.now();
    let places = Places { placements: &placements, moving: &parts.moving, spreads: &team_spreads };
    let calls = calls(&projects, &routed, places, &networks, (&servers, now), ours);
    let (bypass, sign_in) = openers(state, team, &ids).await?;
    let key = Some(state.signer.public_key());
    // While the secret key changes, a grant signed under either key is good at every router (decision 0176).
    let keys = state.secret_keys.as_ref().map(|keys| keys.signer.public_keys()).filter(|keys| keys.len() > 1);
    let team_edge = edge.team_address;
    let forwarders = parts.forwarding();
    let (edge, forwarders) = edge.role(&routes, &elsewhere, (&parts.led, &servers), forwarders);
    let wildcard = state.wildcard().offered_to(team, &state.domains.previews);
    let addresses = reachable(asking, &servers, team_edge);
    let forwarding = forwarding(&forwarders, &servers, now);
    let forwarders: BTreeSet<_> = forwarding.iter().filter_map(|server| server.address).collect();
    let here: BTreeSet<&str> = routes.iter().chain(&private).map(|route| route.project.as_str()).collect();
    let named = projects.iter().filter(|project| here.contains(project.id.as_str()));
    let names = named.map(|project| (project.id.to_string(), project.name.to_string())).collect();
    let mut table = RoutingTable {
        routes,
        bypass,
        sign_in,
        access,
        firewalls,
        key,
        keys: keys.unwrap_or_default(),
        forwarders: forwarders.into_iter().collect(),
        forwarding,
        edge,
        // Not said yet: what fills it reads the provider again after a move (decision 0210).
        edge_at: None,
        wildcard,
        addresses,
        private,
        calls,
        routers: Vec::new(),
        names,
    };
    table.routers = routers(&table, &servers, now);
    Ok(table)
}

/// Addresses ACME HTTP-01 hits this router at (decision 0210): the asking server's public address and the team's edge
/// address whenever edge mode is on (decision 0086), so every server's router knows a host that resolves to the edge
/// as its own. An address no visitor could use, as a server behind NAT says of itself, is left out: public DNS never
/// names it, so a router told only that would hold every name against it.
fn reachable(
    asking: Option<&ServerId>,
    servers: &[weft_domain::ServerRecord],
    team_edge: Option<core::net::IpAddr>,
) -> Vec<core::net::IpAddr> {
    let own = servers.iter().find(|server| Some(&server.id) == asking).and_then(|server| server.address);
    let edge = team_edge.filter(|edge| Some(*edge) != own);
    own.into_iter().chain(edge).filter(|address| weft_domain::is_public(*address)).collect()
}

/// The routes of a team's projects as they are sorted: visitors' and private projects', the hosts whose visitors the
/// asking server does not serve, or not yet (with the app that does: an edge server passes them on), and production of
/// what is live.
#[derive(Default)]
struct Sorted {
    routes: Vec<HostRoute>,
    private: Vec<HostRoute>,
    elsewhere: Vec<(String, ProjectId, EnvTarget)>,
    live_of: Live,
}

impl Sorted {
    /// The routes of `project`, which routes `list`, on the names of `ours`, for the server that `serves` them.
    fn add(
        &mut self,
        project: &Project,
        list: &Routed,
        ours: OurDomains<'_>,
        serves: &impl Fn(&ProjectId, EnvTarget) -> bool,
        parts: &Parts,
        freeze_previews_after: Option<u64>,
    ) {
        // A private project's routes answer calls from its networks alone, kept where no visitor is matched, and no
        // edge passes one on (decision 0167).
        let open = !project.access.private;
        let into = if open { &mut self.routes } else { &mut self.private };
        for name in app_names(&project.name, &project.id, list.production.as_ref(), &list.ready, ours) {
            // Where the process that serves it is: a build of the production branch is production's (decision 0051).
            if !serves(&project.id, name.runs_as) {
                if open {
                    self.elsewhere.push((name.host, project.id.clone(), name.runs_as));
                }
                continue;
            }
            if open && parts.comes(&project.id, name.runs_as) {
                self.elsewhere.push((name.host.clone(), project.id.clone(), name.runs_as));
            }
            let production = name.environment == EnvTarget::Production;
            // Production's build also answers at its branch's preview name: one process, so it freezes as
            // production does, whatever the project says of previews (decision 0051).
            let live = list.production.as_ref() == Some(&name.revision);
            let freezes_as = if live { EnvTarget::Production } else { name.environment };
            let freeze_after_seconds = project.freeze.after_seconds(freezes_as, freeze_previews_after);
            let moving = parts.part(&project.id, name.runs_as).cloned();
            if production && open {
                // Its custom domains freeze it no sooner and no later than its own name does, and move with it.
                self.live_of.insert(
                    project.id.clone(),
                    (name.revision.clone(), freeze_after_seconds, moving.clone()),
                );
            }
            into.push(HostRoute {
                host: name.host,
                project: project.id.to_string(),
                revision: name.revision.to_string(),
                environment: if production {
                    RouteEnvironment::Production
                } else {
                    RouteEnvironment::Preview
                },
                freeze_after_seconds,
                moving,
                spread_from: None,
                memory_mb: parts.memory.of(&project.id, name.runs_as),
                servers: Vec::new(),
                published: Vec::new(),
            });
        }
        if let Some(live) = &list.production {
            let freeze_after_seconds =
                project.freeze.after_seconds(EnvTarget::Production, freeze_previews_after);
            into.extend(parts.forwarded(&project.id, live, freeze_after_seconds));
        }
    }
}

/// Production of what is live; per project, the revision, when it freezes and its part in a move.
type Live = std::collections::BTreeMap<ProjectId, (RevisionId, Option<u64>, Option<RouteMove>)>;

/// Each custom domain of the team's `projects` that are not private routes to their production, and one of a project
/// with nothing live, or whose production is still to come here, is passed on by an edge server that `passes` them
/// (decision 0086). A private project has none (decision 0167): were one left over, it would lead nowhere.
fn on_domains(
    domains: Vec<(CustomDomain, ProjectId)>,
    projects: &[Project],
    live_of: &Live,
    (passes, parts): (bool, &Parts),
    routes: &mut Vec<HostRoute>,
    elsewhere: &mut Vec<(String, ProjectId, EnvTarget)>,
) {
    for (domain, project) in domains {
        if !projects.iter().any(|of| of.id == project && !of.access.private) {
            continue;
        }
        // A project with nothing in production yet answers nowhere, on its domains as on its own host.
        let answers_here = live_of.contains_key(&project) && !parts.comes(&project, EnvTarget::Production);
        if passes && !answers_here {
            elsewhere.push((domain.to_string(), project.clone(), EnvTarget::Production));
        }
        if let Some((live, freeze_after_seconds, moving)) = live_of.get(&project) {
            routes.push(HostRoute {
                host: domain.to_string(),
                project: project.to_string(),
                revision: live.to_string(),
                environment: RouteEnvironment::Production,
                freeze_after_seconds: *freeze_after_seconds,
                moving: moving.clone(),
                spread_from: None,
                memory_mb: parts.memory.of(&project, EnvTarget::Production),
                servers: Vec::new(),
                published: Vec::new(),
            });
        }
    }
}

/// The team's projects that have routes, with their ids: a project taken down has none, so no server serves or runs
/// it, or delivers its jobs (decision 0089).
pub(super) async fn routed_projects<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
) -> Result<(Vec<weft_domain::Project>, Vec<weft_domain::ProjectId>), Failure> {
    let mut projects = state.projects().list(team).await?;
    let mut ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
    let down = state.reports.taken_down_of(&ids).await.map_err(unavailable)?;
    let up = |id: &ProjectId| !down.iter().any(|takedown| &takedown.project == id);
    projects.retain(|project| up(&project.id));
    ids.retain(up);
    Ok((projects, ids))
}

/// Each project's access policy, with the share links it revoked (decision 0186), and its firewall, for those that set
/// one, with the custom domains Cloudflare is in front of (decision 0102).
fn guards(
    projects: &[weft_domain::Project],
    domains: &[(weft_domain::CustomDomain, weft_domain::ProjectId)],
    revoked: &[(ProjectId, String)],
) -> (Vec<ProjectAccess>, Vec<ProjectFirewall>) {
    let access = projects
        .iter()
        .filter(|project| project.access != weft_domain::AccessPolicy::default())
        .map(|project| ProjectAccess {
            project: project.id.to_string(),
            // Never one this release cannot read: a router of an earlier release lets the whole team in for it.
            allowed: project
                .access
                .grantees()
                .iter()
                .filter(|who| !matches!(who, weft_domain::Grantee::Unread(_)))
                .map(ToString::to_string)
                .collect(),
            protect_production: project.access.protect_production,
            revoked_links: revoked
                .iter()
                .filter(|(of, _)| of == &project.id)
                .map(|(_, id)| id.clone())
                .collect(),
        })
        .collect();
    let firewalls = projects
        .iter()
        .filter(|project| !project.firewall.is_open())
        .map(|project| {
            let its: Vec<String> = domains
                .iter()
                .filter(|(_, of)| of == &project.id)
                .map(|(domain, _)| domain.to_string())
                .collect();
            ProjectFirewall::of(project.id.as_str(), &project.firewall, &its)
        })
        .collect();
    (access, firewalls)
}

/// Who may open a preview besides the project's policy: the bypass tokens of the team's own projects (`ours`),
/// and GitHub sign-in when it is set up.
async fn openers<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    ours: &[weft_domain::ProjectId],
) -> Result<(Vec<BypassDigest>, Option<PreviewSignIn>), Failure> {
    let bypass = state
        .bypass_tokens
        .of_projects(ours)
        .await
        .map_err(unavailable)?
        .into_iter()
        .map(|(project, token)| BypassDigest {
            project: project.to_string(),
            digest: token.digest,
            scope: token.scope.as_str().to_owned(),
        })
        .collect();
    let sign_in = match state.github {
        Some(_) => {
            let members = state.accounts().members(team).await?;
            Some(PreviewSignIn {
                url: state.public_url.clone(),
                key: state.signer.public_key(),
                member_ids: members
                    .iter()
                    .filter_map(|m| Some((m.login.to_string(), m.github_id?)))
                    .collect(),
                members: members.into_iter().map(|m| m.login.to_string()).collect(),
            })
        }
        None => None,
    };
    Ok((bypass, sign_in))
}

#[cfg(test)]
#[path = "challenges_passed_tests.rs"]
pub(super) mod challenges_passed_tests;

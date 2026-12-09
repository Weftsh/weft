//! The routing table an agent asks for (`GET /v1/agent/routes`), with an `ETag` that is the control plane's own
//! digest of the bytes it sent: a held claim carries it back, and is answered at once when the table has moved
//! since (decision 0043).

use axum::extract::{Extension, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{
    BypassDigest, HostRoute, PreviewSignIn, ProjectAccess, ProjectFirewall, RouteEnvironment, RoutesFor,
    RoutingTable,
};
use weft_domain::{EnvTarget, OurDomains, ServerId, TeamId, app_names};
use weft_ports::{AbuseStore, BypassStore, DeploymentStore, DomainStore, ServerStore};

use super::agent::unavailable;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use super::routing_edge::EdgeParts;
use super::routing_moves::Parts;
use crate::state::{AppState, Stores};

pub(super) async fn routes<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Query(asking): Query<RoutesFor>,
) -> Result<Response, Failure> {
    let asking = agent.asking_as(asking.server.as_deref())?;
    let table = table_for(&state, &agent.team, asking.as_ref()).await?;
    let (body, etag) = tagged(&state, &table);
    let mut response =
        ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], body).into_response();
    if let Ok(etag) = HeaderValue::try_from(etag) {
        response.headers_mut().insert(header::ETAG, etag);
    }
    Ok(response)
}

/// The table as it is sent, and its `ETag`: a SHA-256 of those bytes, quoted.
pub(super) fn tagged<S: Stores>(state: &AppState<S>, table: &RoutingTable) -> (Vec<u8>, String) {
    let body = serde_json::to_vec(table).unwrap_or_default();
    let etag = format!("\"{}\"", state.tokens.digest(&String::from_utf8_lossy(&body)));
    (body, etag)
}

/// Production for every project, on its own host and every custom domain, and the newest ready build of
/// each branch as its preview. A server asking gets only the apps placed on it, those placed nowhere
/// yet (deployed before placement, decision 0024), and those moving through it, each route saying its part in the
/// move, or forwarded on from it once moved, on a custom domain on its address (decision 0071). Everything in it is
/// the team's own (decision 0041), and read in as many reads however many projects the team has and however many
/// servers ask (decision 0162).
pub(super) async fn table_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    asking: Option<&ServerId>,
) -> Result<RoutingTable, Failure> {
    let (projects, ids) = routed_projects(state, team).await?;
    let placements = state.servers.placements_of(&ids).await.map_err(unavailable)?;
    let parts = Parts::of(state, team, asking).await?;
    let edge = EdgeParts::of(state, team, asking).await?;
    // The hosts the asking server does not serve, with the app that does: an edge server passes them on.
    let mut elsewhere = Vec::new();
    let serves = |project: &weft_domain::ProjectId, environment: EnvTarget| {
        let Some(asking) = asking else { return true };
        parts.part(project, environment).is_some()
            || placements
                .iter()
                .find(|p| &p.project == project && p.environment == environment)
                .is_none_or(|p| &p.server == asking)
    };
    let mut routes = Vec::new();
    let mut live_of = std::collections::BTreeMap::new();
    let domains = state.custom_domains.of_projects(&ids).await.map_err(unavailable)?;
    let (access, firewalls) = guards(&projects, &domains);
    let routed = state.deployments.routed(&ids).await.map_err(unavailable)?;
    for (project, list) in projects.iter().zip(&routed) {
        let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
        for name in app_names(&project.name, list.production.as_ref(), &list.ready, ours) {
            // Where the process that serves it is: a build of the production branch is production's (decision 0051).
            if !serves(&project.id, name.runs_as) {
                elsewhere.push((name.host, project.id.clone(), name.runs_as));
                continue;
            }
            let production = name.environment == EnvTarget::Production;
            // Production's build also answers at its branch's preview name: one process, so it freezes as
            // production does, whatever the project says of previews (decision 0051).
            let live = list.production.as_ref() == Some(&name.revision);
            let freezes_as = if live { EnvTarget::Production } else { name.environment };
            let freeze_after_seconds = project.freeze.after_seconds(freezes_as, state.freeze_previews_after);
            let moving = parts.part(&project.id, name.runs_as).cloned();
            if production {
                // Its custom domains freeze it no sooner and no later than its own name does, and move with it.
                live_of.insert(
                    project.id.clone(),
                    (name.revision.clone(), freeze_after_seconds, moving.clone()),
                );
            }
            routes.push(HostRoute {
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
            });
        }
        if let Some(live) = &list.production {
            let freeze_after_seconds =
                project.freeze.after_seconds(EnvTarget::Production, state.freeze_previews_after);
            routes.extend(parts.forwarded(&project.id, live, freeze_after_seconds));
        }
    }
    let ours: std::collections::BTreeSet<_> = ids.iter().collect();
    for (domain, project) in domains {
        // A project with nothing in production yet answers nowhere, on its domains as on its own host.
        if edge.passes() && ours.contains(&project) && !live_of.contains_key(&project) {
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
            });
        }
    }
    let (bypass, sign_in) = openers(state, team, &ids).await?;
    let key = Some(state.signer.public_key());
    let (edge, forwarders) = edge.role(&elsewhere, &placements, parts.forwarders);
    let wildcard = state.wildcard().offered_to(team, &state.domains.previews);
    Ok(RoutingTable { routes, bypass, sign_in, access, firewalls, key, forwarders, edge, wildcard })
}

/// The team's projects that have routes, with their ids: a project taken down has none, so no server serves or runs
/// it (decision 0089).
async fn routed_projects<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
) -> Result<(Vec<weft_domain::Project>, Vec<weft_domain::ProjectId>), Failure> {
    let mut projects = state.projects().list(team).await?;
    let down = state.reports.taken_down().await.map_err(unavailable)?;
    projects.retain(|project| !down.iter().any(|t| t.project == project.id));
    let ids = projects.iter().map(|project| project.id.clone()).collect();
    Ok((projects, ids))
}

/// Each project's access policy and firewall, for those that set one, with the custom domains Cloudflare is in
/// front of (decision 0102).
fn guards(
    projects: &[weft_domain::Project],
    domains: &[(weft_domain::CustomDomain, weft_domain::ProjectId)],
) -> (Vec<ProjectAccess>, Vec<ProjectFirewall>) {
    let access = projects
        .iter()
        .filter(|project| project.access != weft_domain::AccessPolicy::default())
        .map(|project| ProjectAccess {
            project: project.id.to_string(),
            allowed: project.access.grantees().iter().map(ToString::to_string).collect(),
            protect_production: project.access.protect_production,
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
        Some(_) => Some(PreviewSignIn {
            url: state.public_url.clone(),
            key: state.signer.public_key(),
            members: state.accounts().members(team).await?.into_iter().map(|m| m.login.to_string()).collect(),
        }),
        None => None,
    };
    Ok((bypass, sign_in))
}

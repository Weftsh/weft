//! The routing table an agent asks for (`GET /v1/agent/routes`), with an `ETag` that is the control plane's own
//! digest of the bytes it sent: a held claim carries it back, and is answered at once when the table has moved
//! since (decision 0043).

use axum::extract::{Extension, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::{
    BypassDigest, HostRoute, PreviewSignIn, ProjectAccess, RouteEnvironment, RoutesFor, RoutingTable,
};
use weft_domain::{BranchLabel, EnvTarget, RevisionStatus, ServerId, TeamId, preview_host, production_host};
use weft_ports::{BypassStore, DomainStore, ServerStore};

use super::agent::unavailable;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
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
/// each branch as its preview. A server asking gets only the apps placed on it, and those placed nowhere
/// yet (deployed before placement, decision 0024). Everything in it is the team's own (decision 0041).
pub(super) async fn table_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    asking: Option<&ServerId>,
) -> Result<RoutingTable, Failure> {
    let placements = state.servers.placements().await.map_err(unavailable)?;
    let serves = |project: &weft_domain::ProjectId, environment: EnvTarget| {
        let Some(asking) = asking else { return true };
        placements
            .iter()
            .find(|p| &p.project == project && p.environment == environment)
            .is_none_or(|p| &p.server == asking)
    };
    let mut routes = Vec::new();
    let mut live_of = std::collections::BTreeMap::new();
    let mut access = Vec::new();
    let projects = state.projects().list(team).await?;
    for project in &projects {
        if project.access != weft_domain::AccessPolicy::default() {
            access.push(ProjectAccess {
                project: project.id.to_string(),
                allowed: project.access.grantees().iter().map(ToString::to_string).collect(),
                protect_production: project.access.protect_production,
            });
        }
        let list = state.deployments().list(&project.id).await?;
        if let Some(live) = list.production.as_ref().filter(|_| serves(&project.id, EnvTarget::Production)) {
            routes.push(HostRoute {
                host: production_host(&project.name, &state.domains.platform),
                project: project.id.to_string(),
                revision: live.to_string(),
                environment: RouteEnvironment::Production,
                freeze_after_seconds: None,
            });
            live_of.insert(project.id.clone(), live.clone());
        }
        let mut seen = std::collections::BTreeSet::new();
        let previews = serves(&project.id, EnvTarget::Preview);
        for revision in list.revisions.iter().filter(|r| previews && r.status == RevisionStatus::Ready) {
            let label = BranchLabel::from_branch(&revision.branch);
            if seen.insert(label.clone()) {
                routes.push(HostRoute {
                    host: preview_host(&label, &project.name, &state.domains.previews),
                    project: project.id.to_string(),
                    revision: revision.id.to_string(),
                    environment: RouteEnvironment::Preview,
                    freeze_after_seconds: state.freeze_previews_after,
                });
            }
        }
    }
    let domains = state.custom_domains.all().await.map_err(unavailable)?;
    for (domain, project) in domains {
        // A project with nothing in production yet answers nowhere, on its domains as on its own host.
        if let Some(live) = live_of.get(&project) {
            routes.push(HostRoute {
                host: domain.to_string(),
                project: project.to_string(),
                revision: live.to_string(),
                environment: RouteEnvironment::Production,
                freeze_after_seconds: None,
            });
        }
    }
    let ours: std::collections::BTreeSet<_> = projects.iter().map(|p| &p.id).collect();
    let (bypass, sign_in) = openers(state, team, |project| ours.contains(project)).await?;
    let key = Some(state.signer.public_key());
    Ok(RoutingTable { routes, bypass, sign_in, access, key })
}

/// Who may open a preview besides the project's policy: the bypass tokens of the team's own projects (`ours`),
/// and GitHub sign-in when it is set up.
async fn openers<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    ours: impl Fn(&weft_domain::ProjectId) -> bool,
) -> Result<(Vec<BypassDigest>, Option<PreviewSignIn>), Failure> {
    let bypass = state
        .bypass_tokens
        .all()
        .await
        .map_err(unavailable)?
        .into_iter()
        .filter(|(project, _)| ours(project))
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

//! Holds an agent token to its scope (decision 0030), an app's own key to what it may do (decision 0057), and an MCP
//! client let in to read alone to the reads its person chose (`crate::readers`, decision 0241), in front of every API
//! route. What a request needs comes
//! from its operation's `Guard` in the contract, read with the request's own project and the one input that decides it;
//! whether the token reaches that is the domain's rule (`weft_domain::allows`). People's and the operator's
//! tokens pass straight through, but for the control plane's own operations (`Guard::Operator`), which only the
//! operator's token reaches, and a browser's session is refused the secrets and the changes the contract says are
//! no session's (`weft_contracts::secrets`).

use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_contracts::secrets::refused_to_a_session;
use weft_contracts::{ErrorCode, Guard, Operation, operation_at};
use weft_domain::{AgentScope, AppAsks, Caller, EnvTarget, Needs, Reach, Readable, TokenScope, allows};

use crate::http::{BySession, Failure, Team};
use crate::inputs::{Inputs, Said};
use crate::readers;
use crate::state::{AppState, Stores};

/// Why anyone but the operator is refused the control plane's own operations.
pub(crate) const ONLY_THE_OPERATOR: &str = "only the control plane's operator, with its own token, may do this: \
     it spans every team's servers";

/// Why an agent token or an app's key is refused a stop or a start, whatever it reaches (decision 1829).
pub(crate) const ONLY_A_PERSON_STOPS: &str =
    "only a person or the operator stops or starts a project, never an agent token or an app's key";

pub(crate) async fn hold_agents_to_their_scope<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let matched = request.extensions().get::<MatchedPath>().map(|path| path.as_str().to_owned());
    let operation = matched.as_deref().and_then(|path| operation_at(request.method().as_str(), path));
    let guard = operation
        .map(|op| op.guard)
        .or_else(|| matched.as_deref().and_then(|path| upload_guard(request.method().as_str(), path)));
    let caller = request.extensions().get::<Caller>();
    if guard == Some(Guard::Operator) && !matches!(caller, Some(Caller::Operator)) {
        return Failure::new(ErrorCode::Forbidden, ONLY_THE_OPERATOR).into_response();
    }
    if let Some(why) = refused_to_its_session(&request) {
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    let held = match caller {
        Some(Caller::Agent { scope, .. }) => Held::Agent(scope.clone()),
        Some(Caller::App(key)) => Held::App(key.clone()),
        Some(Caller::Reader { reads, .. }) => Held::Reader(reads.clone()),
        // Answered where the caller is found out (`crate::demo`), so none comes here; one that did would go no further.
        Some(Caller::Demo) => {
            return Failure::new(ErrorCode::Forbidden, crate::demo::NO_FURTHER).into_response();
        }
        _ => return next.run(request).await,
    };
    let team = request.extensions().get::<Team>().map(|team| team.0.clone());
    // One reading of the request, which its handler can take no other way (`crate::inputs`).
    let inputs = request.extensions().get::<Inputs>().cloned().unwrap_or_default();
    let project = inputs.text("name").map(str::to_owned);
    let verdict = match held {
        Held::Reader(reads) => {
            let asks = readers::Asks { operation, team: team.as_ref(), project: project.as_deref() };
            match readers::hold(&state, &reads, asks).await {
                Ok(()) => return next.run(request).await,
                Err(refused) => return refused.into_response(),
            }
        }
        // An app's own key may queue its own production's background jobs and keep its blobs, and nothing else
        // (decisions 0057 and 0058).
        Held::App(key) => {
            let asks = match (guard, project.as_deref()) {
                (Some(Guard::Jobs), Some(project)) => AppAsks::Jobs { project },
                (Some(Guard::Blobs), Some(project)) => AppAsks::Blobs { project },
                _ => AppAsks::Other,
            };
            key.allows(asks).map_err(|refused| refused.to_string())
        }
        // A route outside the contract is the team's: no agent token reaches it.
        Held::Agent(scope) => {
            // Which branch is production's is the project's own (decision 0065), read as the request arrives;
            // a project that cannot be read leaves it unknown, which is taken as production.
            let production_branch = match (guard, &team, project.as_deref()) {
                (Some(Guard::Branch(_)), Some(team), Some(name)) => {
                    state.projects().get(team, name).await.ok().map(|found| found.production_branch)
                }
                _ => None,
            };
            let deployment = match (guard, &team, project.as_deref()) {
                (Some(Guard::Run(input)), Some(team), Some(name)) => {
                    deployment_environment(&state, team, name, inputs.text(input)).await
                }
                _ => None,
            };
            let bypass = match (guard, &team, project.as_deref()) {
                (Some(Guard::BypassToken(input)), Some(team), Some(name)) => {
                    bypass_scope(&state, team, name, inputs.text(input)).await
                }
                _ => None,
            };
            let found = Found { production_branch: production_branch.as_deref(), deployment, bypass };
            let needs = guard.map_or(Needs::Team, |guard| needs(guard, project, &inputs, found));
            allows(&scope, &needs)
                .and_then(|()| each_project_named(operation, &inputs, &needs, &scope))
                .map_err(|refused| refused.to_string())
        }
    };
    if let Err(why) = verdict {
        // Another token would not help, so it is told the same as one that reaches production.
        let stops = matches!(operation.map(|op| op.id), Some("projects.stop" | "projects.start"));
        let why = if stops { ONLY_A_PERSON_STOPS.to_owned() } else { why };
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    next.run(request).await
}

/// Why `request` is refused, when a browser's session asks for what the contract says is no session's.
pub(crate) fn refused_to_its_session(request: &Request) -> Option<String> {
    request.extensions().get::<BySession>()?;
    let path = request.extensions().get::<MatchedPath>()?;
    refused_to_a_session(operation_at(request.method().as_str(), path.as_str())?.id)
}

/// The guard of the route a folder's archive is sent to (decision 0096), which is no operation of its own: the
/// upload's.
fn upload_guard(method: &str, path: &str) -> Option<Guard> {
    let (send_method, send_path) = weft_contracts::uploads::SEND_ROUTE;
    (method == send_method.as_str() && path == send_path).then_some(Guard::Upload)
}

/// Whether `scope` reaches every project the request names beside its path's, as it must that one: a copy's source is
/// read as its target is written.
fn each_project_named(
    operation: Option<&Operation>,
    inputs: &Inputs,
    needs: &Needs,
    scope: &AgentScope,
) -> Result<(), weft_domain::Refused> {
    let Needs::Project { reach, .. } = needs else { return Ok(()) };
    let beside =
        operation.into_iter().flat_map(|op| op.inputs.iter().filter(|input| !op.in_path(input.name)));
    for input in beside.filter(|input| input.names_a_project()) {
        let needs = match inputs.said(input.name) {
            Said::LeftOut => continue,
            Said::Text(project) => Needs::Project { project: project.to_owned(), reach: *reach },
            Said::Unreadable => Needs::Team,
        };
        allows(scope, &needs)?;
    }
    Ok(())
}

/// Whose token a request carries, of those this holds.
enum Held {
    Reader(Readable),
    Agent(AgentScope),
    App(weft_domain::AppKey),
}

/// What the project itself says of what a request names: its production branch, the environment of the deployment
/// named, and what the bypass token named opens.
#[derive(Debug, Clone, Copy, Default)]
struct Found<'a> {
    production_branch: Option<&'a str>,
    deployment: Option<EnvTarget>,
    bypass: Option<TokenScope>,
}

/// What a request needs, from its operation's guard and what it says for the one input that decides it. Anything that
/// cannot be read is taken to touch production, so an unreadable request is never let through on a previews token.
fn needs(guard: Guard, project: Option<String>, inputs: &Inputs, found: Found<'_>) -> Needs {
    let reach = match guard {
        Guard::Anyone => return Needs::Nothing,
        Guard::Team | Guard::Operator => return Needs::Team,
        Guard::Read | Guard::Upload => Reach::Previews,
        Guard::Production | Guard::Jobs | Guard::Blobs => Reach::Production,
        // Left out, it deploys the production branch; with the project's branch unknown, it may be it.
        Guard::Branch(input) => production_if(match (inputs.said(input), found.production_branch) {
            (Said::Text(branch), Some(production)) => branch == production,
            _ => true,
        }),
        // As the handler reads it: left out means both; what does not parse is taken as production.
        Guard::Environments(input) => {
            let targets = match inputs.said(input) {
                Said::LeftOut => EnvTarget::parse_list("").ok(),
                Said::Text(list) => EnvTarget::parse_list(list).ok(),
                Said::Unreadable => None,
            };
            production_if(targets.is_none_or(|targets| targets.contains(&EnvTarget::Production)))
        }
        Guard::Environment(input) => {
            production_if(inputs.said(input) != Said::Text(EnvTarget::Preview.as_str()))
        }
        // Left out, it runs against production; named, against the deployment's own environment, read as the
        // request arrives (unknown is taken as production).
        Guard::Run(_) => production_if(found.deployment != Some(EnvTarget::Preview)),
        Guard::BypassScope(input) => {
            let scope = match inputs.said(input) {
                Said::LeftOut => TokenScope::parse(""),
                Said::Text(scope) => TokenScope::parse(scope),
                Said::Unreadable => None,
            };
            production_if(scope != Some(TokenScope::Previews))
        }
        // Whoever may make a previews token may take one back, or one held to previews could fill the project's and
        // never make room (decision 0009).
        Guard::BypassToken(_) => production_if(found.bypass != Some(TokenScope::Previews)),
    };
    match project {
        Some(project) => Needs::Project { project, reach },
        None => Needs::Team,
    }
}

/// The environment of the deployment a run names (decision 0083), when it names one this project has.
async fn deployment_environment<S: Stores>(
    state: &AppState<S>,
    team: &weft_domain::TeamId,
    name: &str,
    deployment: Option<&str>,
) -> Option<EnvTarget> {
    let id = weft_domain::RevisionId::parse(deployment?).ok()?;
    let project = state.projects().get(team, name).await.ok()?;
    let found = state.deployments().get(&project.id, &id).await.ok().flatten();
    // ast-grep-ignore: app-by-what-a-deploy-was-made-as -- a command runs with the variables it was made with, no others.
    found.map(|revision| revision.environment)
}

/// What the bypass token a request names by `id` opens, when it names one this project has.
async fn bypass_scope<S: Stores>(
    state: &AppState<S>,
    team: &weft_domain::TeamId,
    name: &str,
    id: Option<&str>,
) -> Option<TokenScope> {
    let project = state.projects().get(team, name).await.ok()?;
    let tokens = state.bypass().list(&project.id).await.ok()?;
    tokens.into_iter().find(|kept| Some(kept.id.as_str()) == id).map(|kept| kept.scope)
}

const fn production_if(touches_production: bool) -> Reach {
    if touches_production { Reach::Production } else { Reach::Previews }
}

#[cfg(test)]
#[path = "scopes_tests.rs"]
mod tests;

//! Holds an agent token to its scope (decision 0030), and an app's own key to what it may do (decision 0057), in
//! front of every API route. What a request needs comes
//! from its operation's `Guard` in the contract, read with the request's own project, branch or environments;
//! whether the token reaches that is the domain's rule (`weft_domain::allows`). People's and the operator's
//! tokens pass straight through, but for the control plane's own operations (`Guard::Operator`), which only the
//! operator's token reaches.

use axum::body::{Body, Bytes};
use axum::extract::{FromRequestParts, MatchedPath, RawPathParams, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use weft_contracts::{ErrorCode, Guard, operation_at};
use weft_domain::{AppAsks, Caller, EnvTarget, Needs, Reach, TokenScope, allows};

use crate::http::{Failure, Team};
use crate::state::{AppState, Stores};

/// Why anyone but the operator is refused the control plane's own operations.
pub(crate) const ONLY_THE_OPERATOR: &str = "only the control plane's operator, with its own token, may do this: \
     it spans every team's servers";

/// The most of a body read to see what it asks for: far more than any request to the API needs.
const LONGEST_BODY: usize = 1 << 20;

pub(crate) async fn hold_agents_to_their_scope<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let matched = request.extensions().get::<MatchedPath>().map(|path| path.as_str().to_owned());
    let guard = matched.as_deref().and_then(|path| guard_at(request.method().as_str(), path));
    let caller = request.extensions().get::<Caller>();
    if guard == Some(Guard::Operator) && !matches!(caller, Some(Caller::Operator)) {
        return Failure::new(ErrorCode::Forbidden, ONLY_THE_OPERATOR).into_response();
    }
    let held = match caller {
        Some(Caller::Agent { scope, .. }) => Held::Agent(scope.clone()),
        Some(Caller::App(key)) => Held::App(key.clone()),
        _ => return next.run(request).await,
    };
    let team = request.extensions().get::<Team>().map(|team| team.0.clone());
    let (mut parts, body) = request.into_parts();
    let params = match RawPathParams::from_request_parts(&mut parts, &()).await {
        Ok(params) => params,
        Err(rejection) => return rejection.into_response(),
    };
    let param = |name: &str| params.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_owned());
    // A folder's archive (up to 100 MB) passes unread: its guard reads nothing of the body.
    let (body, bytes) = if guard == Some(Guard::Upload) {
        (body, Bytes::new())
    } else {
        let Ok(bytes) = axum::body::to_bytes(body, LONGEST_BODY).await else {
            return Failure::new(ErrorCode::InvalidInput, "the request is too large").into_response();
        };
        (Body::from(bytes.clone()), bytes)
    };
    let project = param("name");
    let verdict = match held {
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
            let environment = param("environment");
            // Which branch is production's is the project's own (decision 0065), read as the request arrives;
            // a project that cannot be read leaves it unknown, which is taken as production.
            let production_branch = match (guard, &team, project.as_deref()) {
                (Some(Guard::Branch), Some(team), Some(name)) => {
                    state.projects().get(team, name).await.ok().map(|found| found.production_branch)
                }
                _ => None,
            };
            let deployment = match (guard, &team, project.as_deref()) {
                (Some(Guard::Run), Some(team), Some(name)) => {
                    deployment_environment(&state, team, name, &bytes).await
                }
                _ => None,
            };
            let asked = Asked {
                environment: environment.as_deref(),
                production_branch: production_branch.as_deref(),
                deployment,
            };
            let needs = guard.map_or(Needs::Team, |guard| needs(guard, project, asked, &bytes));
            allows(&scope, &needs).map_err(|refused| refused.to_string())
        }
    };
    if let Err(why) = verdict {
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    next.run(Request::from_parts(parts, body)).await
}

/// The guard of the route at `path`: its operation's, or, for the route a folder's archive is sent to (decision
/// 0096), which hands out no operation of its own, the upload's.
fn guard_at(method: &str, path: &str) -> Option<Guard> {
    let (send_method, send_path) = weft_contracts::uploads::SEND_ROUTE;
    if method == send_method.as_str() && path == send_path {
        return Some(Guard::Upload);
    }
    operation_at(method, path).map(|op| op.guard)
}

/// Whose token a request carries, of the two this holds.
enum Held {
    Agent(weft_domain::AgentScope),
    App(weft_domain::AppKey),
}

/// What a request names beside its body: the environment in its path, its project's production branch, and the
/// environment of the deployment it names.
#[derive(Debug, Clone, Copy, Default)]
struct Asked<'a> {
    environment: Option<&'a str>,
    production_branch: Option<&'a str>,
    deployment: Option<EnvTarget>,
}

/// What a request needs, from its operation's guard and what it asks for. Anything that cannot be read is
/// taken to touch production, so an unreadable request is never let through on a previews token.
fn needs(guard: Guard, project: Option<String>, asked: Asked<'_>, body: &Bytes) -> Needs {
    let reach = match guard {
        Guard::Anyone => return Needs::Nothing,
        Guard::Team | Guard::Operator => return Needs::Team,
        Guard::Read | Guard::Upload => Reach::Previews,
        Guard::Production | Guard::Jobs | Guard::Blobs => Reach::Production,
        Guard::Branch => {
            // Left out, it deploys the production branch; with the project's branch unknown, it may be it.
            let branch = field(body, "branch");
            production_if(match (branch, asked.production_branch) {
                (Some(branch), Some(production)) => branch == production,
                _ => true,
            })
        }
        Guard::Environments => {
            // As the handler reads it: left out means both; what does not parse is taken as production.
            // `env.copy_from` names a single `environment` instead of `environments`.
            let listed = field(body, "environments").or_else(|| field(body, "environment"));
            let targets = EnvTarget::parse_list(&listed.unwrap_or_default());
            production_if(targets.map_or(true, |targets| targets.contains(&EnvTarget::Production)))
        }
        Guard::Environment => production_if(asked.environment != Some(EnvTarget::Preview.as_str())),
        // Left out, it runs against production; named, against the deployment's own environment, read as the
        // request arrives (unknown is taken as production).
        Guard::Run => production_if(asked.deployment != Some(EnvTarget::Preview)),
        Guard::BypassScope => {
            let scope = TokenScope::parse(&field(body, "scope").unwrap_or_default());
            production_if(scope != Some(TokenScope::Previews))
        }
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
    body: &Bytes,
) -> Option<EnvTarget> {
    let id = weft_domain::RevisionId::parse(&field(body, "deployment")?).ok()?;
    let project = state.projects().get(team, name).await.ok()?;
    state.deployments().get(&project.id, &id).await.ok().flatten().map(|revision| revision.environment)
}

const fn production_if(touches_production: bool) -> Reach {
    if touches_production { Reach::Production } else { Reach::Previews }
}

/// A text field of a JSON body; `None` when it is left out, empty, or the body is empty.
fn field(body: &Bytes, name: &str) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_slice(body).ok()?;
    value.get(name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
}

#[cfg(test)]
#[path = "scopes_tests.rs"]
mod tests;

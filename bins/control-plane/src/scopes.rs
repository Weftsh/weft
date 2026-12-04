//! Holds an agent token to its scope (decision 0030), and an app's own key to what it may do (decision 0057), in
//! front of every API route. What a request needs comes
//! from its operation's `Guard` in the contract, read with the request's own project, branch or environments;
//! whether the token reaches that is the domain's rule (`weft_domain::allows`). People's and the operator's
//! tokens pass straight through.

use axum::body::{Body, Bytes};
use axum::extract::{FromRequestParts, MatchedPath, RawPathParams, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use weft_contracts::{ErrorCode, Guard, operation_at};
use weft_domain::{AppAsks, Caller, EnvTarget, Needs, Reach, TokenScope, allows};

use crate::http::Failure;
use crate::state::{AppState, PRODUCTION_BRANCH, Stores};

/// The most of a body read to see what it asks for: far more than any request to the API needs.
const LONGEST_BODY: usize = 1 << 20;

pub(crate) async fn hold_agents_to_their_scope<S: Stores>(
    State(_state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let held = match request.extensions().get::<Caller>() {
        Some(Caller::Agent { scope, .. }) => Held::Agent(scope.clone()),
        Some(Caller::App(key)) => Held::App(key.clone()),
        _ => return next.run(request).await,
    };
    let guard = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|path| operation_at(request.method().as_str(), path.as_str()))
        .map(|op| op.guard);
    let (mut parts, body) = request.into_parts();
    let params = match RawPathParams::from_request_parts(&mut parts, &()).await {
        Ok(params) => params,
        Err(rejection) => return rejection.into_response(),
    };
    let param = |name: &str| params.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_owned());
    let Ok(bytes) = axum::body::to_bytes(body, LONGEST_BODY).await else {
        return Failure::new(ErrorCode::InvalidInput, "the request is too large").into_response();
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
            let needs =
                guard.map_or(Needs::Team, |guard| needs(guard, project, environment.as_deref(), &bytes));
            allows(&scope, &needs).map_err(|refused| refused.to_string())
        }
    };
    if let Err(why) = verdict {
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    next.run(Request::from_parts(parts, Body::from(bytes))).await
}

/// Whose token a request carries, of the two this holds.
enum Held {
    Agent(weft_domain::AgentScope),
    App(weft_domain::AppKey),
}

/// What a request needs, from its operation's guard and what it asks for. Anything that cannot be read is
/// taken to touch production, so an unreadable request is never let through on a previews token.
fn needs(guard: Guard, project: Option<String>, environment: Option<&str>, body: &Bytes) -> Needs {
    let reach = match guard {
        Guard::Anyone => return Needs::Nothing,
        Guard::Team => return Needs::Team,
        Guard::Read => Reach::Previews,
        Guard::Production | Guard::Jobs | Guard::Blobs => Reach::Production,
        Guard::Branch => {
            let branch = field(body, "branch");
            production_if(branch.is_none_or(|branch| branch == PRODUCTION_BRANCH))
        }
        Guard::Environments => {
            // As the handler reads it: left out means both; what does not parse is taken as production.
            let targets = EnvTarget::parse_list(&field(body, "environments").unwrap_or_default());
            production_if(targets.map_or(true, |targets| targets.contains(&EnvTarget::Production)))
        }
        Guard::Environment => production_if(environment != Some(EnvTarget::Preview.as_str())),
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

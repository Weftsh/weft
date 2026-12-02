//! The HTTP API: the routes in `weft_contracts::OPERATIONS`, behind a bearer token.

mod agent;
mod bypass;
mod deployments;
mod domains;
mod env;
mod failure;
mod github;
mod logs;
mod projects;
mod servers;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use weft_contracts::ErrorCode;

use self::failure::Failure;
use crate::state::{AppState, Stores};

pub fn router<S: Stores>(state: AppState<S>) -> Router {
    let api = Router::new()
        .route("/v1/projects", post(projects::create::<S>).get(projects::list::<S>))
        .route("/v1/projects/{name}", get(projects::show::<S>).put(projects::update::<S>))
        .route("/v1/projects/{name}/deployments", post(deployments::start::<S>).get(deployments::list::<S>))
        .route("/v1/projects/{name}/deployments/{id}/promote", post(deployments::promote::<S>))
        .route("/v1/projects/{name}/rollback", post(deployments::rollback::<S>))
        .route("/v1/projects/{name}/env", get(env::list::<S>))
        .route("/v1/projects/{name}/env/{key}", put(env::set::<S>).delete(env::unset::<S>))
        .route("/v1/projects/{name}/env/values/{environment}", get(env::pull::<S>))
        .route("/v1/projects/{name}/logs", get(logs::get::<S>))
        .route("/v1/projects/{name}/bypass-tokens", post(bypass::create::<S>).get(bypass::list::<S>))
        .route("/v1/projects/{name}/bypass-tokens/{id}", axum::routing::delete(bypass::revoke::<S>))
        .route("/v1/projects/{name}/domains", post(domains::add::<S>).get(domains::list::<S>))
        .route("/v1/projects/{name}/domains/{domain}", axum::routing::delete(domains::remove::<S>))
        .route("/v1/servers", get(servers::list::<S>))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token::<S>));
    let agents = Router::new()
        .route("/v1/agent/routes", get(agent::routes::<S>))
        .route("/v1/agent/claim", post(agent::claim::<S>))
        .route("/v1/agent/jobs/{id}/renew", post(agent::renew::<S>))
        .route("/v1/agent/jobs/{id}/report", post(agent::report::<S>))
        .route("/v1/agent/logs", post(logs::record::<S>))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_agent_token::<S>));
    // GitHub's deliveries carry no token: their signature is their credential, checked in the handler.
    let webhooks = Router::new().route("/v1/webhooks/github", post(github::deliver::<S>));
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .merge(api)
        .merge(agents)
        .merge(webhooks)
        .with_state(state)
}

async fn require_token<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    if bearer(&request).is_some_and(|token| same(token.as_bytes(), state.token.as_bytes())) {
        return next.run(request).await;
    }
    Failure::new(ErrorCode::Unauthorized, "send `Authorization: Bearer <token>` with a valid token")
        .into_response()
}

/// Agents use their own token, so a user token can never act as a server and the other way round.
async fn require_agent_token<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(expected) = state.agent_token.as_deref() else {
        return Failure::new(ErrorCode::Unauthorized, "agents are not enabled: set WEFT_AGENT_TOKEN")
            .into_response();
    };
    if bearer(&request).is_some_and(|token| same(token.as_bytes(), expected.as_bytes())) {
        return next.run(request).await;
    }
    Failure::new(
        ErrorCode::Unauthorized,
        "send `Authorization: Bearer <agent token>` with a valid agent token",
    )
    .into_response()
}

fn bearer(request: &Request) -> Option<&str> {
    request.headers().get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

/// Compares in time that depends only on the length, so a token cannot be guessed byte by byte.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod tests;

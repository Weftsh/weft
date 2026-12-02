//! The HTTP API: the routes in `weft_contracts::OPERATIONS`, behind a bearer token (the operator's, or a
//! member's personal token); and the sign-in pages a browser uses (decision 0013).

mod access;
mod agent;
mod bypass;
mod cli_login;
mod clouds;
mod cookies;
mod deployments;
mod domains;
mod env;
mod failure;
mod github;
mod import;
mod logs;
mod members;
mod pages;
mod preview_sign_in;
mod projects;
mod servers;
mod sign_in;
mod tokens;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use weft_contracts::ErrorCode;
use weft_domain::Caller;

pub(crate) use self::failure::Failure;
use crate::state::{AppState, Stores};

pub fn router<S: Stores>(state: AppState<S>) -> Router {
    let api = Router::new()
        .route("/v1/projects", post(projects::create::<S>).get(projects::list::<S>))
        .route("/v1/projects/{name}", get(projects::show::<S>).put(projects::update::<S>))
        .route("/v1/projects/{name}/access", get(access::show::<S>))
        .route("/v1/projects/{name}/access/allow", post(access::allow::<S>))
        .route("/v1/projects/{name}/access/deny", post(access::deny::<S>))
        .route("/v1/projects/{name}/access/production", put(access::protect_production::<S>))
        .route("/v1/projects/{name}/share", post(access::share::<S>))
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
        .route("/v1/servers", get(servers::list::<S>).post(servers::connect::<S>))
        .route("/v1/servers/{id}/install-script", get(servers::install_script_of::<S>))
        .route("/v1/servers/{id}/install", post(servers::install::<S>))
        .route("/v1/servers/{id}", delete(clouds::destroy_server::<S>))
        .route("/v1/servers/{id}/labels", put(servers::label::<S>))
        .route("/v1/clouds", get(clouds::list::<S>).post(clouds::connect::<S>))
        .route("/v1/clouds/{provider}", delete(clouds::disconnect::<S>))
        .route("/v1/clouds/{provider}/scaling", put(clouds::scaling::<S>))
        .route("/v1/activity", get(clouds::activity::<S>))
        .route("/v1/clouds/{provider}/servers", post(clouds::create_server::<S>))
        .route("/v1/me", get(members::whoami::<S>))
        .route("/v1/import/vercel", post(import::vercel::<S>))
        .route("/v1/members", post(members::add::<S>).get(members::list::<S>))
        .route("/v1/members/{login}", axum::routing::delete(members::remove::<S>))
        .route("/v1/tokens", post(tokens::create::<S>).get(tokens::list::<S>))
        .route("/v1/tokens/{id}", delete(tokens::revoke::<S>))
        // Inside the token check (layers added later run first), so both see who called. An agent token is
        // held to its scope innermost, so a request it may not make is neither run nor counted.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::scopes::hold_agents_to_their_scope::<S>,
        ))
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::analytics::capture_operations::<S>))
        // Outside the counting, so an answer given again is neither run nor counted twice (decision 0031).
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::idempotency::once_per_key::<S>))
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
    // Pages for a browser: their credential is the session cookie they set.
    let pages = Router::new()
        .route("/v1/auth/github", get(sign_in::start::<S>))
        .route("/v1/auth/github/callback", get(sign_in::callback::<S>))
        .route(sign_in::SIGNED_IN, get(sign_in::signed_in::<S>))
        .route("/v1/auth/cli", get(cli_login::confirm::<S>).post(cli_login::grant::<S>))
        .route(weft_contracts::SIGN_IN_PATH, get(preview_sign_in::sign_in::<S>));
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .merge(api)
        .merge(agents)
        .merge(webhooks)
        .merge(pages)
        .with_state(state)
}

/// The operator's token, the personal token of someone still on the team, or an agent token that has not run
/// out (held to its scope further in); the caller goes with the request for the handlers that ask who it is.
async fn require_token<S: Stores>(
    State(state): State<AppState<S>>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(&request).map(str::to_owned) else { return unauthorized() };
    let caller = if same(token.as_bytes(), state.token.as_bytes()) {
        Caller::Operator
    } else {
        match state.accounts().caller_for(&state.team, &token).await {
            Ok(Some(caller)) => caller,
            Ok(None) => return unauthorized(),
            Err(error) => return Failure::from(error).into_response(),
        }
    };
    request.extensions_mut().insert(caller);
    next.run(request).await
}

fn unauthorized() -> Response {
    Failure::new(
        ErrorCode::Unauthorized,
        "send `Authorization: Bearer <token>` with a valid token: run `weft login`, or use the operator's token",
    )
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
pub(super) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "analytics_tests.rs"]
mod analytics_tests;

#[cfg(test)]
mod sign_in_tests;

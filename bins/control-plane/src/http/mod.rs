//! The HTTP API: the routes in `weft_contracts::OPERATIONS`, behind a bearer token (the operator's, a member's
//! personal token, an agent token) or a browser's sign-in session; the sign-in pages a browser uses (decision
//! 0013); and the dashboard's files (decision 0042).

mod abuse;
mod access;
mod agent;
mod agent_caller;
mod agent_updates;
mod alerts;
mod allowance;
mod api_limits;
mod app_key;
mod app_states;
mod auth;
mod billing;
mod blobs;
mod bypass;
mod call_signature;
mod canonical;
#[cfg(test)]
mod canonical_tests;
mod challenges;
mod cli_login;
mod cloud_sizes;
mod clouds;
mod cookies;
mod dashboard;
mod deliveries;
pub(crate) mod deployments;
mod diagnose;
mod disk;
mod domains;
mod drain;
mod edge;
mod env;
mod env_export;
mod failure;
mod feedback;
mod firewall;
mod github;
mod github_app;
mod hygiene;
mod import;
mod jobs;
mod logs;
mod mcp_http;
mod members;
mod metrics;
mod networks;
mod oauth;
mod oauth_consent;
mod openapi;
mod page_policy;
mod pages;
mod preview_sign_in;
mod production_key;
pub(crate) mod projects;
mod referrals;
mod related;
mod report;
mod router_links;
mod routing_calls;
mod routing_edge;
mod routing_edge_spreads;
mod routing_moves;
mod routing_routers;
mod routing_spreads;
mod routing_table;
mod runs;
mod secret_key;
mod server_key;
mod server_list;
mod servers;
mod share_links;
mod sign_in;
mod smoke;
mod ssh_keys;
mod storage;
mod team;
mod tokens;
pub(crate) mod tools;
mod uploads;
mod uptime;

use axum::Router;
use axum::middleware;
use axum::routing::{delete, get, post, put};

pub(crate) use self::failure::Failure;
pub(crate) use self::team::Team;
use crate::state::{AppState, Stores};

/// A project's firewall, background jobs, one-off commands, blobs and uploads, and the team's private networks, each
/// module's own routes.
fn project_parts<S: Stores>() -> Router<AppState<S>> {
    let parts = firewall::routes::<S>().merge(jobs::routes::<S>()).merge(runs::routes::<S>());
    let parts = parts.merge(blobs::routes::<S>()).merge(uploads::routes::<S>());
    parts.merge(networks::routes::<S>())
}

/// Environment variables: list, set, unset, pull, same-team copy, encrypted export (decision 0200).
fn env_routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/env", get(env::list::<S>))
        .route("/v1/projects/{name}/env/copy-from", post(env::copy_from::<S>))
        .route("/v1/projects/{name}/env/export", post(env_export::export::<S>))
        .route("/v1/projects/{name}/env/{key}", put(env::set::<S>).delete(env::unset::<S>))
        .route("/v1/projects/{name}/env/values/{environment}", get(env::pull::<S>))
}

/// What agents call (`weft_contracts::AGENT_ROUTES`), each with a server's key or the agents' token.
fn agent_routes<S: Stores>(state: &AppState<S>) -> Router<AppState<S>> {
    Router::new()
        .route("/v1/agent/routes", get(routing_table::routes::<S>))
        .route("/v1/agent/claim", post(agent::claim::<S>))
        .route("/v1/agent/jobs/{id}/renew", post(agent::renew::<S>))
        .route("/v1/agent/jobs/{id}/report", post(agent::report::<S>))
        .merge(deliveries::routes::<S>())
        .route("/v1/agent/logs", post(logs::record::<S>))
        .route("/v1/agent/metrics", post(metrics::record::<S>))
        .route("/v1/agent/disk", post(disk::record::<S>))
        .route(weft_contracts::HYGIENE_ROUTE.1, post(hygiene::record::<S>))
        .route(weft_contracts::APPS_ROUTE.1, post(app_states::record::<S>))
        .route("/v1/agent/smoke-tests", post(smoke::record::<S>))
        .route("/v1/agent/storage", get(storage::for_agent::<S>))
        .route(weft_contracts::uploads::FETCH_ROUTE.1, get(uploads::fetch::<S>))
        .route(
            weft_contracts::challenges::KEEP_ROUTE.1,
            put(challenges::keep::<S>).delete(challenges::take_back::<S>),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), agent_caller::require_agent::<S>))
}

/// The cloud accounts' routes: connecting, disconnecting, scaling, the limit, and the server size.
fn cloud_routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/clouds", get(clouds::list::<S>).post(clouds::connect::<S>))
        .route("/v1/clouds/{provider}", delete(clouds::disconnect::<S>))
        .route("/v1/clouds/{provider}/scaling", put(clouds::scaling::<S>))
        .route("/v1/clouds/{provider}/limit", put(clouds::limit::<S>))
        .merge(cloud_sizes::routes::<S>())
}

pub fn router<S: Stores>(state: AppState<S>) -> Router {
    let api = Router::new()
        .route("/v1/projects", post(projects::create::<S>).get(projects::list::<S>))
        .route("/v1/projects/{name}", get(projects::show::<S>).put(projects::update::<S>))
        .route("/v1/projects/{name}", delete(projects::delete::<S>))
        .merge(access::routes::<S>())
        .merge(share_links::routes::<S>())
        .merge(production_key::routes::<S>())
        .merge(project_parts::<S>())
        .merge(agent_updates::routes::<S>())
        .merge(secret_key::routes::<S>())
        .merge(abuse::routes::<S>())
        .route("/v1/projects/{name}/deployments", post(deployments::start::<S>).get(deployments::list::<S>))
        .route("/v1/projects/{name}/deployments/{id}/promote", post(deployments::promote::<S>))
        .route("/v1/projects/{name}/deployments/{id}/logs", get(logs::build::<S>))
        .route("/v1/projects/{name}/rollback", post(deployments::rollback::<S>))
        .merge(env_routes::<S>())
        .route("/v1/projects/{name}/logs", get(logs::get::<S>))
        .route("/v1/projects/{name}/logs/whole", get(router_links::whole_log::<S>))
        .route("/v1/projects/{name}/metrics/full", get(router_links::full_metrics::<S>))
        .route("/v1/projects/{name}/metrics", get(metrics::get::<S>))
        .route("/v1/projects/{name}/uptime", get(uptime::get::<S>))
        .route("/v1/projects/{name}/bypass-tokens", post(bypass::create::<S>).get(bypass::list::<S>))
        .route("/v1/projects/{name}/bypass-tokens/{id}", axum::routing::delete(bypass::revoke::<S>))
        .route("/v1/projects/{name}/domains", post(domains::add::<S>).get(domains::list::<S>))
        .route("/v1/projects/{name}/domains/{domain}", axum::routing::delete(domains::remove::<S>))
        .route("/v1/servers", get(server_list::list::<S>).post(servers::connect::<S>))
        .route("/v1/servers/{id}/install-script", get(servers::install_script_of::<S>))
        .route("/v1/servers/{id}/diagnose", get(diagnose::diagnose::<S>))
        .route("/v1/servers/{id}/install", post(servers::install::<S>))
        .route("/v1/servers/{id}/remove", post(servers::remove::<S>))
        .route("/v1/servers/{id}/drain", post(drain::drain::<S>))
        .route("/v1/servers/{id}/undrain", post(drain::undrain::<S>))
        .route("/v1/servers/{id}/rotate-key", post(ssh_keys::rotate::<S>))
        .route("/v1/servers/{id}/revoke-key", post(ssh_keys::revoke::<S>))
        .route("/v1/servers/{id}", delete(clouds::destroy_server::<S>))
        .route("/v1/servers/{id}/labels", put(servers::label::<S>))
        .merge(cloud_routes::<S>())
        .route("/v1/activity", get(clouds::activity::<S>))
        .route("/v1/edge", get(edge::show::<S>).post(edge::enable::<S>).delete(edge::disable::<S>))
        .route("/v1/billing", get(billing::show::<S>))
        .route("/v1/billing/checkout", post(billing::checkout::<S>))
        .route("/v1/billing/portal", post(billing::portal::<S>))
        .merge(referrals::routes::<S>())
        .route("/v1/github/repositories", get(github_app::repositories::<S>))
        .route(
            "/v1/storage",
            get(storage::show::<S>).put(storage::connect::<S>).delete(storage::disconnect::<S>),
        )
        .route("/v1/storage/policy", get(storage::policy))
        .route("/v1/clouds/{provider}/servers", post(clouds::create_server::<S>))
        .route("/v1/me", get(members::whoami::<S>))
        .route("/v1/import/vercel", post(import::vercel::<S>))
        .route("/v1/members", post(members::add::<S>).get(members::list::<S>))
        .route("/v1/members/{login}", axum::routing::delete(members::remove::<S>))
        .route("/v1/tokens", post(tokens::create::<S>).get(tokens::list::<S>))
        .route("/v1/tokens/{id}", delete(tokens::revoke::<S>))
        .merge(alerts::routes::<S>())
        // Inside the token check (layers added later run first), so both see who called. An agent token is
        // held to its scope innermost, so a request it may not make is neither run nor counted.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::scopes::hold_agents_to_their_scope::<S>,
        ))
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::analytics::capture_operations::<S>))
        // Outside the counting, so an answer given again is neither run nor counted twice (decision 0031).
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::idempotency::once_per_key::<S>))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::require_token::<S>));
    let agents = agent_routes(&state);
    // MCP's authenticated calls go to the API; keyless tools go to `/api/tools/*` (decisions 0161, 0208).
    let tools = tools::routes::<S>().with_state(state.clone());
    let mcp = mcp_http::routes::<S>(api.clone().with_state(state.clone()), tools);
    Router::new()
        .merge(open::<S>())
        .merge(api)
        .merge(mcp)
        .merge(agents)
        .merge(webhooks::<S>())
        .merge(pages::<S>())
        // An answer of 500 or more is reported to error tracking (PostHog's `$exception`). As a
        // `route_layer`, MatchedPath is set so internal `/v1/...` templates (e.g. `/v1/agent/routes`) are kept.
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::errors::report_server_errors::<S>))
        // Everything else is the dashboard's (decision 0042), or the API's "no such operation".
        .fallback(dashboard::serve::<S>)
        // Fallback sits outside `route_layer`; the same middleware as an outer `.layer` still reports its 5xx
        // (and skips when the inner layer already did).
        .layer(middleware::from_fn_with_state(state.clone(), crate::errors::report_server_errors::<S>))
        // Every answer is never sniffed, and every page runs only its own inline scripts (decision 0120).
        .layer(middleware::map_response_with_state(state.clone(), page_policy::guard::<S>))
        .with_state(state)
}

/// GitHub's and Stripe's deliveries carry no token: their signature is their credential, checked in the handler.
fn webhooks<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/webhooks/github", post(github::deliver::<S>))
        .route("/v1/webhooks/stripe", post(billing::deliver::<S>))
}

/// What anyone may read, with no credential: whether the control plane is up, and its API's OpenAPI document.
fn open<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route(weft_contracts::openapi::OPENAPI_ROUTE, get(openapi::serve))
        // How an MCP client signs in, and the page where a person lets it in (decision 0161).
        .merge(oauth::routes::<S>())
        // Keyless weft.sh tools, proxied from Caddy on the marketing host.
        .merge(tools::routes::<S>())
}

/// Pages for a browser: their credential is the session cookie they set.
fn pages<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/auth/github", get(sign_in::start::<S>))
        .route("/v1/auth/github/callback", get(sign_in::callback::<S>))
        .route(github_app::INSTALLED, get(github_app::installed::<S>))
        .route(sign_in::SIGNED_IN, get(sign_in::signed_in::<S>))
        .route("/v1/auth/sign-out", post(sign_in::sign_out::<S>))
        .route("/v1/auth/cli", get(cli_login::confirm::<S>).post(cli_login::grant::<S>))
        .route(weft_contracts::SIGN_IN_PATH, get(preview_sign_in::sign_in::<S>))
        // Anyone's report of an app, with no account (decision 0089).
        .route("/report", get(report::form::<S>).post(report::send::<S>))
        // The link mailed to an address named for a team's alerts (decision 0100).
        .route("/alerts/confirm", get(alerts::confirming::<S>).post(alerts::confirm::<S>))
        // The dashboard's browser reports its unhandled errors here, same origin (error tracking).
        .route(
            crate::errors::CLIENT_ERRORS,
            post(crate::errors::client_error::<S>)
                .layer(axum::extract::DefaultBodyLimit::max(LARGEST_CLIENT_ERROR)),
        )
        // In-app dashboard feedback, posted same origin and forwarded to PostHog.
        .route(
            feedback::FEEDBACK,
            post(feedback::submit::<S>)
                .layer(axum::extract::DefaultBodyLimit::max(feedback::LARGEST_FEEDBACK_BODY)),
        )
}

/// The largest browser error report read, a little over what `/v1/client-errors` takes.
pub(super) const LARGEST_CLIENT_ERROR: usize = 32 * 1024;

/// Compares in time that depends only on the length, so a token cannot be guessed byte by byte.
pub(super) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
#[path = "secret_key_status_tests.rs"]
mod secret_key_status_tests;
#[cfg(test)]
#[path = "secret_key_tests.rs"]
mod secret_key_tests;

#[cfg(test)]
#[path = "analytics_tests.rs"]
mod analytics_tests;
#[cfg(test)]
#[path = "audit_tests.rs"]
mod audit_tests;

#[cfg(test)]
#[path = "heartbeat_tests.rs"]
mod heartbeat_tests;

#[cfg(test)]
mod alerts_tests;

#[cfg(test)]
mod report_tests;

#[cfg(test)]
mod sign_in_tests;

#[cfg(test)]
mod team_tests;

#[cfg(test)]
mod referrals_tests;

#[cfg(test)]
mod env_security_tests;

#[cfg(test)]
mod session_tests;

#[cfg(test)]
mod held_claim_tests;

#[cfg(test)]
mod dashboard_tests;

#[cfg(test)]
mod app_key_tests;
#[cfg(test)]
#[path = "deliveries_tests.rs"]
mod deliveries_tests;
#[cfg(test)]
#[path = "domains_tests.rs"]
mod domains_tests;
#[cfg(test)]
#[path = "firewall_tests.rs"]
mod firewall_tests;
#[cfg(test)]
#[path = "freeze_tests.rs"]
mod freeze_tests;
#[cfg(test)]
#[path = "jobs_tests.rs"]
mod jobs_tests;
#[cfg(test)]
#[path = "networks_tests.rs"]
mod networks_tests;
#[cfg(test)]
#[path = "production_branch_tests.rs"]
mod production_branch_tests;

#[cfg(test)]
mod abuse_tests;
#[cfg(test)]
mod agent_updates_tests;
#[cfg(test)]
mod app_states_tests;
#[cfg(test)]
mod build_log_tests;
#[cfg(test)]
mod clouds_tests;
#[cfg(test)]
mod deployment_tests;
#[cfg(test)]
mod diagnose_tests;
#[cfg(test)]
mod disk_tests;
#[cfg(test)]
mod hygiene_tests;
#[cfg(test)]
mod metrics_tests;
#[cfg(test)]
mod moves_tests;
#[cfg(test)]
mod router_links_tests;
#[cfg(test)]
mod runs_tests;
#[cfg(test)]
mod server_list_tests;
#[cfg(test)]
mod smoke_tests;
#[cfg(test)]
mod spreads_tests;
#[cfg(test)]
mod uploads_tests;
#[cfg(test)]
mod uptime_tests;

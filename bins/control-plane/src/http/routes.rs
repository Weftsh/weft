//! Route wiring for the control plane HTTP API: token-gated operations, agent calls, open
//! discovery, webhooks, and browser pages. Kept apart from `mod.rs`'s module list so that file
//! stays under the 400-line static check.

use axum::Router;
use axum::middleware;
use axum::routing::{delete, get, post, put};

use super::{
    LARGEST_CLIENT_ERROR, abuse, access, add_member, agent, agent_caller, agent_report, agent_services,
    agent_updates, alerts, app_states, asked_at_github, auth, billing, blobs, bypass, challenges, cli_login,
    cloud_sizes, clouds, dashboard, deliveries, demo_entry, deployments, diagnose, disk, domains, drain,
    edge, env, feedback, firewall, github, github_app, gone_builds, hooks, hygiene, import, jobs, join, logs,
    marketplace, mcp_http, members, metrics, networks, oauth, openapi, page_policy, preview_sign_in,
    previews, production_key, project_list, project_stop, projects, referrals, report, router_links,
    routing_table, runs, seals, secret_key, server_list, servers, share_links, sign_in, smoke, ssh_keys,
    storage, tokens, tools, uploads, uptime, weft_lines,
};
use crate::claim_places::in_their_share;
use crate::state::{AppState, Stores};

/// The most a stranger may send, unless a route says otherwise for itself: a sign-in's or a report's form, or a client's
/// registration, is a few KB, and axum's own limit (2 MB) is for callers the control plane knows.
const LARGEST_OPEN_BODY: usize = 64 * 1024;

/// A project's firewall, background jobs, one-off commands, blobs and uploads, previews removed, and the team's private networks, each
/// module's own routes.
fn project_parts<S: Stores>() -> Router<AppState<S>> {
    let parts = firewall::routes::<S>().merge(jobs::routes::<S>()).merge(runs::routes::<S>());
    let parts = parts.merge(blobs::routes::<S>()).merge(uploads::routes::<S>());
    let parts = parts.merge(networks::routes::<S>()).merge(previews::routes::<S>());
    let parts = parts.merge(marketplace::routes::<S>());
    parts.merge(hooks::routes::<S>())
}

/// What agents call (`weft_contracts::AGENT_ROUTES`), each with a server's key or the agents' token.
fn agent_routes<S: Stores>(state: &AppState<S>) -> Router<AppState<S>> {
    Router::new()
        .route("/v1/agent/routes", get(routing_table::routes::<S>))
        .route("/v1/agent/claim", post(agent::claim::<S>))
        .route("/v1/agent/jobs/{id}/renew", post(agent::renew::<S>))
        .route("/v1/agent/jobs/{id}/report", post(agent_report::report::<S>))
        .merge(deliveries::routes::<S>())
        .route("/v1/agent/logs", post(logs::record::<S>))
        .route("/v1/agent/metrics", post(metrics::record::<S>))
        .route("/v1/agent/disk", post(disk::record::<S>))
        .route(weft_contracts::HYGIENE_ROUTE.1, post(hygiene::record::<S>))
        .merge(weft_lines::routes::<S>())
        .route(weft_contracts::gone_builds::GONE_BUILDS_ROUTE.1, post(gone_builds::gone::<S>))
        .route(weft_contracts::APPS_ROUTE.1, post(app_states::record::<S>))
        .route("/v1/agent/smoke-tests", post(smoke::record::<S>))
        .route("/v1/agent/storage", get(storage::for_agent::<S>))
        .route("/v1/agent/services", get(agent_services::to_run::<S>).post(agent_services::record::<S>))
        .route(weft_contracts::seals::SEAL_ROUTE.1, post(seals::seal::<S>))
        .route(weft_contracts::uploads::FETCH_ROUTE.1, get(uploads::fetch::<S>))
        .route(
            weft_contracts::challenges::KEEP_ROUTE.1,
            put(challenges::keep::<S>).delete(challenges::take_back::<S>),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), agent_caller::require_agent::<S>))
        // Added after the key's check, so it is around it: a claim's is asked in the claims' share too.
        .route_layer(middleware::from_fn_with_state(state.clone(), in_their_share::<S>))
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

/// Every operation's route (`weft_contracts::OPERATIONS`), and the one a folder's archive is sent to.
pub(super) fn operations<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects", post(projects::create::<S>).get(project_list::list::<S>))
        .route("/v1/projects/{name}", get(projects::show::<S>).put(projects::update::<S>))
        .route("/v1/projects/{name}", delete(projects::delete::<S>))
        .merge(project_stop::routes::<S>())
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
        .merge(env::routes::<S>())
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
        .route("/v1/servers/{id}/weft-logs", put(servers::weft_logs::<S>))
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
}

pub fn router<S: Stores>(state: AppState<S>) -> Router {
    let api = operations::<S>()
        // Inside the token check (layers added later run first), so both see who called. An agent token is
        // held to its scope innermost, so a request it may not make is neither run nor counted.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::scopes::hold_agents_to_their_scope::<S>,
        ))
        // What the check on the scope and the handler read is read once, and has one reading.
        .route_layer(middleware::from_fn(crate::inputs::read_inputs))
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::analytics::capture_operations::<S>))
        // Outside the counting, so an answer given again is neither run nor counted twice (decision 0031).
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::idempotency::once_per_key::<S>))
        .route_layer(middleware::map_response(crate::timing::known))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::require_token::<S>))
        // Outside the token check, whose reads a caller waits for too. It sends the event the counting left.
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::timing::timed::<S>));
    let agents = agent_routes(&state);
    // MCP's authenticated calls go to the API; keyless tools go to `/api/tools/*` (decisions 0161, 0213).
    // A failure in there is reported in there: MCP's own answer around it is a 200.
    let reported = middleware::from_fn_with_state(state.clone(), crate::errors::report_server_errors::<S>);
    let tools = tools::routes(&state).route_layer(reported.clone()).with_state(state.clone());
    let asked = api.clone().route_layer(reported.clone()).with_state(state.clone());
    let mcp = mcp_http::routes::<S>(asked, tools);
    let strangers =
        open(&state).merge(pages::<S>()).layer(axum::extract::DefaultBodyLimit::max(LARGEST_OPEN_BODY));
    Router::new()
        .merge(strangers)
        .merge(api)
        .merge(mcp)
        .merge(agents)
        .merge(webhooks::<S>())
        // An answer of 500 or more is logged, and reported to error tracking (PostHog's `$exception`). As a
        // `route_layer`, MatchedPath is set so internal `/v1/...` templates (e.g. `/v1/agent/routes`) are kept.
        .route_layer(reported.clone())
        // Everything else is the dashboard's (decision 0042), or the API's "no such operation".
        .fallback(dashboard::serve::<S>)
        // Fallback sits outside `route_layer`; the same middleware as an outer `.layer` still reports its 5xx
        // (and skips when the inner layer already did).
        .layer(reported)
        // A change made with a browser's session comes from this control plane's own pages, whatever the route.
        .layer(middleware::from_fn_with_state(state.clone(), auth::hold_sessions_to_own_pages::<S>))
        // Every answer is never sniffed, and every page runs only its own inline scripts (decision 0120).
        .layer(middleware::map_response_with_state(state.clone(), page_policy::guard::<S>))
        // Outside all of them, so whatever any of them writes for a request has its id.
        .layer(middleware::from_fn_with_state(state.clone(), crate::requests::in_its_span::<S>))
        .with_state(state)
}

/// GitHub's and Stripe's deliveries carry no token: their signature is their credential, checked in the handler.
fn webhooks<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/webhooks/github", post(github::deliver::<S>))
        .route("/v1/webhooks/stripe", post(billing::deliver::<S>))
}

/// What anyone may read, with no credential: whether the control plane is up, and its API's OpenAPI document.
fn open<S: Stores>(state: &AppState<S>) -> Router<AppState<S>> {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route(weft_contracts::openapi::OPENAPI_ROUTE, get(openapi::serve))
        // How an MCP client signs in, and the page where a person lets it in (decision 0161).
        .merge(oauth::routes::<S>())
        // Keyless weft.sh tools, proxied from Caddy on the marketing host.
        .merge(tools::routes(state))
}

/// Pages for a browser: their credential is the session cookie they set.
fn pages<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .merge(sign_in::routes::<S>())
        .merge(demo_entry::routes::<S>())
        .merge(asked_at_github::routes::<S>())
        .merge(join::routes::<S>())
        .merge(add_member::routes::<S>())
        .route(github_app::INSTALLED, get(github_app::installed::<S>))
        .route("/v1/auth/cli", get(cli_login::confirm::<S>).post(cli_login::grant::<S>))
        .route(weft_contracts::CLI_TOKEN_PATH, post(cli_login::exchange::<S>))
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

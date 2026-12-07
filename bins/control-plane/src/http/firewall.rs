//! `firewall.show`, `firewall.block`, `firewall.allow`, `firewall.remove` and `firewall.limit` (decision 0056):
//! the addresses a project refuses or lets in alone, and how many requests each may send; and
//! `firewall.cloudflare`, Cloudflare in front of its custom domains (decision 0102). Routers get each
//! change with their next routing table, within seconds, and apply it before anything else.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use weft_application::firewall::{cloudflare, limit, removal, rule};
use weft_contracts::{ChangeIpRule, FirewallView, SetCloudflare, SetRateLimit};
use weft_domain::{FirewallChange, IpAction};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The six operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/firewall", get(show::<S>))
        .route("/v1/projects/{name}/firewall/block", post(block::<S>))
        .route("/v1/projects/{name}/firewall/allow", post(allow::<S>))
        .route("/v1/projects/{name}/firewall/remove", post(remove::<S>))
        .route("/v1/projects/{name}/firewall/limit", put(set_limit::<S>))
        .route("/v1/projects/{name}/firewall/cloudflare", put(set_cloudflare::<S>))
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<FirewallView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    Ok(Json(FirewallView::of(project.name.as_str(), &project.firewall)))
}

async fn change<S: Stores>(
    state: &AppState<S>,
    team: &weft_domain::TeamId,
    name: &str,
    change: FirewallChange,
) -> Result<Json<FirewallView>, Failure> {
    let (project, _) = state.projects().change_firewall(team, name, change).await?;
    Ok(Json(FirewallView::of(project.name.as_str(), &project.firewall)))
}

async fn block<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeIpRule>, JsonRejection>,
) -> Result<Json<FirewallView>, Failure> {
    let Json(input) = body?;
    change(&state, &team, &name, rule(&input.range, IpAction::Block)?).await
}

async fn allow<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeIpRule>, JsonRejection>,
) -> Result<Json<FirewallView>, Failure> {
    let Json(input) = body?;
    change(&state, &team, &name, rule(&input.range, IpAction::Allow)?).await
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeIpRule>, JsonRejection>,
) -> Result<Json<FirewallView>, Failure> {
    let Json(input) = body?;
    change(&state, &team, &name, removal(&input.range)?).await
}

async fn set_limit<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<SetRateLimit>, JsonRejection>,
) -> Result<Json<FirewallView>, Failure> {
    let Json(input) = body?;
    change(&state, &team, &name, limit(&input.requests, input.per.as_deref())?).await
}

async fn set_cloudflare<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<SetCloudflare>, JsonRejection>,
) -> Result<Json<FirewallView>, Failure> {
    let Json(input) = body?;
    change(&state, &team, &name, cloudflare(&input.state)?).await
}

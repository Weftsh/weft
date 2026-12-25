//! `edge.show`, `edge.enable` and `edge.disable` (decision 0086): one permanent address for every app of the team
//! in a connected cloud account, with automatic failover standby once a second server joins.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use weft_application::EdgeError;
use weft_contracts::{DomainView, EdgeShown, EdgeView, EnableEdge, ErrorCode};
use weft_domain::{EdgeRecord, TeamId, points_by_address};
use weft_ports::{Clock, ProjectStore, ProviderError};

use super::Team;
use super::agent::unavailable;
use super::clouds::kind_and_provider;
use super::domains::view as domain_view;
use super::failure::Failure;
use crate::state::{AppState, Stores};

impl From<EdgeError> for Failure {
    fn from(error: EdgeError) -> Self {
        // An address not taken back is said beside why it was made for nothing, which is what the answer is about.
        let why = if let EdgeError::NotGivenBack { why, .. } = &error { &**why } else { &error };
        let code = match why {
            EdgeError::Clouds(cloud) => return Self::from(cloud.clone()),
            EdgeError::Off | EdgeError::Provider { error: ProviderError::NotFound(_), .. } => {
                ErrorCode::NotFound
            }
            EdgeError::TooFew { .. }
            | EdgeError::AlreadyOn(_)
            | EdgeError::TurningOff { .. }
            | EdgeError::Changed { .. }
            | EdgeError::Busy => ErrorCode::Conflict,
            EdgeError::Provider { error: ProviderError::Refused(_) | ProviderError::Rejected(_), .. } => {
                ErrorCode::InvalidInput
            }
            EdgeError::Provider { .. }
            | EdgeError::NoAnswer { .. }
            | EdgeError::NotGivenBack { .. }
            | EdgeError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

pub(crate) fn view(edge: &EdgeRecord) -> EdgeView {
    EdgeView {
        cloud: edge.cloud.as_str().to_owned(),
        address: edge.address.to_string(),
        holder: edge.holder.as_ref().map(ToString::to_string),
        standby: edge.standby.as_ref().map(ToString::to_string),
        since: edge.since.as_millis(),
        ending: edge.ending.map(|at| at.as_millis()),
        given_back_at: edge.given_back_at().map(|at| at.as_millis()),
        repoint: Vec::new(),
    }
}

/// Each of the team's custom domains reached by address, with the record it needs now that its edge address goes back to
/// the provider: a person made its record by hand, and only they can change it.
async fn left_at_the_address<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
) -> Result<Vec<DomainView>, Failure> {
    let records = state.domain_records();
    let mut left = Vec::new();
    for project in state.projects.list(team).await.map_err(unavailable)? {
        let mut domains = state.custom_domains().list(&project).await?;
        domains.retain(|domain| points_by_address(domain, records.published));
        left.extend(records.of(&project, domains, state.clock.now()).await?.into_iter().map(domain_view));
    }
    Ok(left)
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<EdgeShown>, Failure> {
    let edge = state.edge(&team).get().await?;
    Ok(Json(EdgeShown { edge: edge.as_ref().map(view) }))
}

pub(super) async fn enable<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<EnableEdge>, JsonRejection>,
) -> Result<(StatusCode, Json<EdgeView>), Failure> {
    let Json(asked) = body?;
    let (kind, cloud) = kind_and_provider(&state, &asked.cloud)?;
    let edge = state.edge(&team).enable(cloud, kind).await?;
    // Every name of the team points at the address now, and its edge servers pass its requests on.
    state.changes.announce(Some(&team)).await;
    Ok((StatusCode::CREATED, Json(view(&edge))))
}

pub(super) async fn disable<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<EdgeView>, Failure> {
    let edge = state.edge(&team).disable().await?;
    state.changes.announce(Some(&team)).await;
    let repoint = left_at_the_address(&state, &team).await?;
    Ok(Json(EdgeView { repoint, ..view(&edge) }))
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "edge_loop_tests.rs"]
pub(super) mod loop_tests;

#[cfg(test)]
#[path = "edge_again_tests.rs"]
mod again_tests;

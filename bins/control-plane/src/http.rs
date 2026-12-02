//! The HTTP API: the routes in `weft_contracts::OPERATIONS`, behind a bearer token.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use weft_application::{NewProject, ProjectError};
use weft_contracts::{ApiError, CreateProject, ErrorCode, ProjectView};
use weft_ports::ProjectStore;

use crate::state::AppState;

pub fn router<P: ProjectStore + 'static>(state: AppState<P>) -> Router {
    let api = Router::new()
        .route("/v1/projects", post(create::<P>).get(list::<P>))
        .route("/v1/projects/{name}", get(show::<P>))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token::<P>));
    Router::new().route("/healthz", get(|| async { "ok" })).merge(api).with_state(state)
}

async fn create<P: ProjectStore + 'static>(
    State(state): State<AppState<P>>,
    body: Result<Json<CreateProject>, JsonRejection>,
) -> Result<(StatusCode, Json<ProjectView>), Failure> {
    let Json(input) =
        body.map_err(|rejection| Failure::new(ErrorCode::InvalidInput, rejection.body_text()))?;
    let new = NewProject { name: input.name, repo: input.repo };
    let project = state.projects().create(&state.team, &new).await?;
    Ok((StatusCode::CREATED, Json(ProjectView::of(&project, &state.platform_domain))))
}

async fn list<P: ProjectStore + 'static>(
    State(state): State<AppState<P>>,
) -> Result<Json<Vec<ProjectView>>, Failure> {
    let projects = state.projects().list(&state.team).await?;
    Ok(Json(projects.iter().map(|p| ProjectView::of(p, &state.platform_domain)).collect()))
}

async fn show<P: ProjectStore + 'static>(
    State(state): State<AppState<P>>,
    Path(name): Path<String>,
) -> Result<Json<ProjectView>, Failure> {
    let project = state.projects().get(&state.team, &name).await?;
    Ok(Json(ProjectView::of(&project, &state.platform_domain)))
}

async fn require_token<P>(State(state): State<AppState<P>>, request: Request, next: Next) -> Response {
    let presented = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    match presented {
        Some(token) if same(token.as_bytes(), state.token.as_bytes()) => next.run(request).await,
        _ => Failure::new(ErrorCode::Unauthorized, "send `Authorization: Bearer <token>` with a valid token")
            .into_response(),
    }
}

/// Compares in time that depends only on the length, so a token cannot be guessed byte by byte.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// An error response: the status from its code, and the `ApiError` body every client reads.
#[derive(Debug)]
pub(crate) struct Failure(ApiError);

impl Failure {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self(ApiError::new(code, message))
    }
}

impl From<ProjectError> for Failure {
    fn from(error: ProjectError) -> Self {
        let code = match &error {
            ProjectError::InvalidName(_) | ProjectError::InvalidRepo(_) => ErrorCode::InvalidInput,
            ProjectError::NameTaken(_) => ErrorCode::Conflict,
            ProjectError::NotFound(_) => ErrorCode::NotFound,
            ProjectError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.code.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(self.0)).into_response()
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;

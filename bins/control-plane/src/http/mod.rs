//! The HTTP API: the routes in `weft_contracts::OPERATIONS`, behind a bearer token.

mod deployments;
mod failure;
mod projects;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use weft_contracts::ErrorCode;
use weft_ports::{DeploymentStore, ProjectStore};

use self::failure::Failure;
use crate::state::AppState;

pub fn router<P, D>(state: AppState<P, D>) -> Router
where
    P: ProjectStore + 'static,
    D: DeploymentStore + 'static,
{
    let api = Router::new()
        .route("/v1/projects", post(projects::create::<P, D>).get(projects::list::<P, D>))
        .route("/v1/projects/{name}", get(projects::show::<P, D>))
        .route(
            "/v1/projects/{name}/deployments",
            post(deployments::start::<P, D>).get(deployments::list::<P, D>),
        )
        .route("/v1/projects/{name}/deployments/{id}/promote", post(deployments::promote::<P, D>))
        .route("/v1/projects/{name}/rollback", post(deployments::rollback::<P, D>))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token::<P, D>));
    Router::new().route("/healthz", get(|| async { "ok" })).merge(api).with_state(state)
}

async fn require_token<P, D>(State(state): State<AppState<P, D>>, request: Request, next: Next) -> Response {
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

#[cfg(test)]
mod tests;

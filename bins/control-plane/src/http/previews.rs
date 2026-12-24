//! `previews.remove` (decision 0258): a branch's preview removed at once. Whoever may deploy the branch may ask, also
//! while the project is taken down, which it stays.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::post;
use axum::{Extension, Json, Router};
use weft_contracts::{PreviewRemoved, RemovePreview};
use weft_domain::{Caller, RevisionId, Through};

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::audit::{self, AlsoNamed};
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route("/v1/projects/{name}/previews/remove", post(remove::<S>))
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    through: Option<Extension<Through>>,
    Path(name): Path<String>,
    body: Result<Json<RemovePreview>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(RemovePreview { branch }) = body?;
    let project = state.projects().get(&team, &name).await?;
    let by = audit::by(&caller, through.as_deref());
    let done = state.deployments().remove_preview(&project, &branch, by).await?;
    if !done.removed.is_empty() {
        state.tell_pull_requests(&project.id, &branch);
    }
    let ids = |all: &[RevisionId]| all.iter().map(ToString::to_string).collect();
    let also = AlsoNamed(format!("branch {branch}"));
    let (removed, kept_for_production) = (ids(&done.removed), ids(&done.kept));
    let there = !done.removed.is_empty();
    let mut response = removal(there, PreviewRemoved { branch, removed, kept_for_production });
    response.extensions_mut().insert(also);
    Ok(response)
}

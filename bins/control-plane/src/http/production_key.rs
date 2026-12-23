//! `app_key.get` and `app_key.rotate` (decision 0187): how production's own key (`WEFT_TOKEN`) stands, and the key
//! rotated alone when it leaked. From the rotation's answer on, every older production key is refused (`auth.rs`),
//! and production is deployed again, as a change of its variables deploys it, so its app is given the new one.

use std::collections::BTreeSet;

use axum::extract::{Extension, Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use weft_application::KeyStanding;
use weft_contracts::{AppKeyRotated, AppKeyView};
use weft_domain::{Caller, EnvTarget, Project, RevisionId};
use weft_ports::DeploymentStore;

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/app-key", get(show::<S>))
        .route("/v1/projects/{name}/app-key/rotate", post(rotate::<S>))
}

fn view(project: &Project, standing: KeyStanding, preview: Option<RevisionId>) -> AppKeyView {
    let rotated = standing.production.rotated;
    AppKeyView {
        project: project.name.to_string(),
        rotations: standing.production.generation,
        rotated_by: rotated.as_ref().map(|rotation| rotation.by.clone()),
        rotated_at: rotated.as_ref().map(|rotation| rotation.at.as_millis()),
        production_holds_it: standing.held,
        production_serves_preview: preview.map(|id| id.to_string()),
    }
}

/// The deployment production serves, and the same again if it was made as a preview: promoted before decision 0248, it
/// holds the previews' key and never production's, whatever is recorded for it.
async fn serves<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<(Option<RevisionId>, Option<RevisionId>), Failure> {
    let alias = state.deployments.alias(&project.id).await.map_err(unavailable)?;
    let Some(id) = alias.current() else { return Ok((None, None)) };
    let revision = state.deployments.revision(&project.id, id).await.map_err(unavailable)?;
    let preview = revision.filter(|revision| revision.environment == EnvTarget::Preview).map(|r| r.id);
    Ok((Some(id.clone()), preview))
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<AppKeyView>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let (serves, preview) = serves(&state, &project).await?;
    let mut standing =
        state.production_keys().standing(&project.id, serves.as_ref()).await.map_err(unavailable)?;
    if preview.is_some() {
        standing.held = Some(false);
    }
    Ok(Json(view(&project, standing, preview)))
}

/// Rotates the team's project's production key, by whoever asks, then deploys production again. The rotation stands
/// whatever the deploy does: what stops one (a takedown, a team that needs the plan) is said in `kept`, and until a
/// deploy goes live the app's key is refused. Asked again, it rotates again.
async fn rotate<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> Result<Json<AppKeyRotated>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let (serves, preview) = serves(&state, &project).await?;
    let rotated = state.production_keys().rotate(&project.id, &caller.named()).await.map_err(unavailable)?;
    // The key has moved, so nothing after it may fail the answer (decision 0031): what production serves, if it
    // serves anything, was given the one before.
    let standing = KeyStanding { production: rotated, held: serves.map(|_| false) };
    let production = BTreeSet::from([EnvTarget::Production]);
    let again = super::env::redeploy(&state, &team, &project, &production, false).await;
    Ok(Json(AppKeyRotated {
        key: view(&project, standing, preview),
        redeploys: again.redeploys,
        kept: again.kept,
    }))
}

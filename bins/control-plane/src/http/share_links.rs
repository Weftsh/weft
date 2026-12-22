//! `share_links.list` and `share_links.revoke` (decision 0186): the share links a project's team made, and one stopped
//! alone. Routers get a revocation with their next routing table, within seconds, and refuse the link from then on, in
//! a browser that already keeps it too.

use axum::extract::{Extension, Path, State};
use axum::response::Response;
use axum::routing::{delete, get};
use axum::{Json, Router};
use weft_contracts::{ErrorCode, ShareLinkList, ShareLinkRecordView, ShareLinkRevoked};
use weft_domain::{Caller, ShareLinkRecord};

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/share-links", get(list::<S>))
        .route("/v1/projects/{name}/share-links/{id}", delete(revoke::<S>))
}

/// A link as the team sees it: never the link itself.
pub(super) fn view(link: &ShareLinkRecord) -> ShareLinkRecordView {
    ShareLinkRecordView {
        id: link.id.clone(),
        branch: link.branch.clone(),
        made_by: link.made_by.clone(),
        made_at: link.made_at.as_millis(),
        expires_at: link.expires_at.as_millis(),
        revoked_by: link.revoked.as_ref().map(|revoked| revoked.by.clone()),
        revoked_at: link.revoked.as_ref().map(|revoked| revoked.at.as_millis()),
    }
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<ShareLinkList>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let links = state.share_links().list(&project.id).await.map_err(unavailable)?;
    Ok(Json(ShareLinkList { links: links.iter().map(view).collect() }))
}

/// Revokes one link of the team's project, by whoever asks; asked again, it changes nothing. A link of another project,
/// the team's or not, is not found. A write, so the team's routers are told at once (`auth.rs`).
async fn revoke<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path((name, id)): Path<(String, String)>,
) -> Result<Response, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let revoked = state.share_links().revoke(&project.id, &id, &caller.named()).await.map_err(unavailable)?;
    let Some(revoked) = revoked else {
        return Err(Failure::new(
            ErrorCode::NotFound,
            format!("{name} has no share link {id}: its links are listed by `weft share-links list {name}`"),
        ));
    };
    Ok(removal(revoked.now, ShareLinkRevoked { link: view(&revoked.link), revoked_now: revoked.now }))
}

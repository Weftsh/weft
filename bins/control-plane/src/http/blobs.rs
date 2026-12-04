//! `blobs.upload`, `blobs.url`, `blobs.list` and `blobs.delete` (decision 0058): a project's files in its team's own
//! bucket. The control plane signs a URL for one method on one file and never carries a byte of it; listing and
//! removing are asked of the bucket from here. A team with no bucket is refused with how to connect one.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use weft_application::{Blobs, BlobsError};
use weft_contracts::{
    BlobList, BlobListQuery, BlobPathQuery, BlobRemoved, BlobUrlQuery, BlobView, SignedBlob, UploadBlob,
};
use weft_domain::{BlobPath, TeamId};
use weft_ports::{Clock, SignedFor, SignedUrl};

use super::Team;
use super::failure::Failure;
use crate::buckets::Opened;
use crate::state::{AppState, Stores};

/// The four operations' routes, merged into the API's under its token, scope and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/blobs", post(upload::<S>).get(list::<S>).delete(remove::<S>))
        .route("/v1/projects/{name}/blobs/url", get(url::<S>))
}

/// A project's blobs, in its team's bucket as opened, and the project's name as the team calls it.
struct Opening<'a> {
    name: String,
    blobs: Blobs<'a, Opened, dyn Clock>,
}

async fn open<'a, S: Stores>(
    state: &'a AppState<S>,
    team: &TeamId,
    name: &str,
) -> Result<Opening<'a>, Failure> {
    let project = state.projects().get(team, name).await?;
    let bucket = state.storage(team).open(&state.buckets).await?.ok_or(BlobsError::NoBucket)?;
    Ok(Opening {
        name: project.name.to_string(),
        blobs: Blobs { bucket, project: project.id, clock: &*state.clock },
    })
}

fn signed(project: String, path: &BlobPath, method: SignedFor, url: SignedUrl) -> SignedBlob {
    SignedBlob {
        project,
        path: path.to_string(),
        method: method.method().to_owned(),
        url: url.url,
        expires_at: url.expires_at.as_millis(),
    }
}

async fn upload<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<UploadBlob>, JsonRejection>,
) -> Result<Json<SignedBlob>, Failure> {
    let Json(input) = body?;
    let opening = open(&state, &team, &name).await?;
    let (path, url) = opening.blobs.upload(&input.path)?;
    Ok(Json(signed(opening.name, &path, SignedFor::Put, url)))
}

async fn url<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    query: Result<Query<BlobUrlQuery>, QueryRejection>,
) -> Result<Json<SignedBlob>, Failure> {
    let Query(query) = query?;
    let opening = open(&state, &team, &name).await?;
    let (path, url) = opening.blobs.url(&query.path, query.expires.as_deref())?;
    Ok(Json(signed(opening.name, &path, SignedFor::Get, url)))
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    query: Result<Query<BlobListQuery>, QueryRejection>,
) -> Result<Json<BlobList>, Failure> {
    let Query(query) = query?;
    let prefix = query.prefix.unwrap_or_default();
    let opening = open(&state, &team, &name).await?;
    let listing = opening.blobs.list(&prefix).await?;
    let blobs = listing
        .blobs
        .iter()
        .map(|blob| BlobView {
            path: blob.path.to_string(),
            size: blob.size,
            modified: blob.modified.map(|at| at.as_millis()),
        })
        .collect();
    Ok(Json(BlobList { project: opening.name, prefix, blobs, more: listing.more }))
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    query: Result<Query<BlobPathQuery>, QueryRejection>,
) -> Result<Json<BlobRemoved>, Failure> {
    let Query(query) = query?;
    let opening = open(&state, &team, &name).await?;
    let path = opening.blobs.delete(&query.path).await?;
    Ok(Json(BlobRemoved { project: opening.name, path: path.to_string() }))
}

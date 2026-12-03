//! `storage.connect`, `storage.show` and `storage.disconnect` (decision 0046): the team's own bucket, checked
//! before it is kept, shown without its secret, and forgotten.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use weft_contracts::{ConnectStorage, ErrorCode, StorageStatus, StorageView};
use weft_domain::{BucketPlace, StorageConnection};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

fn view(connection: &StorageConnection) -> StorageView {
    StorageView {
        endpoint: connection.place.endpoint.clone(),
        region: connection.place.region.clone(),
        bucket: connection.place.bucket.clone(),
        prefix: connection.place.prefix.clone(),
        access_key_id: connection.access_key.clone(),
        connected_at: connection.connected_at.as_millis(),
    }
}

pub(super) async fn connect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ConnectStorage>, JsonRejection>,
) -> Result<Json<StorageStatus>, Failure> {
    let Json(input) = body?;
    let place = BucketPlace::parse(&input.endpoint, &input.region, &input.bucket, input.prefix.as_deref())
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let connection = state
        .storage(&team)
        .connect(&state.buckets, place, &input.access_key_id, &input.secret_access_key)
        .await?;
    Ok(Json(StorageStatus { bucket: Some(view(&connection)) }))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<StorageStatus>, Failure> {
    let connection = state.storage(&team).connection().await?;
    Ok(Json(StorageStatus { bucket: connection.as_ref().map(view) }))
}

pub(super) async fn disconnect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<StorageStatus>, Failure> {
    if !state.storage(&team).disconnect().await? {
        return Err(Failure::new(
            ErrorCode::NotFound,
            "no bucket is connected: servers keep everything on disk",
        ));
    }
    Ok(Json(StorageStatus { bucket: None }))
}

//! `storage.connect`, `storage.show` and `storage.disconnect` (decision 0046): the team's own bucket, checked
//! before it is kept, shown without its secret, and forgotten; and the same bucket, with its secret, for the
//! team's own servers, which keep their builds in it. `storage.policy` writes the least-privilege policy for the key.

use axum::Extension;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use serde::Deserialize;
use weft_contracts::{
    AgentBucket, AgentStorage, ConnectStorage, ErrorCode, StoragePolicy, StorageStatus, StorageView,
};
use weft_domain::{BucketPlace, BucketPolicy, StorageConnection};

use super::Team;
use super::agent_caller::AgentCaller;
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

#[derive(Debug, Deserialize)]
pub(super) struct PolicyQuery {
    bucket: Option<String>,
    prefix: Option<String>,
}

pub(super) async fn policy(
    Team(_): Team,
    Query(query): Query<PolicyQuery>,
) -> Result<Json<StoragePolicy>, Failure> {
    let bucket = query.bucket.unwrap_or_default();
    let policy = BucketPolicy::for_bucket(&bucket, query.prefix.as_deref())
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    Ok(Json(StoragePolicy {
        bucket: policy.bucket,
        prefix: policy.prefix,
        iam: policy.iam,
        elsewhere: policy.elsewhere,
    }))
}

/// The calling server's team's bucket, secret and all: what its agent needs to keep builds there. Only a server
/// of that team gets it (decision 0041).
pub(super) async fn for_agent<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
) -> Result<Json<AgentStorage>, Failure> {
    let access = state.storage(&agent.team).access().await?;
    Ok(Json(AgentStorage {
        bucket: access.map(|access| AgentBucket {
            endpoint: access.place.endpoint,
            region: access.place.region,
            bucket: access.place.bucket,
            prefix: access.place.prefix,
            access_key_id: access.access_key,
            secret_access_key: access.secret,
        }),
    }))
}

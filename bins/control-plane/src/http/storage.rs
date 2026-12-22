//! `storage.connect`, `storage.show` and `storage.disconnect` (decision 0046): the team's own bucket, checked
//! before it is kept, shown without its secret, and forgotten; and the same bucket, with its secret, for the
//! team's own servers, which keep their builds in it. `storage.policy` writes the least-privilege policy for the key.
//! `storage.show` names the servers the bucket has stopped answering, by what their agents last said (decision 0169).

use axum::Extension;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use serde::Deserialize;
use weft_contracts::{
    AgentBucket, AgentStorage, BucketKeyHeld, BucketUnanswered, ConnectStorage, ErrorCode, StoragePolicy,
    StorageStatus, StorageView,
};
use weft_domain::{BucketPlace, BucketPolicy, ServerRecord, StorageConnection, TeamId, Timestamp};

use super::Team;
use super::agent::unavailable;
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
    // Just checked from here: what servers said of the bucket before was said of another, and each says afresh.
    Ok(Json(StorageStatus { bucket: Some(view(&connection)), degraded: Vec::new() }))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<StorageStatus>, Failure> {
    let connection = state.storage(&team).connection().await?;
    let degraded = match connection {
        Some(_) => degraded(&state, &team).await?,
        None => Vec::new(),
    };
    Ok(Json(StorageStatus { bucket: connection.as_ref().map(view), degraded }))
}

/// The team's servers the bucket does not answer, each online and in the pool.
async fn degraded<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<Vec<BucketUnanswered>, Failure> {
    let now = state.clock.now();
    let servers = state.servers().list(team).await.map_err(unavailable)?;
    Ok(servers.iter().filter_map(|(record, _)| unanswered(record, now)).collect())
}

/// Since when, and why, the team's bucket has not answered `record`'s server, if it is online and says so.
pub(super) fn unanswered(record: &ServerRecord, now: Timestamp) -> Option<BucketUnanswered> {
    let away = record.bucket_away_now(now)?;
    Some(BucketUnanswered {
        server: record.id.to_string(),
        since: away.since.as_millis(),
        for_seconds: now.as_millis().saturating_sub(away.since.as_millis()) / 1000,
        why: away.why.clone(),
    })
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
    Ok(Json(StorageStatus { bucket: None, degraded: Vec::new() }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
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

/// The key of the team's bucket that `server` could ask for (`for_agent`) since its agent first called in, and which goes
/// on opening the bucket wherever it was copied to (decision 0063). Read before the server is removed.
pub(super) async fn held_by<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &str,
) -> Result<Option<BucketKeyHeld>, Failure> {
    let Some(connection) = state.storage(team).connection().await? else { return Ok(None) };
    let servers = state.servers().list(team).await.map_err(unavailable)?;
    if !servers.iter().any(|(record, _)| record.id.as_str() == server) {
        return Ok(None);
    }
    let (bucket, key) = (connection.place.bucket, connection.access_key);
    let advice = format!(
        "{server} could read the key {key} of the bucket {bucket}, and the bucket goes on taking it. If you do not trust \
         the server any more, make a new key with the bucket's provider, run `weft storage connect` again with it, then \
         delete {key}"
    );
    Ok(Some(BucketKeyHeld { bucket, access_key_id: key, advice }))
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
        keys: super::seals::keys(&state),
    }))
}

#[cfg(test)]
#[path = "bucket_key_tests.rs"]
mod bucket_key_tests;

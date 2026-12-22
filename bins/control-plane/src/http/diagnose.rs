//! `servers.diagnose` (decision 0081): what Weft knows of one of the team's servers, bundled for support. The server
//! as `servers.list` shows it, how its agent is, the apps placed on it, where the team's builds are kept and the
//! recent activity that names it. Nothing secret goes in: not the command that adds Weft's key, not the bucket's key
//! id or secret, and no variable, token or password, which nothing here reads.

use axum::Json;
use axum::extract::{Path, State};
use weft_contracts::{
    ActivityView, AgentHealth, BucketNamed, BucketUnanswered, DIAGNOSIS_ACTIVITY, ErrorCode, PlacedApp,
    ServerDiagnosis, StorageKept, TlsHostStatus, TookView, VERSION,
};
use weft_domain::{Health, ServerRecord, TeamId, Timestamp};
use weft_ports::{ActivityStore, ProjectStore, RolloutStore, ServerStore};

use super::Team;
use super::agent::unavailable;
use super::failure::Failure;
use super::server_list::{app_name, views};
use crate::state::{AppState, Stores};

/// How far back the activity log is read for the entries that name the server.
const ACTIVITY_READ: usize = 1000;

pub(super) async fn diagnose<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
) -> Result<Json<ServerDiagnosis>, Failure> {
    let unknown = || Failure::new(ErrorCode::NotFound, format!("no server {id} in this team"));
    let mut server = views(&state, &team).await?.into_iter().find(|s| s.id == id).ok_or_else(unknown)?;
    server.add_key = None;
    let now = state.clock.now();
    let records = state.servers().list(&team).await.map_err(unavailable)?;
    let record = records.into_iter().map(|(record, _)| record).find(|r| r.id.as_str() == id);
    let unanswered = record.as_ref().and_then(|r| super::storage::unanswered(r, now));
    let agent = match record {
        Some(record) if !record.agent_version.is_empty() => Some(health(&state, &record, now).await?),
        _ => None,
    };
    let tls = tls_of(&state, &team, &id, now).await?;
    Ok(Json(ServerDiagnosis {
        made_at: now.as_millis(),
        control_plane: VERSION.to_owned(),
        server,
        agent,
        apps: placed(&state, &team, &id).await?,
        storage: storage(&state, &team, unanswered).await?,
        activity: activity(&state, &team, &id).await?,
        tls,
    }))
}

/// Each host's TLS/ACME standing as this server's router last said in a fresh word (decision 0210).
async fn tls_of<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    id: &str,
    now: Timestamp,
) -> Result<Vec<TlsHostStatus>, Failure> {
    let words = super::app_states::fresh(state, team).await?;
    Ok(words
        .into_iter()
        .find(|word| word.server.as_str() == id)
        .map(|word| word.tls.into_iter().map(|host| TlsHostStatus::of(host, now)).collect())
        .unwrap_or_default())
}

/// How `record`'s agent is: what it last said, when, and what the rollout of the release says of it.
async fn health<S: Stores>(
    state: &AppState<S>,
    record: &ServerRecord,
    now: Timestamp,
) -> Result<AgentHealth, Failure> {
    let rollout =
        state.rollouts.current().await.map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    let took = rollout
        .map(|(rollout, _)| rollout)
        .filter(|rollout| rollout.version == state.release_version)
        .and_then(|rollout| {
            rollout.taken().get(&record.id).map(|t| TookView {
                server: record.id.to_string(),
                previous: t.previous.clone(),
                at: t.at,
                health: t.health.map(|h| Health::as_str(h).to_owned()),
                detail: t.detail.clone(),
            })
        });
    Ok(AgentHealth {
        version: record.agent_version.clone(),
        release: state.release_version.clone(),
        last_called: record.last_seen.as_millis(),
        quiet_seconds: now.as_millis().saturating_sub(record.last_seen.as_millis()) / 1000,
        updates_itself: record.updates_itself,
        plain_processes: record.plain_processes,
        offline_since: record.offline_since.map(Timestamp::as_millis),
        took,
    })
}

/// The team's apps placed on the server `id`.
async fn placed<S: Stores>(state: &AppState<S>, team: &TeamId, id: &str) -> Result<Vec<PlacedApp>, Failure> {
    let projects = state.projects.list(team).await.map_err(unavailable)?;
    let placements = state.servers.placements().await.map_err(unavailable)?;
    Ok(placements
        .into_iter()
        .filter(|p| p.server.as_str() == id)
        .filter_map(|p| {
            let project = projects.iter().find(|project| project.id == p.project)?;
            Some(PlacedApp {
                app: app_name(project, p.environment),
                project: project.name.to_string(),
                environment: p.environment.as_str().to_owned(),
                memory_mb: p.memory_mb,
                placed_at: p.placed_at.as_millis(),
            })
        })
        .collect())
}

/// Where the team's builds are kept: its bucket by where it is, never by the key that opens it, and whether it
/// answers the server (`unanswered`, what its agent last said).
async fn storage<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    unanswered: Option<BucketUnanswered>,
) -> Result<StorageKept, Failure> {
    let connection = state.storage(team).connection().await?;
    Ok(StorageKept {
        unanswered: unanswered.filter(|_| connection.is_some()),
        bucket: connection.map(|c| BucketNamed {
            endpoint: c.place.endpoint,
            region: c.place.region,
            bucket: c.place.bucket,
            prefix: c.place.prefix,
        }),
    })
}

/// The newest entries of the team's activity that name the server `id`.
async fn activity<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    id: &str,
) -> Result<Vec<ActivityView>, Failure> {
    let entries = state
        .activity
        .recent(team, ACTIVITY_READ)
        .await
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    Ok(entries
        .into_iter()
        .filter(|e| e.names(id))
        .take(DIAGNOSIS_ACTIVITY)
        .map(|e| ActivityView { at: e.at.as_millis(), by: e.by, what: e.what, why: e.why, done: e.done })
        .collect())
}

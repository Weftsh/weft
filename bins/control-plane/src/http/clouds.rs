//! `clouds.connect`, `clouds.list`, `clouds.disconnect`, `servers.create` and `servers.destroy`
//! (decision 0021): cloud accounts, and the servers Weft creates in them; `clouds.scaling` and
//! `activity.list` (decision 0025): how the autoscaler treats each account, and what it did.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_contracts::{
    ActivityView, CloudDisconnected, CloudServerCreated, CloudServerDestroyed, CloudView, ConnectCloud,
    ErrorCode, SetScaling,
};
use weft_domain::{CloudAccount, CloudKind, CloudServer, ScalingMode};
use weft_ports::ActivityStore;

use super::Team;
use super::failure::Failure;
use super::servers::release;
use crate::cloud::Cloud;
use crate::state::{AppState, Stores};

fn kind_and_provider<'a, S: Stores>(
    state: &'a AppState<S>,
    name: &str,
) -> Result<(CloudKind, &'a Cloud), Failure> {
    let kind = CloudKind::parse(name).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let provider = state.provider(kind).ok_or_else(|| {
        Failure::new(
            ErrorCode::Unavailable,
            format!("this control plane creates no servers in {}", kind.as_str()),
        )
    })?;
    Ok((kind, provider))
}

fn view(account: &CloudAccount, servers: &[CloudServer]) -> CloudView {
    CloudView {
        provider: account.kind.as_str().to_owned(),
        region: account.region.clone(),
        max_servers: account.max_servers,
        servers: servers.iter().map(|s| s.id.to_string()).collect(),
        scaling: account.scaling.as_str().to_owned(),
    }
}

pub(super) async fn scaling<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
    body: Result<Json<SetScaling>, JsonRejection>,
) -> Result<Json<CloudView>, Failure> {
    let Json(input) = body?;
    let (kind, _) = kind_and_provider(&state, &provider)?;
    let mode = ScalingMode::parse(&input.mode).ok_or_else(|| {
        Failure::new(
            ErrorCode::InvalidInput,
            format!("`{}` is not a scaling mode: on, dry-run or off", input.mode),
        )
    })?;
    let clouds = state.clouds(&team);
    clouds.set_scaling(kind, mode).await?;
    let accounts = clouds.accounts().await?;
    let (account, servers) = accounts
        .iter()
        .find(|(a, _)| a.kind == kind)
        .ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("{} is not connected", kind.as_str())))?;
    Ok(Json(view(account, servers)))
}

/// The newest 50 entries of the caller's team's activity log.
pub(super) async fn activity<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<ActivityView>>, Failure> {
    let entries = state
        .activity
        .recent(&team, 50)
        .await
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    Ok(Json(
        entries
            .into_iter()
            .map(|e| ActivityView { at: e.at.as_millis(), by: e.by, what: e.what, why: e.why, done: e.done })
            .collect(),
    ))
}

pub(super) async fn connect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ConnectCloud>, JsonRejection>,
) -> Result<(StatusCode, Json<CloudView>), Failure> {
    let Json(input) = body?;
    let (kind, provider) = kind_and_provider(&state, &input.provider)?;
    let clouds = state.clouds(&team);
    let account = clouds.connect(provider, kind, &input.region, &input.max_servers, &input.token).await?;
    let servers: Vec<CloudServer> = clouds
        .accounts()
        .await?
        .into_iter()
        .find(|(a, _)| a.kind == kind)
        .map(|(_, s)| s)
        .unwrap_or_default();
    Ok((StatusCode::CREATED, Json(view(&account, &servers))))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<CloudView>>, Failure> {
    let accounts = state.clouds(&team).accounts().await?;
    Ok(Json(accounts.iter().map(|(account, servers)| view(account, servers)).collect()))
}

pub(super) async fn disconnect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
) -> Result<Json<CloudDisconnected>, Failure> {
    let (kind, _) = kind_and_provider(&state, &provider)?;
    state.clouds(&team).disconnect(kind).await?;
    Ok(Json(CloudDisconnected { provider: kind.as_str().to_owned() }))
}

pub(super) async fn create_server<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
) -> Result<(StatusCode, Json<CloudServerCreated>), Failure> {
    let (kind, cloud) = kind_and_provider(&state, &provider)?;
    let clouds = state.clouds(&team);
    clouds.connected(kind).await?;
    let (server, machine) = clouds.create_server(cloud, kind, &release(&state, &team)).await?;
    Ok((
        StatusCode::CREATED,
        Json(CloudServerCreated {
            id: server.id.to_string(),
            provider: kind.as_str().to_owned(),
            region: server.region,
            machine: machine.id,
            ipv4: machine.ipv4,
        }),
    ))
}

pub(super) async fn destroy_server<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
) -> Result<Json<CloudServerDestroyed>, Failure> {
    let server = state.clouds(&team).server(&id).await?;
    let (_, cloud) = kind_and_provider(&state, server.kind.as_str())?;
    let repoint = super::drain::forwarded_by(&state, &team, server.id.as_str()).await?;
    // Drained and retired first, as the autoscaler does: refused while an app is placed on it.
    state.autoscaling(&team).remove(cloud, &server).await?;
    let (id, provider) = (server.id.to_string(), server.kind.as_str().to_owned());
    Ok(Json(CloudServerDestroyed { id, provider, repoint }))
}

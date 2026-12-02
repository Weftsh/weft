//! `clouds.connect`, `clouds.list`, `clouds.disconnect`, `servers.create` and `servers.destroy`
//! (decision 0021): cloud accounts, and the servers Weft creates in them.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_contracts::{
    CloudDisconnected, CloudServerCreated, CloudServerDestroyed, CloudView, ConnectCloud, ErrorCode,
};
use weft_domain::{CloudAccount, CloudKind, CloudServer};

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
    }
}

pub(super) async fn connect<S: Stores>(
    State(state): State<AppState<S>>,
    body: Result<Json<ConnectCloud>, JsonRejection>,
) -> Result<(StatusCode, Json<CloudView>), Failure> {
    let Json(input) = body?;
    let (kind, provider) = kind_and_provider(&state, &input.provider)?;
    let clouds = state.clouds();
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
) -> Result<Json<Vec<CloudView>>, Failure> {
    let accounts = state.clouds().accounts().await?;
    Ok(Json(accounts.iter().map(|(account, servers)| view(account, servers)).collect()))
}

pub(super) async fn disconnect<S: Stores>(
    State(state): State<AppState<S>>,
    Path(provider): Path<String>,
) -> Result<Json<CloudDisconnected>, Failure> {
    let (kind, _) = kind_and_provider(&state, &provider)?;
    state.clouds().disconnect(kind).await?;
    Ok(Json(CloudDisconnected { provider: kind.as_str().to_owned() }))
}

pub(super) async fn create_server<S: Stores>(
    State(state): State<AppState<S>>,
    Path(provider): Path<String>,
) -> Result<(StatusCode, Json<CloudServerCreated>), Failure> {
    let (kind, cloud) = kind_and_provider(&state, &provider)?;
    let clouds = state.clouds();
    clouds.connected(kind).await?;
    let (server, machine) = clouds.create_server(cloud, kind, &release(&state)?).await?;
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
    Path(id): Path<String>,
) -> Result<Json<CloudServerDestroyed>, Failure> {
    let clouds = state.clouds();
    let server = clouds.server(&id).await?;
    let (_, cloud) = kind_and_provider(&state, server.kind.as_str())?;
    clouds.destroy_server(cloud, &server).await?;
    Ok(Json(CloudServerDestroyed { id: server.id.to_string(), provider: server.kind.as_str().to_owned() }))
}

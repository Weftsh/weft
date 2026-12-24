//! `clouds.connect`, `clouds.list`, `clouds.disconnect`, `servers.create` and `servers.destroy`
//! (decision 0021): cloud accounts, and the servers Weft creates in them; `clouds.scaling` and
//! `activity.list` (decision 0025): how the autoscaler treats each account, and what it did; `clouds.limit`
//! (decision 0073): the most servers it may run there, and what that costs.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_application::AccountAsked;
use weft_contracts::{
    ActivityView, CloudDisconnected, CloudServerCreated, CloudServerDestroyed, CloudView, ConnectCloud,
    ErrorCode, SetLimit, SetScaling,
};
use weft_domain::allowance::Added;
use weft_domain::{CloudAccount, CloudKind, CloudServer, Headroom, ScalingMode};
use weft_ports::ActivityStore;

use super::Team;
use super::failure::Failure;
use super::servers::release;
use crate::cloud::Cloud;
use crate::state::{AppState, Stores};
use crate::writing::writing;

pub(super) fn kind_and_provider<'a, S: Stores>(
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

fn headroom(account: &CloudAccount, servers: &[CloudServer]) -> Headroom {
    Headroom::of(u32::try_from(servers.len()).unwrap_or(u32::MAX), account.max_servers)
}

fn view(account: &CloudAccount, servers: &[CloudServer], stays: Vec<String>) -> CloudView {
    let firewall_tags =
        (account.kind == CloudKind::DigitalOcean).then(|| weft_domain::do_firewall_tags(&account.team));
    CloudView {
        provider: account.kind.as_str().to_owned(),
        region: account.region.clone(),
        max_servers: account.max_servers,
        servers: servers.iter().map(|s| s.id.to_string()).collect(),
        scaling: account.scaling.as_str().to_owned(),
        price_cents: account.price.as_ref().map(|p| p.cents),
        currency: account.price.as_ref().map(|p| p.currency.clone()),
        most_a_month: account.most_a_month(servers, account.max_servers).map(|p| p.words()),
        headroom: headroom(account, servers).as_str().to_owned(),
        raise_to: account.raised(),
        raised_a_month: account.raised().and_then(|to| account.most_a_month(servers, to)).map(|p| p.words()),
        stays,
        size: account.size().to_owned(),
        firewall_tags,
    }
}

/// `kind`'s account as it stands, with the servers Weft made there.
pub(super) async fn account_view<S: Stores>(
    state: &AppState<S>,
    team: &weft_domain::TeamId,
    kind: CloudKind,
) -> Result<CloudView, Failure> {
    let accounts = state.clouds(team).accounts().await?;
    let (account, servers) = accounts
        .iter()
        .find(|(a, _)| a.kind == kind)
        .ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("{} is not connected", kind.as_str())))?;
    Ok(view(account, servers, Vec::new()))
}

/// Sets the most servers Weft may run in the account, never below those it runs there (decision 0073).
pub(super) async fn limit<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
    body: Result<Json<SetLimit>, JsonRejection>,
) -> Result<Json<CloudView>, Failure> {
    let Json(input) = body?;
    let (kind, cloud) = kind_and_provider(&state, &provider)?;
    state.clouds(&team).set_limit(cloud, kind, &input.max_servers).await?;
    Ok(Json(account_view(&state, &team, kind).await?))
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
    state.clouds(&team).set_scaling(kind, mode).await?;
    Ok(Json(account_view(&state, &team, kind).await?))
}

/// The newest 50 changes made, and the newest 50 of what was not done, from the caller's team's activity log: a caller
/// refused again and again, or trying things out, cannot push what was changed out of sight (decision 0190).
pub(super) async fn activity<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<ActivityView>>, Failure> {
    let entries = state
        .activity
        .recent_done_and_not(&team, 50)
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
    let asked = AccountAsked {
        region: &input.region,
        max_servers: &input.max_servers,
        token: &input.token,
        size: input.size.as_deref(),
        leave_servers: input.leave_servers,
    };
    // Through the edge, whose address the token has to see (decision 0086).
    state.edge(&team).connect(provider, kind, &asked).await?;
    Ok((StatusCode::CREATED, Json(account_view(&state, &team, kind).await?)))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<CloudView>>, Failure> {
    let accounts = state.clouds(&team).accounts().await?;
    let mut autoscaling = state.autoscaling(&team);
    // Only an account at its limit has something to say, which may hang on where the team's builds are kept.
    if accounts.iter().any(|(account, servers)| headroom(account, servers) == Headroom::AtLimit) {
        autoscaling.bucket = Some(state.storage(&team).connection().await?.is_some());
    }
    let mut stays = autoscaling.stays(&accounts).await?;
    let views = accounts
        .iter()
        .map(|(account, servers)| view(account, servers, stays.remove(&account.kind).unwrap_or_default()));
    Ok(Json(views.collect()))
}

pub(super) async fn disconnect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
) -> Result<Json<CloudDisconnected>, Failure> {
    let (kind, cloud) = kind_and_provider(&state, &provider)?;
    // Through the edge, which refuses while the account holds its address (decision 0086).
    state.edge(&team).disconnect(cloud, kind).await?;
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
    // A third server needs the plan (decision 0087).
    let cap = state.may_add_server(&team).await?;
    let release = release(&state, &team);
    let create = clouds.create_server(cloud, kind, &release, cap);
    let (server, machine) = writing(super::allowance::within(&state, &team, Added::Server, create)).await?;
    Ok((
        StatusCode::CREATED,
        Json(CloudServerCreated {
            id: server.id.to_string(),
            provider: kind.as_str().to_owned(),
            region: server.region,
            machine: machine.id.to_string(),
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
    let bucket_key = super::storage::held_by(&state, &team, server.id.as_str()).await?;
    // Drained and retired first, as the autoscaler does: refused while an app is placed on it.
    state.autoscaling(&team).remove(cloud, &server).await?;
    let (id, provider) = (server.id.to_string(), server.kind.as_str().to_owned());
    Ok(Json(CloudServerDestroyed { id, provider, repoint, bucket_key }))
}

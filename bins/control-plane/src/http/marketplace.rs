//! `marketplace.*` (decision 0214): browse the catalog, provision Available templates, link projects
//! (auto-wired env vars), and BYO-S3 backup & one-click restore.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use serde::Serialize;
use weft_adapter_postgres::MarketplaceList;
use weft_application::marketplace::{
    BackupBucket, CatalogItem, Deleted, GivenBucket, HowToDelete, LastBackup, MarketplaceError, Rewired,
    ShownService,
};
use weft_contracts::{
    DeleteMarketplaceService, ErrorCode, LinkMarketplaceService, MarketplaceBackupConfigBody,
    MarketplaceBackupView, MarketplaceCatalogItem, MarketplaceLastBackup, MarketplaceLetGo,
    MarketplaceRewired, MarketplaceServiceDeleted, MarketplaceServiceView, ProvisionMarketplaceService,
    RestoreMarketplaceService, UnlinkMarketplaceService,
};
use weft_domain::marketplace::{BackupRecord, BackupState};
use weft_domain::{TeamId, Timestamp};
use weft_ports::Clock;

use super::Team;
use super::env::{Again, redeploy};
use super::failure::Failure;
use crate::analytics::{DryRun, OnlyBegan, removal};
use crate::state::{AppState, Stores};

/// The eleven operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/marketplace/catalog", get(catalog::<S>))
        .route("/v1/marketplace/services", get(list::<S>).post(provision::<S>))
        .route("/v1/marketplace/services/{service}", get(show::<S>).delete(remove::<S>))
        .route("/v1/marketplace/services/{service}/links/{project}", put(link::<S>).delete(unlink::<S>))
        .route("/v1/marketplace/services/{service}/backup", put(backup_config::<S>))
        .route("/v1/marketplace/services/{service}/backups", get(backups::<S>).post(backup::<S>))
        .route("/v1/marketplace/services/{service}/restore", post(restore::<S>))
}

pub(crate) fn catalog_item(item: &CatalogItem) -> MarketplaceCatalogItem {
    MarketplaceCatalogItem {
        id: item.id.clone(),
        name: item.name.clone(),
        summary: item.summary.clone(),
        category: item.category.clone(),
        category_label: item.category_label.clone(),
        status: item.status.clone(),
        exports: item.exports.clone(),
        backup_byo_s3: item.backup.byo_s3,
        backup_scheduled: item.backup.scheduled,
        backup_restore: item.backup.restore,
        recommended: item.recommended,
        memory_mb: item.memory_mb,
        backup_holds: item.backup_holds.map(str::to_owned),
    }
}

/// `platform_domain` is the one a service's own address is under.
pub(crate) fn view(shown: &ShownService, platform_domain: &str) -> MarketplaceServiceView {
    MarketplaceServiceView {
        id: shown.service.id.to_string(),
        name: shown.service.name.to_string(),
        template: shown.service.template.to_string(),
        status: shown.service.status.as_str().to_owned(),
        server: shown.service.server.as_ref().map(ToString::to_string),
        server_silent_since: shown.server_silent_since.map(Timestamp::as_millis),
        port: shown.service.port,
        projects: shown.projects.iter().map(ToString::to_string).collect(),
        has_backup_config: shown.backups_to.is_some(),
        backup_bucket: shown.backups_to.as_ref().map(|to| to.place.bucket.clone()),
        own_bucket: shown.backups_to.as_ref().is_some_and(|to| to.own_bucket),
        bucket_changed: shown.bucket_changed,
        backup_schedule: shown
            .backups_to
            .as_ref()
            .and_then(|to| to.schedule.as_ref())
            .map(ToString::to_string),
        backup_holds: shown.backup_holds.map(str::to_owned),
        address: shown.address(platform_domain),
        newer_image: shown.newer_image,
        detail: shown.service.detail.clone(),
    }
}

pub(crate) fn backup_view(record: &BackupRecord) -> MarketplaceBackupView {
    let (bytes, finished_at, detail) = match &record.state {
        BackupState::Pending => (None, None, None),
        BackupState::Complete { dump, at } => (Some(dump.bytes), Some(at.as_millis()), None),
        BackupState::Failed { why, at } => (None, Some(at.as_millis()), Some(why.clone())),
    };
    MarketplaceBackupView {
        id: record.id.to_string(),
        service: record.service.to_string(),
        service_name: record.service_name.to_string(),
        bucket: record.place.bucket.clone(),
        object_key: record.object_key.clone(),
        status: record.state.as_str().to_owned(),
        bytes,
        created_at: record.created_at.as_millis(),
        finished_at,
        detail,
    }
}

async fn catalog<S: Stores>(State(state): State<AppState<S>>) -> Json<Vec<MarketplaceCatalogItem>> {
    Json(state.marketplace().catalog().iter().map(catalog_item).collect())
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<MarketplaceServiceView>>, Failure> {
    let now = state.clock.now();
    let read = S::marketplace_list(&state, &team, now).await;
    let MarketplaceList { services, projects, backed, bucket, called } =
        read.map_err(MarketplaceError::Unavailable)?;
    let shown = services.into_iter().map(|service| {
        let backups_to = backed.get(&service.id).cloned();
        let server_called = service.server.as_ref().and_then(|on| called.get(on)).copied();
        let of = ShownService::of(service, &projects, backups_to, bucket.as_ref(), server_called, now);
        view(&of, &state.domains.platform)
    });
    Ok(Json(shown.collect()))
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
) -> Result<Json<MarketplaceServiceView>, Failure> {
    Ok(Json(view(&state.marketplace().show(&team, &service).await?, &state.domains.platform)))
}

async fn provision<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ProvisionMarketplaceService>, JsonRejection>,
) -> Result<(StatusCode, Json<MarketplaceServiceView>), Failure> {
    let Json(input) = body?;
    let ProvisionMarketplaceService { template, name, server } = input;
    let market = state.marketplace();
    let shown = market.provision(&team, &template, &name, Default::default(), server.as_deref()).await?;
    Ok((StatusCode::CREATED, Json(view(&shown, &state.domains.platform))))
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
    query: Result<Query<DeleteMarketplaceService>, QueryRejection>,
) -> Result<Response, Failure> {
    let Query(query) = query?;
    let DeleteMarketplaceService { without_backup, dry_run, no_redeploy } = query;
    let how = HowToDelete { without_backup, no_redeploy, dry_run };
    let gone = state.marketplace().delete(&team, &service, how).await?;
    let there = gone.is_some();
    let Deleted { projects, loses, first } = gone.unwrap_or_default();
    let waits = first.is_some() && !dry_run;
    let mut answer = MarketplaceServiceDeleted {
        service,
        deleted: there && !waits,
        last_backup: first.as_ref().map(last_backup),
        loses: loses.map(|lost| lost.to_string()),
        projects: Vec::new(),
        dry_run,
        redeploys: Vec::new(),
        kept: Vec::new(),
    };
    for (project, changed) in projects {
        if !no_redeploy {
            let again = redeploy(&state, &team, &project, &changed, dry_run).await;
            answer.redeploys.extend(again.redeploys);
            answer.kept.extend(again.kept.into_iter().map(|why| format!("{}: {why}", project.name)));
        }
        let environments = changed.iter().map(ToString::to_string).collect();
        answer.projects.push(MarketplaceLetGo { project: project.name.to_string(), environments });
    }
    Ok(match first {
        _ if dry_run => answered(true, answer),
        None => removal(there, answer),
        Some(LastBackup::Begun(_)) => {
            (StatusCode::ACCEPTED, Extension(OnlyBegan(BEGAN_LAST)), Json(answer)).into_response()
        }
        // This request began nothing.
        Some(_) => (StatusCode::ACCEPTED, Extension(OnlyBegan(AWAITS_LAST)), Json(answer)).into_response(),
    })
}

/// What the activity log says of a delete that waits for a last backup. The dashboard's `activity-words.ts` reads them.
const BEGAN_LAST: &str = "began its last backup, not deleted yet";
const AWAITS_LAST: &str = "its last backup is under way, not deleted yet";

fn last_backup(first: &LastBackup) -> MarketplaceLastBackup {
    match first {
        LastBackup::Would(place) => {
            MarketplaceLastBackup { id: None, bucket: place.bucket.clone(), object: None }
        }
        LastBackup::Begun(record) | LastBackup::UnderWay(record) => MarketplaceLastBackup {
            id: Some(record.id.to_string()),
            bucket: record.place.bucket.clone(),
            object: Some(record.object_key.clone()),
        },
    }
}

async fn link<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((service, project)): Path<(String, String)>,
    body: Result<Json<LinkMarketplaceService>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(input) = body?;
    let environment = input.environment.as_deref();
    let linked = state.marketplace().link(&team, &service, &project, environment, input.dry_run).await?;
    rewired(&state, &team, linked, input.dry_run, input.no_redeploy).await
}

async fn unlink<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((service, project)): Path<(String, String)>,
    query: Result<Query<UnlinkMarketplaceService>, QueryRejection>,
) -> Result<Response, Failure> {
    let Query(query) = query?;
    let environment = query.environment.as_deref();
    let left = state.marketplace().unlink(&team, &service, &project, environment, query.dry_run).await?;
    rewired(&state, &team, left, query.dry_run, query.no_redeploy).await
}

/// Deploys again what runs in the environments a link or an unlink changed (decision 0109), and says what it did.
async fn rewired<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    did: Rewired,
    dry_run: bool,
    no_redeploy: bool,
) -> Result<Response, Failure> {
    let again = if no_redeploy {
        Again::default()
    } else {
        redeploy(state, team, &did.project, &did.changed, dry_run).await
    };
    let answer = MarketplaceRewired {
        service: view(&did.service, &state.domains.platform),
        project: did.project.name.to_string(),
        environments: did.changed.iter().map(ToString::to_string).collect(),
        dry_run,
        redeploys: again.redeploys,
        kept: again.kept,
    };
    Ok(answered(dry_run, answer))
}

/// A dry run's answer is marked, so the audit trail writes it down as not done.
fn answered(dry_run: bool, answer: impl Serialize) -> Response {
    if dry_run { (Extension(DryRun), Json(answer)).into_response() } else { Json(answer).into_response() }
}

/// Where `body` says the backups go: the team's own bucket, or one with all that opens it, and never both or neither.
fn backup_bucket(body: &MarketplaceBackupConfigBody) -> Result<BackupBucket, Failure> {
    let MarketplaceBackupConfigBody { endpoint, region, bucket, access_key, secret, prefix, .. } = body;
    let needed = [endpoint, region, bucket, access_key, secret];
    let refused = |why: String| Err(Failure::new(ErrorCode::InvalidInput, why));
    if body.own_bucket {
        if needed.into_iter().chain([prefix]).any(Option::is_some) {
            return refused(
                "own_bucket takes the team's bucket as it is connected: leave out endpoint, region, bucket, access_key, \
                 secret and prefix, or leave out own_bucket to use another bucket"
                    .to_owned(),
            );
        }
        return Ok(BackupBucket::Teams);
    }
    if let [Some(endpoint), Some(region), Some(bucket), Some(access_key), Some(secret)] =
        needed.map(Clone::clone)
    {
        let prefix = prefix.clone();
        return Ok(BackupBucket::Given(GivenBucket { endpoint, region, bucket, prefix, access_key, secret }));
    }
    let names = ["endpoint", "region", "bucket", "access_key", "secret"];
    let missing: Vec<&str> =
        names.into_iter().zip(needed).filter(|(_, given)| given.is_none()).map(|(name, _)| name).collect();
    refused(format!(
        "no bucket to back up to: say own_bucket for the team's own, or give another's {} too",
        missing.join(", ")
    ))
}

async fn backup_config<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
    body: Result<Json<MarketplaceBackupConfigBody>, JsonRejection>,
) -> Result<Json<MarketplaceServiceView>, Failure> {
    let Json(input) = body?;
    Ok(Json(view(
        &state
            .marketplace()
            .configure_backup(
                &state.buckets,
                &team,
                &service,
                weft_application::ConfigureBackup {
                    bucket: backup_bucket(&input)?,
                    schedule: input.schedule,
                },
            )
            .await?,
        &state.domains.platform,
    )))
}

async fn backup<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
) -> Result<(StatusCode, Json<MarketplaceBackupView>), Failure> {
    let record = state.marketplace().backup(&team, &service).await?;
    Ok((StatusCode::CREATED, Json(backup_view(&record))))
}

async fn backups<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
) -> Result<Json<Vec<MarketplaceBackupView>>, Failure> {
    Ok(Json(state.marketplace().list_backups(&team, &service).await?.iter().map(backup_view).collect()))
}

async fn restore<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
    body: Result<Json<RestoreMarketplaceService>, JsonRejection>,
) -> Result<Json<MarketplaceBackupView>, Failure> {
    let Json(input) = body?;
    Ok(Json(backup_view(&state.marketplace().restore(&team, &service, &input.backup).await?)))
}

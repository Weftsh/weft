//! `marketplace.*` (decision 0214): browse the catalog, provision Available templates, link projects
//! (auto-wired env vars), and BYO-S3 backup & one-click restore.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use weft_application::marketplace::{CatalogItem, ShownService};
use weft_contracts::{
    LinkMarketplaceService, MarketplaceBackupConfigBody, MarketplaceBackupView, MarketplaceCatalogItem,
    MarketplaceServiceDeleted, MarketplaceServiceView, ProvisionMarketplaceService,
    RestoreMarketplaceService,
};
use weft_domain::marketplace::BackupRecord;

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The eleven operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/marketplace/catalog", get(catalog::<S>))
        .route("/v1/marketplace/services", get(list::<S>).post(provision::<S>))
        .route("/v1/marketplace/services/{service}", get(show::<S>).delete(remove::<S>))
        .route("/v1/marketplace/services/{service}/links", post(link::<S>))
        .route("/v1/marketplace/services/{service}/links/{project}", delete(unlink::<S>))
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
    }
}

pub(crate) fn view(shown: &ShownService) -> MarketplaceServiceView {
    MarketplaceServiceView {
        id: shown.service.id.to_string(),
        name: shown.service.name.to_string(),
        template: shown.service.template.to_string(),
        status: shown.service.status.as_str().to_owned(),
        server: shown.service.server.as_ref().map(ToString::to_string),
        port: shown.service.port,
        projects: shown.projects.iter().map(ToString::to_string).collect(),
        has_backup_config: shown.has_backup_config,
        detail: shown.service.detail.clone(),
    }
}

pub(crate) fn backup_view(record: &BackupRecord) -> MarketplaceBackupView {
    MarketplaceBackupView {
        id: record.id.to_string(),
        service: record.service.to_string(),
        object_key: record.object_key.clone(),
        status: record.status.as_str().to_owned(),
        bytes: record.bytes,
        created_at: record.created_at.as_millis(),
        finished_at: record.finished_at.map(|t| t.as_millis()),
        detail: record.detail.clone(),
    }
}

async fn catalog<S: Stores>(State(state): State<AppState<S>>) -> Json<Vec<MarketplaceCatalogItem>> {
    Json(state.marketplace().catalog().iter().map(catalog_item).collect())
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<MarketplaceServiceView>>, Failure> {
    Ok(Json(state.marketplace().list(&team).await?.iter().map(view).collect()))
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
) -> Result<Json<MarketplaceServiceView>, Failure> {
    Ok(Json(view(&state.marketplace().show(&team, &service).await?)))
}

async fn provision<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ProvisionMarketplaceService>, JsonRejection>,
) -> Result<(StatusCode, Json<MarketplaceServiceView>), Failure> {
    let Json(input) = body?;
    let shown =
        state.marketplace().provision(&team, &input.template, &input.name, Default::default(), None).await?;
    Ok((StatusCode::CREATED, Json(view(&shown))))
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
) -> Result<Json<MarketplaceServiceDeleted>, Failure> {
    let deleted = state.marketplace().delete(&team, &service).await?;
    Ok(Json(MarketplaceServiceDeleted { service, deleted }))
}

async fn link<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(service): Path<String>,
    body: Result<Json<LinkMarketplaceService>, JsonRejection>,
) -> Result<Json<MarketplaceServiceView>, Failure> {
    let Json(input) = body?;
    let environment = input.environment.as_deref().unwrap_or("both");
    Ok(Json(view(&state.marketplace().link(&team, &service, &input.project, environment).await?)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnlinkQuery {
    #[serde(default)]
    environment: Option<String>,
}

async fn unlink<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((service, project)): Path<(String, String)>,
    query: Result<Query<UnlinkQuery>, QueryRejection>,
) -> Result<Json<MarketplaceServiceView>, Failure> {
    let Query(query) = query?;
    let environment = query.environment.as_deref().unwrap_or("both");
    Ok(Json(view(&state.marketplace().unlink(&team, &service, &project, environment).await?)))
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
                &team,
                &service,
                weft_application::ConfigureBackup {
                    endpoint: input.endpoint,
                    region: input.region,
                    bucket: input.bucket,
                    prefix: input.prefix,
                    access_key: input.access_key,
                    secret: input.secret,
                    schedule: input.schedule,
                },
            )
            .await?,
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

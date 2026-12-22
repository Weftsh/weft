//! `webhooks.*` (decision 0209) at `/v1/hooks`. `/v1/webhooks` stays the inbound GitHub and Stripe routes.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use weft_application::networks::on_or_off;
use weft_application::webhooks::WebhooksError;
use weft_contracts::{
    CreateWebhook, ErrorCode, TestWebhook, UpdateWebhook, WebhookCreated, WebhookDeleted,
    WebhookDeliveryView, WebhookSecretRotated, WebhookTested, WebhookView,
};
use weft_domain::{WebhookDelivery, WebhookEndpoint, WebhookEndpointId, WebhookEventType};

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

/// The eight operations' routes, merged into the API under its token check.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/hooks", get(list::<S>).post(create::<S>))
        .route("/v1/hooks/{id}", get(show::<S>).put(update::<S>).delete(remove::<S>))
        .route("/v1/hooks/{id}/rotate", post(rotate::<S>))
        .route("/v1/hooks/{id}/test", post(test::<S>))
        .route("/v1/hooks/{id}/deliveries", get(deliveries::<S>))
}

impl From<WebhooksError> for Failure {
    fn from(error: WebhooksError) -> Self {
        let code = match &error {
            WebhooksError::Url(_) => ErrorCode::InvalidInput,
            WebhooksError::TooMany => ErrorCode::Conflict,
            WebhooksError::Missing(_) => ErrorCode::NotFound,
            WebhooksError::Id(_) | WebhooksError::Store(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<WebhookView>>, Failure> {
    let hooks = state.hooks().list(&team).await?;
    Ok(Json(hooks.iter().map(view).collect()))
}

async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<CreateWebhook>, JsonRejection>,
) -> Result<(StatusCode, Json<WebhookCreated>), Failure> {
    let Json(input) = body?;
    let events = named_events(&input.events)?;
    let created = state.hooks().create(&team, &input.url, &events, true).await?;
    Ok((StatusCode::CREATED, Json(created_view(&created.endpoint, &created.secret))))
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(raw): Path<String>,
) -> Result<Json<WebhookView>, Failure> {
    let id = endpoint_id(&raw)?;
    let endpoint = state
        .hooks()
        .get(&team, &id)
        .await?
        .ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("no webhook `{id}`")))?;
    Ok(Json(view(&endpoint)))
}

async fn update<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(raw): Path<String>,
    body: Result<Json<UpdateWebhook>, JsonRejection>,
) -> Result<Json<WebhookView>, Failure> {
    let Json(input) = body?;
    let id = endpoint_id(&raw)?;
    let events = input.events.as_ref().map(|names| named_events(names)).transpose()?;
    let enabled = match input.enabled.as_deref() {
        None => None,
        Some(text) => Some(
            on_or_off(text).ok_or_else(|| Failure::new(ErrorCode::InvalidInput, "enabled is on or off"))?,
        ),
    };
    let endpoint = state.hooks().update(&team, &id, input.url.as_deref(), events.as_deref(), enabled).await?;
    Ok(Json(view(&endpoint)))
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(raw): Path<String>,
) -> Result<Response, Failure> {
    let id = endpoint_id(&raw)?;
    if !state.hooks().delete(&team, &id).await? {
        return Err(Failure::new(ErrorCode::NotFound, format!("no webhook `{id}`")));
    }
    Ok(removal(true, WebhookDeleted { id: id.to_string(), deleted: true }))
}

async fn rotate<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(raw): Path<String>,
) -> Result<Json<WebhookSecretRotated>, Failure> {
    let id = endpoint_id(&raw)?;
    let rotated = state.hooks().rotate_secret(&team, &id).await?;
    Ok(Json(WebhookSecretRotated { id: id.to_string(), secret: rotated.secret }))
}

async fn test<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(raw): Path<String>,
    body: Result<Json<TestWebhook>, JsonRejection>,
) -> Result<Json<WebhookTested>, Failure> {
    let Json(input) = body?;
    let id = endpoint_id(&raw)?;
    let event = test_event(input.event.as_deref())?;
    let chosen = event.unwrap_or(WebhookEventType::DeploySucceeded);
    let delivery = state.hooks().test(&team, &id, event).await?;
    Ok(Json(WebhookTested { id: id.to_string(), delivery, event: chosen.as_str().to_owned() }))
}

async fn deliveries<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(raw): Path<String>,
) -> Result<Json<Vec<WebhookDeliveryView>>, Failure> {
    let id = endpoint_id(&raw)?;
    let rows = state.hooks().deliveries(&team, &id).await?;
    Ok(Json(rows.iter().map(delivery_view).collect()))
}

fn endpoint_id(raw: &str) -> Result<WebhookEndpointId, Failure> {
    WebhookEndpointId::parse(raw)
        .map_err(|_| Failure::new(ErrorCode::NotFound, format!("no webhook `{raw}`")))
}

fn named_events(names: &[String]) -> Result<Vec<WebhookEventType>, Failure> {
    if names.is_empty() {
        return Err(Failure::new(ErrorCode::InvalidInput, format!("name at least one event: {}", known())));
    }
    names.iter().map(|name| WebhookEventType::parse(name.trim()).ok_or_else(|| unknown_event(name))).collect()
}

fn test_event(name: Option<&str>) -> Result<Option<WebhookEventType>, Failure> {
    match name.map(str::trim).filter(|name| !name.is_empty()) {
        None => Ok(None),
        Some(name) => WebhookEventType::parse(name).map(Some).ok_or_else(|| unknown_event(name)),
    }
}

fn unknown_event(name: &str) -> Failure {
    Failure::new(ErrorCode::InvalidInput, format!("`{name}` is not a webhook event: {}", known()))
}

fn known() -> String {
    WebhookEventType::ALL.iter().map(|event| event.as_str()).collect::<Vec<_>>().join(", ")
}

fn view(endpoint: &WebhookEndpoint) -> WebhookView {
    WebhookView {
        id: endpoint.id.to_string(),
        url: endpoint.url.to_string(),
        events: endpoint.events.iter().map(|event| event.as_str().to_owned()).collect(),
        enabled: endpoint.enabled,
        created_at: endpoint.created_at.as_millis(),
        updated_at: endpoint.updated_at.as_millis(),
    }
}

fn created_view(endpoint: &WebhookEndpoint, secret: &str) -> WebhookCreated {
    let shown = view(endpoint);
    WebhookCreated {
        id: shown.id,
        url: shown.url,
        events: shown.events,
        enabled: shown.enabled,
        created_at: shown.created_at,
        updated_at: shown.updated_at,
        secret: secret.to_owned(),
    }
}

fn delivery_view(delivery: &WebhookDelivery) -> WebhookDeliveryView {
    WebhookDeliveryView {
        id: delivery.id,
        event: delivery.event.as_str().to_owned(),
        msg_id: delivery.msg_id.clone(),
        status: delivery.status.as_str().to_owned(),
        tries: delivery.tries,
        last_status_code: delivery.last_status_code,
        last_error: delivery.last_error.clone(),
        created_at: delivery.created_at.as_millis(),
        delivered_at: delivery.delivered_at.map(|at| at.as_millis()),
        due: delivery.due.as_millis(),
    }
}

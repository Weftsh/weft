//! `alerts.list`, `alerts.add`, `alerts.remove` and `alerts.settings` (decisions 0100, 0197): the addresses a team's
//! alerts are mailed to; team defaults for production uptime mail; and the page the link mailed to an address opens,
//! outside the contract and with no account, which confirms it on a press of its button and never on the GET a mail
//! scanner makes. The link's token is the only thing that confirms, so the page sends it nowhere: no referrer, and
//! nothing of the page kept by a browser or a proxy.

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use weft_application::alerts::{AlertsError, Named};
use weft_contracts::{
    AddAlertAddress, AlertAddressAdded, AlertAddressRemoved, AlertAddressView, AlertSettingsView, ErrorCode,
    UpdateAlertSettings,
};
use weft_domain::{AlertAddress, EmailAddress, TeamAlertSettings};

use super::Team;
use super::failure::Failure;
use super::pages::{Page, escape, form_field, page};
use crate::analytics::removal;
use crate::errors::because;
use crate::state::{AppState, Stores};

/// The team's addresses and settings, behind the token check with the rest of the API.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/alerts", post(add::<S>).get(list::<S>))
        .route("/v1/alerts/settings", get(settings::<S>).put(update_settings::<S>))
        .route("/v1/alerts/{address}", delete(remove::<S>))
}

impl From<AlertsError> for Failure {
    fn from(error: AlertsError) -> Self {
        let code = match &error {
            AlertsError::Address(_) => ErrorCode::InvalidInput,
            AlertsError::TooMany => ErrorCode::Conflict,
            AlertsError::TooSoon(..) | AlertsError::TeamSpent(..) => ErrorCode::RateLimited,
            AlertsError::NoMail | AlertsError::NotMailed(..) | AlertsError::Store(_) => {
                ErrorCode::Unavailable
            }
        };
        Self::new(code, error.to_string())
    }
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<Vec<AlertAddressView>>, Failure> {
    Ok(Json(state.alerts().list(&team).await?.iter().map(view).collect()))
}

async fn add<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<AddAlertAddress>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<AlertAddressAdded>), Failure> {
    let Json(input) = body?;
    let named = state.alerts().add(&team, &input.address).await?;
    let address = EmailAddress::parse(&input.address).map_err(AlertsError::from)?.to_string();
    let (status, confirmed) = match named {
        Named::Mailed => (StatusCode::CREATED, false),
        Named::AlreadyConfirmed => (StatusCode::OK, true),
    };
    Ok((status, Json(AlertAddressAdded { address, confirmed })))
}

async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(address): Path<String>,
) -> Result<Response, Failure> {
    let removed = state.alerts().remove(&team, &address).await?;
    let address = EmailAddress::parse(&address).map_err(AlertsError::from)?.to_string();
    Ok(removal(removed, AlertAddressRemoved { address, removed }))
}

async fn settings<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<AlertSettingsView>, Failure> {
    Ok(Json(settings_view(&state.alerts().settings(&team).await?)))
}

async fn update_settings<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<UpdateAlertSettings>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<AlertSettingsView>, Failure> {
    let Json(input) = body?;
    let delay = match input.downtime_alert_delay_seconds.as_deref() {
        None => None,
        Some(raw) => Some(raw.parse::<u64>().map_err(|_| {
            Failure::new(
                ErrorCode::InvalidInput,
                format!("`{raw}` is not a number of seconds for downtime_alert_delay_seconds"),
            )
        })?),
    };
    let pause = match input.pause_alerts_during_deploy.as_deref() {
        None => None,
        Some(state) => Some(weft_application::networks::on_or_off(state).ok_or_else(|| {
            Failure::new(
                ErrorCode::InvalidInput,
                format!("`{state}` is not on or off for pause_alerts_during_deploy"),
            )
        })?),
    };
    let settings = state.alerts().set_settings(&team, delay, pause).await?;
    Ok(Json(settings_view(&settings)))
}

fn settings_view(settings: &TeamAlertSettings) -> AlertSettingsView {
    AlertSettingsView {
        downtime_alert_delay_seconds: settings.downtime_alert_delay_seconds(),
        pause_alerts_during_deploy: settings.pause_alerts_during_deploy,
    }
}

fn view(address: &AlertAddress) -> AlertAddressView {
    AlertAddressView {
        address: address.address.to_string(),
        added_at: address.added_at.as_millis(),
        confirmed_at: address.confirmed_at.map(|at| at.as_millis()),
    }
}

#[derive(Deserialize)]
pub(super) struct Link {
    #[serde(default)]
    token: String,
}

const GONE: &str = "<p>This link has been used, or is more than a day old, or the address was removed. Ask whoever \
                    named it to name it again: <code>weft alerts add</code> mails a new link.</p>";

/// The page the mailed link opens: who is asking, and a button that confirms.
pub(super) async fn confirming<S: Stores>(
    State(state): State<AppState<S>>,
    Query(link): Query<Link>,
) -> Response {
    match state.alerts().confirming(&link.token).await {
        Ok(Some((team, address))) => private(page(
            "Confirm Weft alerts",
            &format!(
                "<p>Mail the alerts of the Weft team <strong>{team}</strong> to <strong>{address}</strong>: a server \
                 gone offline or back, production down or back up, a Weft release that broke apps, the servers limit \
                 near, and a takedown.</p>\
                 <form method=\"post\" action=\"/alerts/confirm\"><input type=\"hidden\" name=\"token\" \
                 value=\"{token}\"><button type=\"submit\">Confirm</button></form>",
                team = escape(team.as_str()),
                address = escape(address.as_str()),
                token = escape(&link.token),
            ),
        )),
        Ok(None) => (StatusCode::NOT_FOUND, private(page("This link does not work", GONE))).into_response(),
        Err(error) => unavailable(&error),
    }
}

/// Confirm pressed: the address gets the team's alerts from now.
pub(super) async fn confirm<S: Stores>(State(state): State<AppState<S>>, body: String) -> Response {
    let token = form_field(&body, "token").unwrap_or_default();
    match state.alerts().confirm(&token).await {
        Ok(Some((team, address))) => private(page(
            "Confirmed",
            &format!(
                "<p><strong>{address}</strong> gets the alerts of the Weft team <strong>{team}</strong> from now. \
                 Each mail says how to stop them.</p>",
                team = escape(team.as_str()),
                address = escape(address.as_str()),
            ),
        )),
        Ok(None) => (StatusCode::NOT_FOUND, private(page("This link does not work", GONE))).into_response(),
        Err(error) => unavailable(&error),
    }
}

fn unavailable(error: &AlertsError) -> Response {
    let body = format!("<p>{}. Try again in a minute.</p>", escape(&error.to_string()));
    because(error, (StatusCode::SERVICE_UNAVAILABLE, private(page("Not now", &body))))
}

/// A page nobody keeps and that sends its address, which holds the link's token, nowhere.
fn private(page: Page) -> Response {
    ([(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], page).into_response()
}

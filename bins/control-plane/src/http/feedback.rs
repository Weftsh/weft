//! In-app dashboard feedback (`POST /v1/feedback`): posted same origin by a signed-in member and forwarded to
//! PostHog as `weft_feedback_submitted` with `product: weft`, `source: weft-frontend` and `surface: dashboard`.
//! Off unless the operator set a PostHog key (decision 0028). Events go under the id analytics knows the team by,
//! never a person's login, name or address.

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use weft_adapter_posthog::{APP, FRONTEND};
use weft_application::SessionCaller;
use weft_domain::{Caller, Captured, Outside, Property, TeamId};

use super::auth;
use super::cookies::{self, SESSION};
use crate::errors::because;
use crate::quotas::Quota;
use crate::state::{AppState, Stores};

/// Where the dashboard posts in-app feedback: same origin, so the dashboard's strict policy allows it.
pub(super) const FEEDBACK: &str = "/v1/feedback";

/// Axum's body limit on `/v1/feedback`, a little over `LARGEST_FEEDBACK` so oversized payloads get 413 cleanly.
pub(super) const LARGEST_FEEDBACK_BODY: usize = 16 * 1024;

/// The largest feedback payload accepted.
const LARGEST_FEEDBACK: usize = 8 * 1024;
/// How much of it is forwarded a minute: from each person, and from all of them on one control plane.
const SUBMISSIONS: Quota = Quota { what: "feedback", each: 20, together: 200 };

const MESSAGE_MAX: usize = 2000;
const PATH_MAX: usize = 200;
const EVENT_NAME: &str = "weft_feedback_submitted";

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// Feedback as the dashboard posts it.
#[derive(Debug, Default, Deserialize)]
struct FeedbackSubmission {
    #[serde(default)]
    category: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    page: String,
}

fn valid_category(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "bug" => Some("bug"),
        "idea" => Some("idea"),
        "other" => Some("other"),
        _ => None,
    }
}

async fn caller_for<S: Stores>(
    state: &AppState<S>,
    headers: &HeaderMap,
) -> Result<(TeamId, Caller), Response> {
    if let Some(token) = auth::bearer(headers) {
        return auth::by_token(state, token).await.map(|held| (held.team, held.caller));
    }
    let Some(session) = cookies::read(headers, SESSION, &state.public_url) else {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    };
    match state.accounts().session_caller(session).await {
        Ok(SessionCaller::Member(team, caller)) => Ok((team, caller)),
        Ok(SessionCaller::SignedOut) => Err(StatusCode::UNAUTHORIZED.into_response()),
        Ok(SessionCaller::OnNoTeam(_) | SessionCaller::TooNew(_) | SessionCaller::Invited(_)) => {
            Err(StatusCode::FORBIDDEN.into_response())
        }
        Err(error) => Err(because(&error, StatusCode::SERVICE_UNAVAILABLE)),
    }
}

/// `POST /v1/feedback`: one feedback submission from the dashboard, forwarded to PostHog as
/// `weft_feedback_submitted` labeled `product: weft`, `source: weft-frontend` and `surface: dashboard`.
/// Answers 204 when taken, 403 from another site, 401 when signed out, 413 when too large, 400 when malformed,
/// and 429 past the minute's count.
pub(super) async fn submit<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !crate::errors::same_origin(&headers, &state.public_url) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (team, caller) = match caller_for(&state, &headers).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if body.len() > LARGEST_FEEDBACK {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(submission) = serde_json::from_slice::<FeedbackSubmission>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(category) = valid_category(&submission.category) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let message = cut(submission.message.trim(), MESSAGE_MAX);
    if message.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let now = state.clock.now();
    if state.counted.quotas.take(&SUBMISSIONS, &caller.identity(), now).is_err() {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if let Some(analytics) = state.analytics.clone() {
        let raw_page = submission.page.split(['?', '#']).next().unwrap_or_default().trim();
        let page = if raw_page.is_empty() { "/".to_owned() } else { cut(raw_page, PATH_MAX) };
        let by = match caller {
            Caller::Operator => "operator",
            Caller::Member(_) => "member",
            Caller::Agent { .. } => "agent",
            Caller::Reader { .. } => "reader",
            Caller::App(_) => "app",
            Caller::Demo => "demo",
        };
        let team = state.analytics_id(&team);
        let properties = BTreeMap::from([
            ("product".to_owned(), APP.into()),
            ("source".to_owned(), FRONTEND.into()),
            ("surface".to_owned(), "dashboard".into()),
            ("category".to_owned(), category.into()),
            ("message".to_owned(), Property::outside(Outside::Feedback, message)),
            ("page".to_owned(), Property::outside(Outside::Feedback, page)),
            ("team".to_owned(), team.into()),
            ("by".to_owned(), by.into()),
        ]);
        let event = Captured {
            event: EVENT_NAME.to_owned(),
            distinct_id: team.to_string(),
            properties,
            numbers: BTreeMap::new(),
            at: now,
        };
        crate::loops::aside(async move {
            if let Err(error) = analytics.capture_boxed(vec![event]).await {
                tracing::error!(%error, "feedback was not sent on");
            }
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;

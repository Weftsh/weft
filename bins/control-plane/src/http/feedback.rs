//! In-app dashboard feedback (`POST /v1/feedback`): posted same origin by a signed-in member and forwarded to
//! PostHog as `weft_feedback_submitted` with `product: weft`, `source: weft-frontend` and `surface: dashboard`.
//! Off unless the operator set a PostHog key (decision 0028). Events go under the team's id, never a person's login,
//! name or address.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use weft_adapter_posthog::{APP, FRONTEND};
use weft_application::SessionCaller;
use weft_domain::{Caller, Captured, TeamId, Timestamp};

use super::auth;
use super::cookies::{self, SESSION};
use crate::state::{AppState, Stores};

/// Where the dashboard posts in-app feedback: same origin, so the dashboard's strict policy allows it.
pub(super) const FEEDBACK: &str = "/v1/feedback";

/// Axum's body limit on `/v1/feedback`, a little over `LARGEST_FEEDBACK` so oversized payloads get 413 cleanly.
pub(super) const LARGEST_FEEDBACK_BODY: usize = 16 * 1024;

/// The largest feedback payload accepted.
const LARGEST_FEEDBACK: usize = 8 * 1024;
/// How many feedback submissions one control plane forwards a minute.
const FEEDBACK_A_MINUTE: u32 = 20;

const MESSAGE_MAX: usize = 2000;
const PATH_MAX: usize = 200;
const EVENT_NAME: &str = "weft_feedback_submitted";

#[derive(Debug, Default)]
struct PerMinute {
    minute: AtomicU32,
    count: AtomicU32,
}

#[allow(clippy::cast_possible_truncation)]
fn minute_of(now: Timestamp) -> u32 {
    ((now.as_millis() / 60_000) % (1 << 32)) as u32
}

impl PerMinute {
    fn allow(&self, most: u32, now: Timestamp) -> bool {
        let minute = minute_of(now);
        if self.minute.swap(minute, Ordering::Relaxed) != minute {
            self.count.store(0, Ordering::Relaxed);
        }
        self.count.fetch_add(1, Ordering::Relaxed) < most
    }

    /// Clears the minute's count so each feedback test starts from a free quota (tests share one process).
    #[cfg(test)]
    fn reset(&self) {
        self.minute.store(0, Ordering::Relaxed);
        self.count.store(0, Ordering::Relaxed);
    }
}

static FEEDBACK_SEEN: PerMinute = PerMinute { minute: AtomicU32::new(0), count: AtomicU32::new(0) };

/// Free the process-wide feedback quota before a test that posts, so parallel cases do not share a spent minute.
#[cfg(test)]
fn clear_feedback_quota() {
    FEEDBACK_SEEN.reset();
}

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
        return auth::by_token(state, token).await;
    }
    let Some(session) = cookies::read(headers, SESSION, &state.public_url) else {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    };
    match state.accounts().session_caller(session).await {
        Ok(SessionCaller::Member(team, caller)) => Ok((team, caller)),
        Ok(SessionCaller::SignedOut) => Err(StatusCode::UNAUTHORIZED.into_response()),
        Ok(SessionCaller::OnNoTeam(_) | SessionCaller::TooNew(_)) => {
            Err(StatusCode::FORBIDDEN.into_response())
        }
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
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
    if !FEEDBACK_SEEN.allow(FEEDBACK_A_MINUTE, now) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if let Some(analytics) = state.analytics.clone() {
        let raw_page = submission.page.split(['?', '#']).next().unwrap_or_default().trim();
        let page = if raw_page.is_empty() { "/".to_owned() } else { cut(raw_page, PATH_MAX) };
        let by = match caller {
            Caller::Operator => "operator",
            Caller::Member(_) => "member",
            Caller::Agent { .. } => "agent",
            Caller::App(_) => "app",
        };
        let properties = BTreeMap::from([
            ("product".to_owned(), APP.to_owned()),
            ("source".to_owned(), FRONTEND.to_owned()),
            ("surface".to_owned(), "dashboard".to_owned()),
            ("category".to_owned(), category.to_owned()),
            ("message".to_owned(), message),
            ("page".to_owned(), page),
            ("team".to_owned(), team.to_string()),
            ("by".to_owned(), by.to_owned()),
        ]);
        let event =
            Captured { event: EVENT_NAME.to_owned(), distinct_id: team.to_string(), properties, at: now };
        tokio::spawn(async move {
            if let Err(error) = analytics.capture_boxed(vec![event]).await {
                eprintln!("feedback tracking: {error}");
            }
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;

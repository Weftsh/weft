//! GitHub's webhook (`weft_contracts::WEBHOOK_ROUTES`): a push deploys the pushed branch at its commit.
//!
//! The delivery's only credential is its signature: `X-Hub-Signature-256` is HMAC-SHA256 of the exact body
//! under the webhook secret, checked in constant time before the body is even parsed.

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use weft_contracts::ErrorCode;

use super::failure::Failure;
use crate::state::{AppState, Stores};

#[derive(Debug, Deserialize)]
struct Push {
    #[serde(rename = "ref")]
    reference: String,
    after: String,
    #[serde(default)]
    deleted: bool,
    repository: Repository,
}

#[derive(Debug, Deserialize)]
struct Repository {
    full_name: String,
}

pub(super) async fn deliver<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), Failure> {
    let Some(auth) = &state.github_webhook else {
        return Err(Failure::new(
            ErrorCode::NotFound,
            "GitHub webhooks are not enabled here: set WEFT_GITHUB_WEBHOOK_SECRET",
        ));
    };
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("sha256="))
        .and_then(hex);
    if !signature.is_some_and(|tag| auth.verify(&body, &tag)) {
        return Err(Failure::new(
            ErrorCode::Unauthorized,
            "the delivery is not signed with this webhook's secret",
        ));
    }
    match headers.get("x-github-event").and_then(|v| v.to_str().ok()) {
        Some("ping") => Ok((StatusCode::OK, Json(json!({ "pong": true })))),
        Some("push") => push(&state, &body).await,
        other => Ok((StatusCode::ACCEPTED, Json(json!({ "ignored": other.unwrap_or("an unnamed event") })))),
    }
}

async fn push<S: Stores>(state: &AppState<S>, body: &[u8]) -> Result<(StatusCode, Json<Value>), Failure> {
    let push: Push = serde_json::from_slice(body)
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, format!("not a push GitHub sends: {e}")))?;
    // Tags and deleted branches build nothing (a deleted branch's preview stays until its project goes).
    let Some(branch) = push.reference.strip_prefix("refs/heads/").filter(|_| !push.deleted) else {
        return Ok((StatusCode::ACCEPTED, Json(json!({ "deployments": [], "ignored": push.reference }))));
    };
    let mut started = Vec::new();
    for project in state.projects().list(&state.team).await? {
        if !project.repo.to_string().eq_ignore_ascii_case(&push.repository.full_name) {
            continue;
        }
        if let Some((revision, _)) = state.builds().deploy_push(&project, branch, &push.after).await? {
            started
                .push(json!({ "project": project.name.to_string(), "deployment": revision.id.to_string() }));
        }
    }
    Ok((StatusCode::ACCEPTED, Json(json!({ "deployments": started }))))
}

/// Lowercase or uppercase hexadecimal to bytes; `None` for anything else.
fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| text.get(i..i + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect()
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;

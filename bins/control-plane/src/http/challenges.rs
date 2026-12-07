//! The values of servers' DNS-01 challenges (decision 0101): an agent asks for one to be published (`PUT
//! /v1/agent/challenges`), answered once this control plane's publisher has it, and a second more, so the other
//! control planes, told of the change, have it too; and takes it back (`DELETE`), whatever the authority said.

use std::time::Duration;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use weft_application::ChallengeError;
use weft_contracts::ErrorCode;
use weft_contracts::challenges::{ChallengeKept, ChallengeValue};
use weft_ports::Clock;

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// How long after its own publisher has a value a keep is answered: time for the other control planes, told of the
/// change at once, to publish it as well.
pub(crate) const SETTLE: Duration = Duration::from_secs(1);

/// The longest a keep waits for its value to be published, well within the 90 seconds a router's order waits on
/// its authority.
const MOST: Duration = Duration::from_secs(60);

impl From<ChallengeError> for Failure {
    fn from(error: ChallengeError) -> Self {
        let code = match &error {
            ChallengeError::NotOffered | ChallengeError::NotYours => ErrorCode::Forbidden,
            ChallengeError::Name(_) | ChallengeError::Value => ErrorCode::InvalidInput,
            ChallengeError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

/// Keeps a value for the calling server and answers once it is published, or 503 when it is not within a minute.
pub(super) async fn keep<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<ChallengeValue>, JsonRejection>,
) -> Result<Json<ChallengeKept>, Failure> {
    let Json(asked) = body?;
    let server = agent.as_server(&asked.server)?;
    // Watched before it is kept, so a pass that publishes it straight away is still seen.
    let mut published = state.challenges_published.subscribe();
    let now = state.clock.now();
    let kept = state.challenges().keep(&agent.team, &server, &asked.name, &asked.value, now).await?;
    state.changes.announce(None).await;
    let holds = |all: &weft_domain::Challenges| all.get(&kept.name).is_some_and(|v| v.contains(&kept.value));
    match tokio::time::timeout(MOST, published.wait_for(holds)).await {
        Ok(Ok(_)) => {}
        Ok(Err(_)) | Err(_) => {
            return Err(Failure::new(
                ErrorCode::Unavailable,
                format!("{} could not be published within a minute: ask again", kept.name),
            ));
        }
    }
    tokio::time::sleep(SETTLE).await;
    Ok(Json(ChallengeKept { name: kept.name, value: kept.value, until: kept.until.as_millis() }))
}

/// Takes the calling server's value back; the next names pass takes it down.
pub(super) async fn take_back<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<ChallengeValue>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(asked) = body?;
    let server = agent.as_server(&asked.server)?;
    state.challenges().take_back(&server, &asked.name, &asked.value).await?;
    state.changes.announce(None).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
#[path = "challenges_tests.rs"]
mod tests;

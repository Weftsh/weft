//! A team's daily allowance around each add (decision 0088): a slot taken before a project or server is added,
//! refused at the allowance with how long to wait, and given back when the add is refused after all.

use std::future::Future;

use weft_application::AllowanceError;
use weft_contracts::ErrorCode;
use weft_domain::TeamId;
use weft_domain::allowance::Added;

use super::failure::Failure;
use crate::state::{AppState, Stores};

impl From<AllowanceError> for Failure {
    fn from(error: AllowanceError) -> Self {
        let code = match &error {
            AllowanceError::Spent(_) => ErrorCode::RateLimited,
            AllowanceError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

/// Adds what `add` makes for `team`, under one of its allowance of `kind`. A refused add gives its slot back, so
/// only what was added counts; a control plane that stops between the two leaves the slot taken, on the side of the
/// allowance.
pub(super) async fn within<S: Stores, T, E>(
    state: &AppState<S>,
    team: &TeamId,
    kind: Added,
    add: impl Future<Output = Result<T, E>>,
) -> Result<T, Failure>
where
    Failure: From<E>,
{
    let slot = state.allowances().take(team, kind).await?;
    let added = add.await;
    if added.is_err()
        && let Some(slot) = slot
        && let Err(error) = state.allowances().give_back(slot).await
    {
        tracing::error!(
            %team,
            kind = kind.as_str(),
            %error,
            "what was refused kept its slot in the day's allowance"
        );
    }
    Ok(added?)
}

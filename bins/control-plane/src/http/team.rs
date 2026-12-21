//! The team a request acts for (decision 0041): the team of the token it carries, found by `require_token`,
//! the first team for the operator's token. Every route behind the token check reads and writes that team's
//! things alone.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use weft_contracts::ErrorCode;
use weft_domain::{GitHubUser, TeamId};

use super::failure::Failure;
use crate::state::{AppState, Stores};

#[derive(Debug, Clone)]
pub(crate) struct Team(pub(crate) TeamId);

impl<S: Send + Sync> FromRequestParts<S> for Team {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Self>().cloned().ok_or_else(|| {
            // Only a route outside the token check could get here: a mistake in the router, not the caller's.
            Failure::new(ErrorCode::Unavailable, "this route does not know which team it is for")
        })
    }
}

/// The team a person signed in with GitHub acts for: the first they joined, or, open to sign-up, a team of their
/// own (decision 0041), for an account old enough (decision 0088). `None` for someone on none, or where nobody could
/// say: what they do is no team's then, and least of all the first's, which is the operator's.
pub(super) async fn team_of<S: Stores>(state: &AppState<S>, user: &GitHubUser) -> Option<TeamId> {
    state.accounts().team_of(user).await.ok().flatten().map(|on| on.team)
}

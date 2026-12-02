//! The team's members, and what proves who is calling (decision 0013).

use crate::github::{GitHubLogin, GitHubUser};
use crate::time::Timestamp;

/// Someone on the team, by GitHub login: they may use the API, and open the team's previews.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub login: GitHubLogin,
    pub added_at: Timestamp,
}

/// A browser signed in to the control plane: who GitHub said they were, and until when (12 hours, as a
/// preview session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    pub user: GitHubUser,
    pub until: Timestamp,
}

/// A personal API token as kept: its digest, never the token. It acts for its login while that login is a
/// member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiToken {
    /// Names the token for listing and revoking: `tok_...`.
    pub id: String,
    pub digest: String,
    pub login: GitHubLogin,
    pub created_at: Timestamp,
}

/// Who an API request comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// The operator's own token (`WEFT_TOKEN`).
    Operator,
    Member(GitHubLogin),
}

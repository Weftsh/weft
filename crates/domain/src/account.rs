//! The team's members, and what proves who is calling (decision 0013).

use crate::agent_token::AgentScope;
use crate::github::{GitHubLogin, GitHubUser};
use crate::ids::TeamId;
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

/// An API token as kept: its digest, never the token. A personal one (`weft login`) acts for its login while
/// that login is a member; an agent's (decision 0030) acts for whoever made it, within its scope, until it
/// runs out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiToken {
    /// Names the token for listing and revoking: `tok_...`.
    pub id: String,
    /// The team it acts for: every request made with it is that team's (decision 0041).
    pub team: TeamId,
    pub digest: String,
    /// Whose it is: a member's, or `None` for an agent token made with the operator's token.
    pub login: Option<GitHubLogin>,
    pub created_at: Timestamp,
    /// What makes it an agent's; a personal token has none.
    pub agent: Option<AgentGrant>,
}

/// What makes a token an agent's: its name, what it reaches, and when it stops working.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentGrant {
    pub name: String,
    pub scope: AgentScope,
    pub expires_at: Timestamp,
}

/// Who an API request comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// The operator's own token (`WEFT_TOKEN`).
    Operator,
    Member(GitHubLogin),
    /// An agent token: which one, whose (`None`: the operator's), and what it reaches.
    Agent {
        id: String,
        name: String,
        of: Option<GitHubLogin>,
        scope: AgentScope,
    },
}

impl Caller {
    /// Whose idempotency keys a request's are: the operator's, a member's, or one agent token's.
    pub fn identity(&self) -> String {
        match self {
            Self::Operator => "operator".to_owned(),
            Self::Member(login) => format!("member:{login}"),
            Self::Agent { id, .. } => format!("agent:{id}"),
        }
    }

    /// How the activity log names who made a change: a login, the operator's token, or an agent token and
    /// whose it is.
    pub fn named(&self) -> String {
        match self {
            Self::Operator => "the operator's token".to_owned(),
            Self::Member(login) => login.to_string(),
            Self::Agent { id, name, of: Some(login), .. } => format!("agent token {name} ({id}) of {login}"),
            Self::Agent { id, name, of: None, .. } => format!("agent token {name} ({id}) of the operator"),
        }
    }
}

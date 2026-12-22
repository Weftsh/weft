//! Tokens for agents on the wire (decision 0030). The token itself is in the answer to `tokens.create` alone.

use serde::{Deserialize, Serialize};

/// The body of `tokens.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateToken {
    /// What the agent is called: `claude`, `ci-release`.
    pub name: String,
    /// The one project it reaches.
    pub project: String,
    /// `previews` (absent) or `production`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<String>,
    /// How many days it works for, as text (30 when absent, at most 365).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<String>,
}

/// A token as listed: what it is and reaches, never the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TokenView {
    pub id: String,
    /// The agent's name; absent for a personal token from `weft login`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whose it is: a member's login; absent for one made with the operator's token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// For an agent's: the project it reaches, and `previews` or `production`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
    /// When it stops working (decision 0066); absent from a control plane before it, whose personal tokens last
    /// while their person is a member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// The MCP client a member's token was given to, by the name that client gave itself (decision 0161); absent for
    /// `weft login`'s own and for an agent's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// For a client's: `full`, all that its member can do, or `read`, projects, deployments, logs and metrics alone
    /// (decision 0241).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    /// For a client let in to read chosen projects alone: those there still are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<Vec<String>>,
}

/// The answer to `tokens.create`: the token, shown this once, and what it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TokenCreated {
    pub token: String,
    #[serde(flatten)]
    pub view: TokenView,
}

/// Without the token: whoever reads a log would hold it.
impl std::fmt::Debug for TokenCreated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { token: _, view } = self;
        f.debug_struct("TokenCreated").field("view", view).finish_non_exhaustive()
    }
}

/// The answer to `tokens.revoke`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TokenRevoked {
    pub id: String,
    /// False when there was no token with that id.
    pub revoked: bool,
}

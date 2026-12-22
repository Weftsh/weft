//! Bypass tokens on the wire. The token itself crosses once, in the answer to `bypass.create`.

use serde::{Deserialize, Serialize};

/// The header automation sends a bypass token in, as Vercel's `x-vercel-protection-bypass`.
pub const BYPASS_HEADER: &str = "x-weft-protection-bypass";
/// Sent with the token and `true`, the router also sets a cookie, so a browser keeps the access.
pub const SET_BYPASS_COOKIE_HEADER: &str = "x-weft-set-bypass-cookie";
pub const BYPASS_COOKIE: &str = "weft_bypass";

/// The body of `bypass.create`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBypass {
    /// `previews` (the default), or `previews-and-production`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// A new token: shown this once, never again.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BypassCreated {
    pub id: String,
    pub token: String,
    pub scope: String,
}

/// Without the token: whoever reads a log would hold it.
impl std::fmt::Debug for BypassCreated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { id, token: _, scope } = self;
        f.debug_struct("BypassCreated").field("id", id).field("scope", scope).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BypassView {
    pub id: String,
    pub scope: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BypassList {
    pub tokens: Vec<BypassView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BypassRevoked {
    pub id: String,
    pub revoked: bool,
}

/// One token's digest in the routing table, for routers to check tokens against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BypassDigest {
    pub project: String,
    pub digest: String,
    pub scope: String,
}

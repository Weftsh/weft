//! The team's members and who is calling, on the wire (decision 0013).

use serde::{Deserialize, Serialize};
use weft_domain::Member;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AddMember {
    /// A GitHub login.
    pub login: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberView {
    pub login: String,
    /// Milliseconds since the Unix epoch.
    pub added_at: u64,
}

impl MemberView {
    pub fn of(member: &Member) -> Self {
        Self { login: member.login.to_string(), added_at: member.added_at.as_millis() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberAdded {
    pub login: String,
    /// False when they were a member already.
    pub added: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberList {
    pub members: Vec<MemberView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberRemoved {
    pub login: String,
    /// False when they were not a member.
    pub removed: bool,
}

/// Who the API took a request to be from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct WhoAmI {
    /// The member's GitHub login; absent for the operator's token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// True for the operator's own token (`WEFT_TOKEN`).
    pub operator: bool,
    /// For an agent token: its id, name, and what it reaches, as `tokens.list` shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<crate::TokenView>,
    /// True when this control plane bills each team for its plan (decision 0087): `weft billing` has one to show.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bills: bool,
    /// True when this control plane mails alerts (decision 0100): `weft alerts add` can name an address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mails: bool,
}

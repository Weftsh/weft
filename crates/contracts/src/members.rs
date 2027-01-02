//! The team's members and who is calling, on the wire (decision 0013).

use serde::{Deserialize, Serialize};
use weft_domain::{Invitation, Member};

/// On every answer of an operation to a browser's session whose team is known: that team's id, as `auth.whoami` says it
/// (decision 0259). On a request it says nothing.
pub const TEAM_HEADER: &str = "x-weft-team";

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
    /// Who asked them onto the team, while they have not said yes: until then they are not on it, and open nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invited_by: Option<String>,
}

impl MemberView {
    pub fn of(member: &Member) -> Self {
        Self { login: member.login.to_string(), added_at: member.added_at.as_millis(), invited_by: None }
    }

    pub fn invited(invitation: &Invitation) -> Self {
        let Invitation { login, by, at, .. } = invitation;
        Self { login: login.to_string(), added_at: at.as_millis(), invited_by: Some(by.clone()) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberAdded {
    pub login: String,
    /// False when they were a member, or asked to be, already.
    pub added: bool,
    /// Where they say yes, on a control plane open to sign-up: they are asked, and on the team once they have. Absent
    /// where they are on it at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_at: Option<String>,
}

impl MemberAdded {
    /// What came of it, as the CLI and the page after GitHub say it.
    pub fn said(&self) -> String {
        let Self { login, added, join_at } = self;
        match join_at {
            Some(at) => {
                let asked = if *added { "is asked" } else { "has been asked, and has not said yes yet," };
                format!("{login} {asked} onto your team: they are on it once they say yes at {at}")
            }
            None if *added => {
                format!("Added {login}: they can sign in with GitHub, use the API and open previews.")
            }
            None => format!("{login} is a member already."),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberList {
    pub members: Vec<MemberView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemberRemoved {
    pub login: String,
    /// False when they were not a member, nor asked to be.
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
    /// The team the request acts for. A control plane from before this said it leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    /// The team's id in product analytics (decision 0028): made of a number alone, so it names nobody, and
    /// the dashboard identifies itself with it there, joining its pageviews to the team's events
    /// (issue 2573). A control plane from before this said it leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analytics_id: Option<String>,
    /// For an agent token: its id, name, and what it reaches, as `tokens.list` shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<crate::TokenView>,
    /// True when this control plane bills each team for its plan (decision 0087): `weft billing` has one to show.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bills: bool,
    /// True when this control plane mails alerts (decision 0100): `weft alerts add` can name an address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mails: bool,
    /// The domain this control plane's projects get their addresses under (`WEFT_PLATFORM_DOMAIN`): production answers at
    /// `<project>-<scope>.<domain>`. A control plane from before this said it leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apps_domain: Option<String>,
    /// In Weft's demo team alone: that it is the demo, that all of it is made-up sample data, and that nothing in it can
    /// be changed (decision 2431). A page says it to whoever looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_who_is_calling_from_a_control_plane_that_does_not_say_its_domain() {
        let older = r#"{"login":"octocat","operator":false,"team":"team_1"}"#;
        let who: WhoAmI = serde_json::from_str(older).unwrap();
        assert_eq!((who.login.as_deref(), &who.apps_domain), (Some("octocat"), &None));
        assert_eq!(serde_json::to_string(&who).unwrap(), older, "and says nothing of one");
    }
}

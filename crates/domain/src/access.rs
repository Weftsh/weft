//! Who may open a protected deployment (PRD, "Zero-trust previews").
//!
//! Every request to a preview, and to production when the project protects it, is decided here before it
//! reaches or wakes the app. The router evaluates the same function locally with cached policy, so previews
//! stay protected when the control plane is unreachable.

use std::collections::BTreeSet;

use crate::ids::ProjectId;
use crate::time::Timestamp;

/// Which deployment of a project a request is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Preview,
    Production,
}

/// A project's access policy. `Default` is the PRD's: team members only, production public.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessPolicy {
    pub team_members: bool,
    /// Every member of these GitHub organisations, lowercase: `acme`.
    pub github_orgs: BTreeSet<String>,
    /// Members of these GitHub teams, lowercase `org/team`: `acme/design`.
    pub github_teams: BTreeSet<String>,
    /// These GitHub users, lowercase logins.
    pub github_users: BTreeSet<String>,
    pub share_links: bool,
    pub bypass_tokens: bool,
    pub protect_production: bool,
    /// No public address: its names are not published and the router serves no visitor on them; only its private
    /// networks reach it (decision 0167).
    pub private: bool,
    /// The ids of this project's revoked share links, as its servers' routing tables name them (decision 0186): never
    /// kept with the project.
    pub revoked_links: BTreeSet<String>,
    /// Those it names in words this release cannot read (`Grantee::Unread`): kept and shown, and let in by nothing.
    pub unread: BTreeSet<String>,
}

impl Default for AccessPolicy {
    fn default() -> Self {
        Self {
            team_members: true,
            github_orgs: BTreeSet::new(),
            github_teams: BTreeSet::new(),
            github_users: BTreeSet::new(),
            share_links: false,
            bypass_tokens: false,
            protect_production: false,
            private: false,
            revoked_links: BTreeSet::new(),
            unread: BTreeSet::new(),
        }
    }
}

/// A signed-in GitHub identity, as checked at sign-in and re-checked on every session refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubIdentity {
    pub login: String,
    pub orgs: BTreeSet<String>,
    pub teams: BTreeSet<String>,
    /// Whether this person is on the project's team in Weft.
    pub team_member: bool,
}

/// What a bypass token may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TokenScope {
    Previews,
    PreviewsAndProduction,
}

impl TokenScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Previews => "previews",
            Self::PreviewsAndProduction => "previews-and-production",
        }
    }

    /// `previews`, or `previews-and-production` (`production` for short); empty means previews.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "" | "previews" => Some(Self::Previews),
            "previews-and-production" | "production" => Some(Self::PreviewsAndProduction),
            _ => None,
        }
    }
}

/// The most bypass tokens a project may have: each is in the routing table of every server of its team.
pub const MAX_BYPASS_TOKENS: usize = 100;

/// A bypass token as kept: never the token itself, only its digest (`weft_ports::Tokens`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BypassToken {
    /// Names the token for listing and revoking: `byp_...`.
    pub id: String,
    pub digest: String,
    pub scope: TokenScope,
    pub created_at: Timestamp,
}

/// What the router knows about whoever sent the request, after verifying any cookie, link or token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visitor {
    Anonymous,
    GitHub(GitHubIdentity),
    /// A link the control plane signed: its id, for a link made since decision 0186, names it if it is revoked.
    ShareLink {
        project: ProjectId,
        expires_at: Timestamp,
        id: Option<String>,
    },
    BypassToken {
        project: ProjectId,
        scope: TokenScope,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowedBy {
    Unprotected,
    TeamMember,
    NamedUser,
    GitHubOrg,
    GitHubTeam,
    ShareLink,
    BypassToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Denied {
    #[error("this GitHub account is not allowed to open this deployment")]
    NotAllowed,
    #[error("share links are turned off for this project")]
    ShareLinksOff,
    #[error("this share link has expired")]
    LinkExpired,
    #[error("this share link was revoked")]
    LinkRevoked,
    #[error("bypass tokens are turned off for this project")]
    BypassTokensOff,
    #[error("this token does not reach production")]
    OutOfScope,
    #[error("this link or token belongs to another project")]
    WrongProject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow(AllowedBy),
    /// No credential: send the visitor to sign in.
    SignIn,
    Deny(Denied),
}

pub fn decide(
    policy: &AccessPolicy,
    project: &ProjectId,
    environment: Environment,
    visitor: &Visitor,
    now: Timestamp,
) -> Decision {
    if environment == Environment::Production && !policy.protect_production {
        return Decision::Allow(AllowedBy::Unprotected);
    }
    match visitor {
        Visitor::Anonymous => Decision::SignIn,
        Visitor::GitHub(identity) => github(policy, identity),
        Visitor::ShareLink { project: for_project, expires_at, id } => {
            if !policy.share_links {
                Decision::Deny(Denied::ShareLinksOff)
            } else if for_project != project {
                Decision::Deny(Denied::WrongProject)
            } else if id.as_ref().is_some_and(|id| policy.revoked_links.contains(id)) {
                Decision::Deny(Denied::LinkRevoked)
            } else if now >= *expires_at {
                Decision::Deny(Denied::LinkExpired)
            } else {
                Decision::Allow(AllowedBy::ShareLink)
            }
        }
        Visitor::BypassToken { project: for_project, scope } => {
            if !policy.bypass_tokens {
                Decision::Deny(Denied::BypassTokensOff)
            } else if for_project != project {
                Decision::Deny(Denied::WrongProject)
            } else if environment == Environment::Production && *scope == TokenScope::Previews {
                Decision::Deny(Denied::OutOfScope)
            } else {
                Decision::Allow(AllowedBy::BypassToken)
            }
        }
    }
}

fn github(policy: &AccessPolicy, identity: &GitHubIdentity) -> Decision {
    let lower = |set: &BTreeSet<String>| set.iter().map(|s| s.to_ascii_lowercase()).collect::<BTreeSet<_>>();
    if policy.team_members && identity.team_member {
        Decision::Allow(AllowedBy::TeamMember)
    } else if policy.github_users.contains(&identity.login.to_ascii_lowercase()) {
        Decision::Allow(AllowedBy::NamedUser)
    } else if !policy.github_orgs.is_disjoint(&lower(&identity.orgs)) {
        Decision::Allow(AllowedBy::GitHubOrg)
    } else if !policy.github_teams.is_disjoint(&lower(&identity.teams)) {
        Decision::Allow(AllowedBy::GitHubTeam)
    } else {
        Decision::Deny(Denied::NotAllowed)
    }
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;

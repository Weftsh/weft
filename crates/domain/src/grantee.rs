//! Who a project's access policy lets in, as people name them (decision 0019): `team-members`, `org:acme`,
//! `team:acme/design` or `user:octocat`.

use crate::access::AccessPolicy;
use crate::github::GitHubLogin;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grantee {
    /// The team's members in Weft.
    TeamMembers,
    /// Every member of a GitHub organisation.
    Org(String),
    /// Members of a GitHub team, `org/team`.
    Team(String),
    /// One GitHub user.
    User(String),
    /// Whoever holds an unexpired share link (decision 0020).
    ShareLinks,
    /// Someone kept in words this release cannot read, as a control plane of a later one may have written them. Lets
    /// nobody in, is shown as it is kept, and is never read from what a person types, but to be taken off
    /// (`AccessPolicy::unread_named`).
    Unread(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not someone a policy can name: use team-members, org:<org>, team:<org>/<team>, user:<login> or \
     share-links"
)]
pub struct GranteeError(pub String);

/// The most a project's access policy may name, each in the routing table of every server of its team. A GitHub
/// organisation or team is one, however many people are in it.
pub const MAX_GRANTEES: usize = 200;

/// A GitHub team's slug: lowercase letters, digits, `-` and `_`.
fn team_slug(slug: &str) -> bool {
    (1..=100).contains(&slug.len()) && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Grantee {
    pub fn parse(text: &str) -> Result<Self, GranteeError> {
        let wrong = || GranteeError(text.trim().to_owned());
        let text = text.trim();
        if text.eq_ignore_ascii_case("team-members") {
            return Ok(Self::TeamMembers);
        }
        if text.eq_ignore_ascii_case("share-links") {
            return Ok(Self::ShareLinks);
        }
        let (kind, name) = text.split_once(':').ok_or_else(wrong)?;
        let login = |name: &str| GitHubLogin::parse(name).map(|l| l.as_str().to_owned()).map_err(|_| wrong());
        match kind.to_ascii_lowercase().as_str() {
            "org" => Ok(Self::Org(login(name)?)),
            "user" => Ok(Self::User(login(name)?)),
            "team" => {
                let (org, slug) = name.split_once('/').ok_or_else(wrong)?;
                let slug = slug.to_ascii_lowercase();
                if !team_slug(&slug) {
                    return Err(wrong());
                }
                Ok(Self::Team(format!("{}/{slug}", login(org)?)))
            }
            _ => Err(wrong()),
        }
    }
}

impl std::fmt::Display for Grantee {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TeamMembers => f.write_str("team-members"),
            Self::Org(org) => write!(f, "org:{org}"),
            Self::Team(team) => write!(f, "team:{team}"),
            Self::User(login) => write!(f, "user:{login}"),
            Self::ShareLinks => f.write_str("share-links"),
            Self::Unread(words) => f.write_str(words),
        }
    }
}

impl AccessPolicy {
    /// Lets `who` in. Says whether anything changed.
    pub fn allow(&mut self, who: &Grantee) -> bool {
        match who {
            Grantee::TeamMembers => !std::mem::replace(&mut self.team_members, true),
            Grantee::Org(org) => self.github_orgs.insert(org.clone()),
            Grantee::Team(team) => self.github_teams.insert(team.clone()),
            Grantee::User(login) => self.github_users.insert(login.clone()),
            Grantee::ShareLinks => !std::mem::replace(&mut self.share_links, true),
            Grantee::Unread(words) => self.unread.insert(words.clone()),
        }
    }

    /// Stops letting `who` in. Says whether anything changed.
    pub fn deny(&mut self, who: &Grantee) -> bool {
        match who {
            Grantee::TeamMembers => std::mem::replace(&mut self.team_members, false),
            Grantee::Org(org) => self.github_orgs.remove(org),
            Grantee::Team(team) => self.github_teams.remove(team),
            Grantee::User(login) => self.github_users.remove(login),
            Grantee::ShareLinks => std::mem::replace(&mut self.share_links, false),
            Grantee::Unread(words) => self.unread.remove(words),
        }
    }

    /// The one this policy names in exactly the words `text`, which this release cannot read, for a person to take off:
    /// `Grantee::parse` refuses such words, so nothing else would reach them.
    pub fn unread_named(&self, text: &str) -> Option<Grantee> {
        self.unread.get(text.trim()).cloned().map(Grantee::Unread)
    }

    /// The policy that lets in exactly `grantees`, protecting production or not.
    pub fn from_grantees(grantees: &[Grantee], protect_production: bool) -> Self {
        let mut policy = Self { team_members: false, protect_production, ..Self::default() };
        for who in grantees {
            policy.allow(who);
        }
        policy
    }

    /// Everyone it lets in, as people name them.
    pub fn grantees(&self) -> Vec<Grantee> {
        let mut all = Vec::new();
        if self.team_members {
            all.push(Grantee::TeamMembers);
        }
        all.extend(self.github_orgs.iter().cloned().map(Grantee::Org));
        all.extend(self.github_teams.iter().cloned().map(Grantee::Team));
        all.extend(self.github_users.iter().cloned().map(Grantee::User));
        if self.share_links {
            all.push(Grantee::ShareLinks);
        }
        all.extend(self.unread.iter().cloned().map(Grantee::Unread));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_who_a_policy_names() {
        assert_eq!(Grantee::parse("team-members"), Ok(Grantee::TeamMembers));
        assert_eq!(Grantee::parse("org:Acme"), Ok(Grantee::Org("acme".to_owned())));
        assert_eq!(Grantee::parse("team:acme/Design"), Ok(Grantee::Team("acme/design".to_owned())));
        assert_eq!(Grantee::parse("user:@Octocat"), Ok(Grantee::User("octocat".to_owned())));
        for wrong in ["octocat", "org:", "team:acme", "user:-x", "group:acme", "team:acme/de sign"] {
            assert!(Grantee::parse(wrong).is_err(), "{wrong}");
        }
        assert_eq!(Grantee::parse("team:acme/design").unwrap().to_string(), "team:acme/design");
    }

    #[test]
    fn words_nobody_can_read_let_nobody_in_and_are_still_named() {
        let policy = AccessPolicy::from_grantees(&[Grantee::Unread("group:finance".to_owned())], true);
        assert!(!policy.team_members && !policy.share_links && policy.github_users.is_empty(), "{policy:?}");
        let names: Vec<String> = policy.grantees().iter().map(ToString::to_string).collect();
        assert_eq!(
            names,
            ["group:finance"],
            "kept as it was, for the release that reads it, and for a person"
        );
        assert_eq!(policy.unread_named(" group:finance "), Some(Grantee::Unread("group:finance".to_owned())));
        for other in ["group:Finance", "group:finance,org:acme", "group", "team-members", ""] {
            assert_eq!(policy.unread_named(other), None, "{other}: only in the words it is kept in");
        }
    }

    #[test]
    fn allows_and_denies_saying_whether_anything_changed() {
        let mut policy = AccessPolicy::default();
        assert!(!policy.allow(&Grantee::TeamMembers), "team members are in by default");
        assert!(policy.allow(&Grantee::Org("acme".to_owned())));
        assert!(!policy.allow(&Grantee::Org("acme".to_owned())));
        assert!(policy.deny(&Grantee::TeamMembers));
        let names: Vec<String> = policy.grantees().iter().map(ToString::to_string).collect();
        assert_eq!(names, ["org:acme"]);
    }
}

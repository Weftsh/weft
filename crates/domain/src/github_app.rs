//! Weft's GitHub App as the domain sees it (decision 0045): an installation on one GitHub account, the team it
//! belongs to, and who may link it to their team. Linking decides which team's builds get tokens for that
//! account's repositories and whose projects its pushes deploy, so only someone who could administer the
//! account on GitHub may do it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::github::GitHubUser;
use crate::ids::TeamId;
use crate::project::RepoRef;
use crate::time::Timestamp;

/// Whether an installation is on a person's own account or an organisation's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    User,
    Organization,
}

/// The GitHub account an installation is on, as GitHub says: its login, lowercase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallationAccount {
    pub login: String,
    pub kind: AccountKind,
}

/// An installation of the App, linked to the team that may use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    /// GitHub's number for the installation.
    pub id: u64,
    /// The account it is on, lowercase: a repository `<account>/<name>` is cloned through it.
    pub account: String,
    pub kind: AccountKind,
    pub team: TeamId,
}

impl Installation {
    /// Whether a repository is the account's, so its builds may ask this installation for a token. GitHub still
    /// decides whether the installation covers it (the account may have installed the App on some repositories).
    pub fn owns(&self, repo: &RepoRef) -> bool {
        repo.owner().eq_ignore_ascii_case(&self.account)
    }
}

/// A token GitHub gave for one repository, until `expires_at`: one that reads its contents, what a server clones a
/// private repository with, or one that writes its pull requests, what the control plane comments with (decision
/// 0092). It is never printed: `Debug` hides it, and only `reveal` hands it on. A server gets it with its job, as
/// `{"token", "expires_at"}`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoToken {
    #[serde(rename = "token")]
    secret: String,
    pub expires_at: Timestamp,
}

impl RepoToken {
    pub fn new(secret: impl Into<String>, expires_at: Timestamp) -> Self {
        Self { secret: secret.into(), expires_at }
    }

    pub fn reveal(&self) -> &str {
        &self.secret
    }
}

impl fmt::Debug for RepoToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RepoToken").field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// Why someone may not link an installation to their team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkRefused {
    /// It is on another person's account.
    NotTheirs { account: String },
    /// It is on an organisation they are not an admin of.
    NotAnAdmin { account: String },
    /// Another team linked it first.
    TakenByAnotherTeam { account: String },
}

impl fmt::Display for LinkRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotTheirs { account } => {
                write!(f, "The App is installed on {account}'s own account: only {account} can connect it.")
            }
            Self::NotAnAdmin { account } => write!(
                f,
                "Only an admin of {account} can connect its installation of the App: ask one to connect it from \
                 your team's dashboard."
            ),
            Self::TakenByAnotherTeam { account } => write!(
                f,
                "The App's installation on {account} is already connected to another team. An installation \
                 belongs to one team: an admin of {account} can uninstall the App on GitHub and install it again."
            ),
        }
    }
}

/// Whether `user`, as GitHub said when they signed in just now, may link an installation on `account`: it is
/// their own account, or an organisation they are an admin of. Being a member is not enough, since the
/// installation may cover repositories they cannot read.
pub fn may_link(user: &GitHubUser, account: &InstallationAccount) -> Result<(), LinkRefused> {
    let login = account.login.to_ascii_lowercase();
    match account.kind {
        AccountKind::User if login == user.login.as_str() => Ok(()),
        AccountKind::User => Err(LinkRefused::NotTheirs { account: login }),
        AccountKind::Organization if user.admin_of.contains(&login) => Ok(()),
        AccountKind::Organization => Err(LinkRefused::NotAnAdmin { account: login }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::github::GitHubLogin;

    fn person(login: &str, orgs: &[&str], admin_of: &[&str]) -> GitHubUser {
        let set = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<BTreeSet<_>>();
        GitHubUser {
            id: 1,
            login: GitHubLogin::parse(login).unwrap(),
            name: None,
            orgs: set(orgs),
            teams: BTreeSet::new(),
            admin_of: set(admin_of),
            created_at: None,
        }
    }

    fn on(login: &str, kind: AccountKind) -> InstallationAccount {
        InstallationAccount { login: login.to_owned(), kind }
    }

    #[test]
    fn an_admin_of_the_organisation_may_link_its_installation() {
        let octocat = person("octocat", &["acme"], &["acme"]);
        assert_eq!(may_link(&octocat, &on("Acme", AccountKind::Organization)), Ok(()));
    }

    #[test]
    fn a_member_who_is_not_an_admin_may_not() {
        let hubot = person("hubot", &["acme"], &[]);
        assert_eq!(
            may_link(&hubot, &on("acme", AccountKind::Organization)),
            Err(LinkRefused::NotAnAdmin { account: "acme".to_owned() })
        );
    }

    #[test]
    fn only_the_person_may_link_an_installation_on_their_own_account() {
        let octocat = person("octocat", &[], &[]);
        assert_eq!(may_link(&octocat, &on("OctoCat", AccountKind::User)), Ok(()));
        assert_eq!(
            may_link(&octocat, &on("hubot", AccountKind::User)),
            Err(LinkRefused::NotTheirs { account: "hubot".to_owned() })
        );
    }

    #[test]
    fn an_organisation_named_like_the_person_is_not_theirs() {
        // An admin set that names the person's own login proves nothing about an organisation of that name.
        let octocat = person("octocat", &[], &[]);
        assert!(may_link(&octocat, &on("octocat", AccountKind::Organization)).is_err());
    }

    #[test]
    fn an_installation_owns_its_accounts_repositories_only() {
        let installation = Installation {
            id: 7,
            account: "acme".to_owned(),
            kind: AccountKind::Organization,
            team: TeamId::first(),
        };
        assert!(installation.owns(&RepoRef::parse("Acme/shop").unwrap()));
        assert!(!installation.owns(&RepoRef::parse("acme-labs/shop").unwrap()));
    }

    #[test]
    fn a_repository_token_never_prints() {
        let token = RepoToken::new("ghs_secret", Timestamp::from_millis(1));
        assert!(!format!("{token:?}").contains("ghs_secret"));
        assert_eq!(token.reveal(), "ghs_secret");
    }

    #[test]
    fn a_refusal_says_what_to_do() {
        let taken = LinkRefused::TakenByAnotherTeam { account: "acme".to_owned() };
        assert!(taken.to_string().contains("already connected to another team"));
        let not_admin = LinkRefused::NotAnAdmin { account: "acme".to_owned() };
        assert!(not_admin.to_string().starts_with("Only an admin of acme can connect its installation"));
    }
}

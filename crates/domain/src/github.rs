//! People as GitHub knows them: the identity a sign-in proves (decision 0013).

use std::collections::BTreeSet;
use std::fmt;

use crate::access::GitHubIdentity;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a GitHub login: letters, digits and single hyphens, up to 39 of them")]
pub struct LoginError(String);

/// A GitHub login, lowercase: GitHub compares them without case.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GitHubLogin(String);

impl GitHubLogin {
    pub fn parse(text: &str) -> Result<Self, LoginError> {
        let login = text.trim().trim_start_matches('@');
        let fine = (1..=39).contains(&login.len())
            && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !login.starts_with('-')
            && !login.ends_with('-')
            && !login.contains("--");
        if fine { Ok(Self(login.to_ascii_lowercase())) } else { Err(LoginError(text.trim().to_owned())) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GitHubLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Who signed in, as GitHub said at that moment: organisations (`acme`) and teams (`acme/design`) lowercase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubUser {
    /// GitHub's own number for the account, which stays when the login changes.
    pub id: u64,
    pub login: GitHubLogin,
    pub name: Option<String>,
    pub orgs: BTreeSet<String>,
    pub teams: BTreeSet<String>,
    /// The organisations they are an admin of, which decides whether they may link Weft's GitHub App installed
    /// on one (decision 0045). Only the sign-in in hand says it: a session does not keep it.
    pub admin_of: BTreeSet<String>,
    /// When GitHub says the account was made, which decides whether it is old enough for a team of its own on a
    /// hosted control plane (decision 0088); `None` where GitHub did not say.
    pub created_at: Option<crate::Timestamp>,
}

impl GitHubUser {
    /// The identity a preview's access policy decides on.
    pub fn identity(&self, team_member: bool) -> GitHubIdentity {
        GitHubIdentity {
            login: self.login.to_string(),
            orgs: self.orgs.clone(),
            teams: self.teams.clone(),
            team_member,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_login_as_github_compares_it() {
        assert_eq!(GitHubLogin::parse("@Octo-Cat").unwrap().as_str(), "octo-cat");
        for bad in ["", "-octo", "octo-", "oc--to", "octo cat", "octo_cat", &"a".repeat(40)] {
            assert!(GitHubLogin::parse(bad).is_err(), "{bad}");
        }
    }
}

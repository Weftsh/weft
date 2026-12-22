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

/// A GitHub account: GitHub's own number for it, which never changes hands, and the login it goes by, which may:
/// GitHub gives a login that was given up to whoever asks for it next. Who someone signed in is, on a team or to a
/// preview, is asked with both, never with a login alone (decision 0219).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubAccount {
    id: u64,
    login: GitHubLogin,
}

impl GitHubAccount {
    /// The account GitHub said is `id`, going by `login`, as someone signed in.
    pub const fn new(id: u64, login: GitHubLogin) -> Self {
        Self { id, login }
    }

    pub const fn id(&self) -> u64 {
        self.id
    }

    pub const fn login(&self) -> &GitHubLogin {
        &self.login
    }

    /// Whether this is the account kept under `login`, whose id is `id` where it is known: by id then, whatever
    /// login it goes by now; by login only while nobody has come under it yet.
    pub fn is(&self, id: Option<u64>, login: &GitHubLogin) -> bool {
        id.map_or(self.login == *login, |id| self.id == id)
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
    pub fn account(&self) -> GitHubAccount {
        GitHubAccount::new(self.id, self.login.clone())
    }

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
    fn an_account_is_the_one_kept_by_its_id_and_by_its_login_only_until_the_id_is_known() {
        let login = |text: &str| GitHubLogin::parse(text).unwrap();
        let alice = GitHubAccount::new(7, login("alice"));
        assert!(alice.is(Some(7), &login("alice")));
        assert!(alice.is(Some(7), &login("alice-before")), "whatever she went by when it was kept");
        assert!(!alice.is(Some(9), &login("alice")), "somebody else's, though the login is the same");
        assert!(alice.is(None, &login("alice")), "nobody has signed in under it yet");
        assert!(!alice.is(None, &login("bob")));
    }

    #[test]
    fn reads_a_login_as_github_compares_it() {
        assert_eq!(GitHubLogin::parse("@Octo-Cat").unwrap().as_str(), "octo-cat");
        for bad in ["", "-octo", "octo-", "oc--to", "octo cat", "octo_cat", &"a".repeat(40)] {
            assert!(GitHubLogin::parse(bad).is_err(), "{bad}");
        }
    }
}

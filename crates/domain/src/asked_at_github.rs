//! What a signed-in person asked for that GitHub confirms first (decision 0013): a browser's session says who somebody
//! was when it was made, and only GitHub says who sits there now. The control plane seals the request whole, and the
//! browser keeps it while it is at GitHub. What it is worth when it comes back is `specs/tla/AskedAtGitHub.tla`.

use serde::{Deserialize, Serialize};

use crate::oauth::ClientAsked;
use crate::{GitHubAccount, TeamId, Timestamp};

/// How long GitHub may keep the browser before the person has to ask again.
pub const ASKED_SECONDS: u64 = 600;

/// One request, by one person, for one team. All of it is sealed, so what is granted is what was asked.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedAtGitHub {
    pub what: AskedFor,
    /// GitHub's own number for who asked, which stays theirs when the login changes hands.
    pub github_id: u64,
    pub login: String,
    pub team: String,
    /// GitHub gives who it named for this alone (PKCE), so its answer to another request is no answer to this one.
    pub verifier: String,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
    pub nonce: String,
}

/// What may be asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedFor {
    /// `weft login`: a code for the command that waits.
    Cli(CliAsked),
    /// An MCP client let do everything its person can (decision 0161): a code for that client.
    Client(ClientAsked),
    /// Somebody added to the team from the dashboard (decision 0042).
    Member(MemberAsked),
}

/// Whom to add to the team, as a login that can exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberAsked {
    pub login: String,
}

/// The `weft login` that waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliAsked {
    /// Where it listens, on the person's own computer.
    pub port: u16,
    /// Its own, which it knows its answer by.
    pub state: String,
    /// Absent from a CLI before December 2026, which takes the token itself.
    pub challenge: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AskedRefused {
    #[error("it took longer than ten minutes")]
    RanOut,
    #[error("{asked} asked, and GitHub says that you are {named}")]
    SomebodyElse { asked: String, named: String },
}

impl std::fmt::Debug for AskedAtGitHub {
    /// Never the verifier.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AskedAtGitHub")
            .field("what", &self.what)
            .field("login", &self.login)
            .field("team", &self.team)
            .field("nonce", &self.nonce)
            .finish_non_exhaustive()
    }
}

impl AskedAtGitHub {
    #[must_use]
    pub fn new(
        what: AskedFor,
        (account, team): (&GitHubAccount, &TeamId),
        now: Timestamp,
        verifier: String,
        nonce: String,
    ) -> Self {
        Self {
            what,
            github_id: account.id(),
            login: account.login().to_string(),
            team: team.to_string(),
            verifier,
            expires_at: now.as_millis().saturating_add(ASKED_SECONDS * 1000),
            nonce,
        }
    }

    /// Whether it still stands at `now`.
    pub fn in_time(&self, now: Timestamp) -> Result<(), AskedRefused> {
        if now.as_millis() < self.expires_at { Ok(()) } else { Err(AskedRefused::RanOut) }
    }

    /// Whether whom GitHub named is who asked: by GitHub's number, whatever either login is by now.
    pub fn confirmed_by(&self, named: &GitHubAccount) -> Result<(), AskedRefused> {
        if named.id() == self.github_id {
            return Ok(());
        }
        Err(AskedRefused::SomebodyElse { asked: self.login.clone(), named: named.login().to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GitHubLogin;

    fn account(id: u64, login: &str) -> GitHubAccount {
        GitHubAccount::new(id, GitHubLogin::parse(login).unwrap())
    }

    fn asked() -> AskedAtGitHub {
        let cli = CliAsked { port: 50_123, state: "the-clis-state".to_owned(), challenge: None };
        let by = (&account(7, "octocat"), &TeamId::first());
        let at = Timestamp::from_millis(5_000);
        AskedAtGitHub::new(AskedFor::Cli(cli), by, at, "the-verifier".to_owned(), "asked_1".to_owned())
    }

    #[test]
    fn stands_for_ten_minutes_from_when_it_was_asked() {
        let later = |millis: u64| Timestamp::from_millis(5_000 + millis);
        assert_eq!(asked().in_time(later(0)), Ok(()));
        assert_eq!(asked().in_time(later(599_999)), Ok(()));
        assert_eq!(asked().in_time(later(600_000)), Err(AskedRefused::RanOut));
    }

    #[test]
    fn is_confirmed_by_the_account_that_asked_and_not_by_its_login() {
        assert_eq!(asked().confirmed_by(&account(7, "octocat")), Ok(()));
        assert_eq!(asked().confirmed_by(&account(7, "octo-renamed")), Ok(()));
        for (id, login) in [(9, "monalisa"), (9, "octocat")] {
            let refused = asked().confirmed_by(&account(id, login)).unwrap_err();
            let told = format!("octocat asked, and GitHub says that you are {login}");
            assert_eq!(refused.to_string(), told);
        }
    }

    #[test]
    fn comes_back_as_it_was_sealed_and_never_prints_its_verifier() {
        let text = serde_json::to_string(&asked()).unwrap();
        assert_eq!(serde_json::from_str::<AskedAtGitHub>(&text).unwrap(), asked());
        assert!(!format!("{:?}", asked()).contains("the-verifier"));
    }
}

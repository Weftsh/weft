//! The code the browser takes back to `weft login` (decision 0013). The address that carries it stays in the browser's
//! history, so it is worth nothing by itself: it works once, for a minute, and only for the command that made the
//! verifier its challenge came from (PKCE, RFC 7636).

use serde::{Deserialize, Serialize};

use crate::oauth::CODE_SECONDS;
use crate::{GitHubAccount, TeamId, Timestamp};

/// What a code was given for: the control plane seals it whole, so the browser carries it and cannot read or change it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliCode {
    /// The S256 challenge the CLI sent as it opened the browser.
    pub challenge: String,
    /// GitHub's own number for who signed in, which stays theirs when the login changes hands.
    pub github_id: u64,
    pub login: String,
    pub team: String,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
    pub nonce: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CliCodeRefused {
    #[error("the browser's answer ran out: run `weft login` again")]
    RanOut,
    #[error("the browser's answer was for another `weft login`: run `weft login` again")]
    AnotherLogin,
}

impl CliCode {
    #[must_use]
    pub fn new(
        challenge: String,
        account: &GitHubAccount,
        team: &TeamId,
        now: Timestamp,
        nonce: String,
    ) -> Self {
        Self {
            challenge,
            github_id: account.id(),
            login: account.login().to_string(),
            team: team.to_string(),
            expires_at: now.as_millis().saturating_add(CODE_SECONDS * 1000),
            nonce,
        }
    }

    /// Whether the command that sent a verifier, whose S256 challenge is `challenge`, may have the token at `now`.
    pub fn exchange(&self, challenge: &str, now: Timestamp) -> Result<(), CliCodeRefused> {
        if now.as_millis() >= self.expires_at {
            return Err(CliCodeRefused::RanOut);
        }
        if challenge != self.challenge {
            return Err(CliCodeRefused::AnotherLogin);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GitHubLogin;

    #[test]
    fn a_code_is_worth_a_token_for_a_minute_to_the_login_that_asked_for_it() {
        let octocat = GitHubAccount::new(7, GitHubLogin::parse("octocat").unwrap());
        let (at, team) = (Timestamp::from_millis(5_000), TeamId::first());
        let code = CliCode::new("the-challenge".to_owned(), &octocat, &team, at, "code_1".to_owned());
        assert_eq!((code.login.as_str(), code.github_id, code.team.as_str()), ("octocat", 7, team.as_str()));
        let later = |millis: u64| Timestamp::from_millis(5_000 + millis);
        assert_eq!(code.exchange("the-challenge", at), Ok(()));
        assert_eq!(code.exchange("the-challenge", later(59_999)), Ok(()));
        assert_eq!(code.exchange("the-challenge", later(60_000)), Err(CliCodeRefused::RanOut));
        assert_eq!(code.exchange("another", at), Err(CliCodeRefused::AnotherLogin));
        assert_eq!(code.exchange("", at), Err(CliCodeRefused::AnotherLogin));
    }
}

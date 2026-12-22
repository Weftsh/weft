//! The code an MCP client exchanges for its token (decision 0161): everything it was issued for, sealed into the code.

use serde::{Deserialize, Serialize};

use super::{Authorization, CODE_SECONDS};
use crate::github::GitHubAccount;
use crate::time::Timestamp;

/// What a code was issued for, sealed into the code itself; `nonce` makes it the code it is, used once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuedCode {
    pub client: String,
    pub redirect: String,
    pub challenge: String,
    /// The person who allowed the client, as `GitHubAccount`: a code never outlives a change of who has the login.
    pub login: String,
    pub github_id: u64,
    pub team: String,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
    pub nonce: String,
}

impl IssuedCode {
    #[must_use]
    pub fn new(
        authorization: &Authorization,
        person: &GitHubAccount,
        team: &str,
        now: Timestamp,
        nonce: String,
    ) -> Self {
        Self {
            client: authorization.client.id(),
            redirect: authorization.redirect.as_str().to_owned(),
            challenge: authorization.challenge.clone(),
            login: person.login().to_string(),
            github_id: person.id(),
            team: team.to_owned(),
            expires_at: now.as_millis().saturating_add(CODE_SECONDS * 1000),
            nonce,
        }
    }
}

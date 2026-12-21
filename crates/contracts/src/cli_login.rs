//! `weft login`'s last step on the wire (decision 0013): the code the browser brought back, for the person's token. It is
//! asked with no token, by the one command that made the verifier, so it is no operation: an MCP tool or a command of its
//! own would have nothing to send.

use std::fmt;

use serde::{Deserialize, Serialize};

pub const CLI_TOKEN_PATH: &str = "/v1/auth/cli/token";

/// What the CLI sends: the code, and the verifier whose S256 challenge it opened the browser with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CliCodeUse {
    pub code: String,
    pub verifier: String,
}

/// Neither: the two together are worth a token for a minute.
impl fmt::Debug for CliCodeUse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CliCodeUse").finish_non_exhaustive()
    }
}

/// What it is answered, once: the token, whose it is, and when it stops.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliSignedIn {
    pub login: String,
    pub token: String,
    /// Milliseconds since the Unix epoch.
    pub expires_at: u64,
    /// For how many days, by the control plane's clock rather than the laptop's (decision 0066).
    pub days: u64,
}

/// Everything but the token.
impl fmt::Debug for CliSignedIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CliSignedIn")
            .field("login", &self.login)
            .field("expires_at", &self.expires_at)
            .field("days", &self.days)
            .finish_non_exhaustive()
    }
}

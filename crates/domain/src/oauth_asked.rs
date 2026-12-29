//! An authorization while GitHub confirms who allows it (decisions 0013 and 0161): what the page showed and what the
//! person chose there, sealed whole, and checked again as it was at first when their browser is back.

use serde::{Deserialize, Serialize};

use super::code::Granted;
use super::{Authorization, AuthorizationAsk, authorize};
use crate::client_access::ClientAccess;

/// What an MCP client asked for and a person allowed it, by the names OAuth has for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientAsked {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    state: Option<String>,
    resource: String,
    access: Granted,
}

impl ClientAsked {
    /// `authorization`, for `resource`, by a person who let the client do what `access` says.
    #[must_use]
    pub fn new(authorization: &Authorization, resource: String, access: &ClientAccess) -> Self {
        Self {
            client_id: authorization.client.id(),
            redirect_uri: authorization.redirect.as_str().to_owned(),
            code_challenge: authorization.challenge.clone(),
            state: authorization.state.clone(),
            resource,
            access: Granted::from(access),
        }
    }

    /// The authorization and what the person let the client do, if `resources` are still what this control plane, `issuer`,
    /// serves, the client's code may still go where it asked, and a client there may be let do that.
    #[must_use]
    pub fn again(&self, resources: &[&str], issuer: &str) -> Option<(Authorization, ClientAccess)> {
        let ask = AuthorizationAsk {
            response_type: Some("code"),
            client_id: Some(&self.client_id),
            redirect_uri: Some(&self.redirect_uri),
            code_challenge: Some(&self.code_challenge),
            code_challenge_method: Some("S256"),
            state: self.state.as_deref(),
            resource: Some(&self.resource),
            scope: None,
        };
        let authorization = authorize(&ask, resources, issuer).ok()?;
        let access = self.access.access().filter(|access| authorization.redirect.takes(access))?;
        Some((authorization, access))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_access::Readable;
    use crate::oauth::McpClient;

    const HERE: &str = "https://cp.example/v1/mcp";
    const ISSUER: &str = "https://cp.example";

    fn authorization() -> Authorization {
        let client = McpClient::register(Some("Claude Code"), &["http://127.0.0.1/callback"]).unwrap();
        let redirect = client.redirect("http://127.0.0.1:50123/callback").unwrap();
        let challenge = "c".repeat(43);
        let (state, issuer) = (Some("s".to_owned()), ISSUER.to_owned());
        Authorization { client, redirect, challenge, state, asks_to_read: false, issuer }
    }

    #[test]
    fn comes_back_as_it_was_allowed() {
        for access in [ClientAccess::Full, ClientAccess::Read(Readable::Every)] {
            let asked = ClientAsked::new(&authorization(), HERE.to_owned(), &access);
            let sealed = serde_json::to_string(&asked).unwrap();
            let back: ClientAsked = serde_json::from_str(&sealed).unwrap();
            assert_eq!(back.again(&[HERE], ISSUER), Some((authorization(), access)));
        }
    }

    #[test]
    fn is_nothing_once_it_would_not_be_let_past_the_page() {
        let asked = ClientAsked::new(&authorization(), HERE.to_owned(), &ClientAccess::Full);
        assert_eq!(asked.again(&["https://another.example/v1/mcp"], ISSUER), None);
        let elsewhere = "http://127.0.0.1:50123/elsewhere".to_owned();
        assert_eq!(ClientAsked { redirect_uri: elsewhere, ..asked }.again(&[HERE], ISSUER), None);
    }
}

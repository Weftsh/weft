//! Signing in with GitHub through an OAuth app (decision 0013): GitHub's web flow, then its REST API for who
//! signed in, their organisations, the ones they are an admin of, and their teams (`read:org`). Calls run on
//! tokio's blocking pool, since `ureq` blocks. Organisations and teams are read whole, however many (`pages.rs`).

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use weft_domain::{GitHubLogin, GitHubUser, Timestamp};
use weft_ports::{GitHubError, GitHubSignIn, MOST_ANSWER, SentFor, read_at_most};
use weft_reach::Trust;

/// What one call to GitHub may take before it is given up on.
const CALL_LIMIT: Duration = Duration::from_secs(15);

/// What each client here calls GitHub with, each call on a connection of its own (#2234): whose word it takes for GitHub's
/// certificate is `trust`'s to say (decision 2228).
fn calling(trust: &Trust) -> ureq::Agent {
    calling_within(trust, CALL_LIMIT)
}

/// The same, with each call given up on after `limit`.
fn calling_within(trust: &Trust, limit: Duration) -> ureq::Agent {
    trust.agent(|config| {
        config
            .http_status_as_error(false)
            .timeout_global(Some(limit))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            .user_agent("weft-control-plane")
    })
}

/// An OAuth app on GitHub, or on a GitHub Enterprise server.
#[derive(Clone)]
pub struct GitHubOAuth {
    client_id: String,
    client_secret: String,
    /// `https://github.com`
    web: String,
    /// `https://api.github.com`
    api: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for GitHubOAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubOAuth")
            .field("client_id", &self.client_id)
            .field("web", &self.web)
            .finish_non_exhaustive()
    }
}

impl GitHubOAuth {
    /// The app on github.com.
    pub fn new(client_id: &str, client_secret: &str, trust: &Trust) -> Self {
        Self::at(client_id, client_secret, "https://github.com", "https://api.github.com", trust)
    }

    /// The app on another GitHub: Enterprise, or a stand-in in tests.
    pub fn at(client_id: &str, client_secret: &str, web: &str, api: &str, trust: &Trust) -> Self {
        Self {
            client_id: client_id.to_owned(),
            client_secret: client_secret.to_owned(),
            web: web.trim_end_matches('/').to_owned(),
            api: api.trim_end_matches('/').to_owned(),
            http: calling(trust),
        }
    }

    fn identify_blocking(
        &self,
        code: &str,
        redirect_uri: &str,
        verifier: Option<&str>,
    ) -> Result<GitHubUser, GitHubError> {
        let token = self.exchange(code, redirect_uri, verifier)?;
        let user: User = self.get(&token, "/user")?;
        let orgs: Vec<Org> = self.list(&token, "/user/orgs")?;
        let teams: Vec<Team> = self.list(&token, "/user/teams")?;
        // Only linking the App needs the admin role (decision 0045): a GitHub that will not say leaves it empty
        // rather than refuse the sign-in.
        let memberships: Vec<Membership> =
            self.list(&token, "/user/memberships/orgs?state=active").unwrap_or_default();
        let login = GitHubLogin::parse(&user.login)
            .map_err(|e| GitHubError::Unavailable(format!("GitHub sent an odd login: {e}")))?;
        Ok(GitHubUser {
            id: user.id,
            login,
            name: user.name.filter(|n| !n.is_empty()),
            orgs: orgs.into_iter().map(|o| o.login.to_ascii_lowercase()).collect::<BTreeSet<_>>(),
            admin_of: memberships
                .into_iter()
                .filter(|m| m.role == "admin")
                .map(|m| m.organization.login.to_ascii_lowercase())
                .collect::<BTreeSet<_>>(),
            teams: teams
                .into_iter()
                .map(|t| format!("{}/{}", t.organization.login, t.slug).to_ascii_lowercase())
                .collect::<BTreeSet<_>>(),
            created_at: user.created_at.as_deref().and_then(made_at),
        })
    }

    /// The code for an access token: GitHub answers 200 with an `error` field when it refuses.
    fn exchange(
        &self,
        code: &str,
        redirect_uri: &str,
        verifier: Option<&str>,
    ) -> Result<String, GitHubError> {
        let mut form = vec![
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
            ("code", code),
            ("redirect_uri", redirect_uri),
        ];
        form.extend(verifier.map(|verifier| ("code_verifier", verifier)));
        let mut response = self
            .http
            .post(format!("{}/login/oauth/access_token", self.web))
            .header("accept", "application/json")
            .send_form(form)
            .map_err(|e| GitHubError::Unavailable(e.to_string()))?;
        let answer: TokenAnswer = json(response.body_mut()).map_err(GitHubError::Unavailable)?;
        match (answer.access_token, answer.error) {
            (Some(token), None) => Ok(token),
            (_, error) => Err(GitHubError::Refused(error.unwrap_or_else(|| "no access token".to_owned()))),
        }
    }

    fn list<T: DeserializeOwned>(&self, token: &str, path: &str) -> Result<Vec<T>, GitHubError> {
        pages::every_page(path, |page| self.get(token, page), GitHubError::Unavailable)
    }

    fn get<T: DeserializeOwned>(&self, token: &str, path: &str) -> Result<T, GitHubError> {
        let mut response = self
            .http
            .get(format!("{}{path}", self.api))
            .header("accept", "application/vnd.github+json")
            .header("authorization", format!("Bearer {token}"))
            .header("x-github-api-version", "2022-11-28")
            .call()
            .map_err(|e| GitHubError::Unavailable(e.to_string()))?;
        match response.status().as_u16() {
            200 => json(response.body_mut()).map_err(GitHubError::Unavailable),
            401 | 403 => {
                Err(GitHubError::Refused(format!("GitHub answered {} to {path}", response.status())))
            }
            status => Err(GitHubError::Unavailable(format!("GitHub answered {status} to {path}"))),
        }
    }
}

/// GitHub's answer read as JSON, up to the most an answer may be, or why it could not be.
fn json<T: DeserializeOwned>(body: &mut ureq::Body) -> Result<T, String> {
    let read = read_at_most(body.as_reader(), MOST_ANSWER).map_err(|e| e.to_string())?;
    serde_json::from_slice(&read).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct User {
    id: u64,
    login: String,
    name: Option<String>,
    /// When the account was made, as GitHub writes it: `2011-01-25T18:44:36Z`.
    created_at: Option<String>,
}

/// GitHub's `created_at`, read as a moment; `None` when it is not one, which leaves the account's age unknown.
fn made_at(text: &str) -> Option<Timestamp> {
    rfc3339::millis_of(text).map(Timestamp::from_millis)
}

#[derive(Deserialize)]
struct Org {
    login: String,
}

#[derive(Deserialize)]
struct Membership {
    role: String,
    organization: Org,
}

#[derive(Deserialize)]
struct Team {
    slug: String,
    organization: Org,
}

/// Percent-encodes everything but unreserved characters, for a query string.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl GitHubSignIn for GitHubOAuth {
    fn authorize_url(&self, state: &str, redirect_uri: &str, sent_for: SentFor<'_>) -> String {
        let confirming = match sent_for {
            SentFor::SigningIn => String::new(),
            SentFor::Confirming { challenge } => format!(
                "&prompt=select_account&code_challenge={}&code_challenge_method=S256",
                encode(challenge)
            ),
        };
        format!(
            "{}/login/oauth/authorize?client_id={}&scope={}&state={}&redirect_uri={}{confirming}",
            self.web,
            encode(&self.client_id),
            encode("read:org"),
            encode(state),
            encode(redirect_uri)
        )
    }

    async fn identify(
        &self,
        code: &str,
        redirect_uri: &str,
        verifier: Option<&str>,
    ) -> Result<GitHubUser, GitHubError> {
        let (github, code, redirect_uri) = (self.clone(), code.to_owned(), redirect_uri.to_owned());
        let verifier = verifier.map(str::to_owned);
        tokio::task::spawn_blocking(move || {
            github.identify_blocking(&code, &redirect_uri, verifier.as_deref())
        })
        .await
        .map_err(|e| GitHubError::Unavailable(e.to_string()))?
    }
}

mod app;
mod pages;
mod pull_requests;
mod repo_changes;
mod rfc3339;

pub use app::{AppKeyError, GitHubAppClient};
pub use pull_requests::GitHubPullRequests;
pub use repo_changes::GitHubRepoChanges;

#[cfg(test)]
mod closing_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trust_tests;

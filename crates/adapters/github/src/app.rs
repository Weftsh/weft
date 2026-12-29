//! Weft's GitHub App over GitHub's REST API (decision 0045). The App proves itself with a JWT it signs with its
//! private key (RS256, through ring), good for nine minutes; with it, it reads an installation and asks for
//! installation tokens: one that lists what an installation covers, one that reads a single repository's
//! contents, and one that writes a single repository's pull requests. With it, it also reads the App's own
//! settings: the events it is subscribed to. Tokens are asked for when needed and never
//! kept. Calls run on tokio's blocking pool, since `ureq`
//! blocks.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde::Deserialize;
use serde_json::{Value, json};
use weft_domain::{AccountKind, InstallationAccount, RepoRef, RepoToken, Timestamp};
use weft_ports::{GitHubApp, GitHubError, InstalledRepo, MOST_ANSWER, text_at_most};

use crate::rfc3339::millis_of;

const CALL_LIMIT: Duration = Duration::from_secs(15);
/// GitHub refuses a JWT that lasts more than ten minutes; its clock may be a minute behind ours.
const JWT_BACKDATE: u64 = 60;
const JWT_LASTS: u64 = 540;
/// Pages of 100 repositories read before the list is cut short.
const MOST_PAGES: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the GitHub App's private key cannot be used: {0}")]
pub struct AppKeyError(String);

/// The App its operator registered on GitHub: its id, its address name (`slug`) and its private key.
#[derive(Clone)]
pub struct GitHubAppClient {
    app_id: String,
    slug: String,
    key: Arc<RsaKeyPair>,
    web: String,
    api: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for GitHubAppClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubAppClient")
            .field("app_id", &self.app_id)
            .field("slug", &self.slug)
            .finish_non_exhaustive()
    }
}

/// The key in a PEM file as GitHub hands it out (`RSA PRIVATE KEY`, PKCS#1) or as OpenSSL writes it now
/// (`PRIVATE KEY`, PKCS#8).
fn key_of(pem: &str) -> Result<RsaKeyPair, AppKeyError> {
    let body: String = pem.lines().filter(|line| !line.starts_with("-----")).map(str::trim).collect();
    let der = STANDARD.decode(body).map_err(|e| AppKeyError(format!("it is not PEM: {e}")))?;
    let pkcs1 = pem.contains(concat!("BEGIN RSA ", "PRIVATE KEY"));
    let parsed = if pkcs1 { RsaKeyPair::from_der(&der) } else { RsaKeyPair::from_pkcs8(&der) };
    parsed.map_err(|e| AppKeyError(format!("it is not an RSA private key ({e})")))
}

impl GitHubAppClient {
    /// The App on github.com.
    pub fn new(app_id: &str, slug: &str, private_key_pem: &str) -> Result<Self, AppKeyError> {
        Self::at(app_id, slug, private_key_pem, "https://github.com", "https://api.github.com")
    }

    /// The App on another GitHub: Enterprise, or a stand-in in tests.
    pub fn at(
        app_id: &str,
        slug: &str,
        private_key_pem: &str,
        web: &str,
        api: &str,
    ) -> Result<Self, AppKeyError> {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: GitHub may close one kept for the next just as that call is
            // written on it (#2234).
            .max_idle_connections(0)
            .user_agent("weft-control-plane")
            .build()
            .into();
        Ok(Self {
            app_id: app_id.to_owned(),
            slug: slug.to_owned(),
            key: Arc::new(key_of(private_key_pem)?),
            web: web.trim_end_matches('/').to_owned(),
            api: api.trim_end_matches('/').to_owned(),
            http,
        })
    }

    /// The App's own JWT: who it is (`iss`), from a minute ago, for nine minutes.
    fn jwt(&self) -> Result<String, GitHubError> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = json!({ "iat": now - JWT_BACKDATE, "exp": now + JWT_LASTS, "iss": self.app_id });
        let signed = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
        let mut signature = vec![0; self.key.public().modulus_len()];
        self.key
            .sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), signed.as_bytes(), &mut signature)
            .map_err(|_| GitHubError::Unavailable("the App's JWT could not be signed".to_owned()))?;
        Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        bearer: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), GitHubError> {
        fn headed<B>(request: ureq::RequestBuilder<B>, bearer: &str) -> ureq::RequestBuilder<B> {
            request
                .header("accept", "application/vnd.github+json")
                .header("authorization", format!("Bearer {bearer}"))
                .header("x-github-api-version", "2022-11-28")
        }
        let url = format!("{}{path}", self.api);
        let sent = match (method, body) {
            ("POST", Some(body)) => headed(self.http.post(&url), bearer)
                .header("content-type", "application/json")
                .send(body.to_string()),
            ("DELETE", _) => headed(self.http.delete(&url), bearer).call(),
            _ => headed(self.http.get(&url), bearer).call(),
        };
        let mut response = sent.map_err(|e| GitHubError::Unavailable(e.to_string()))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| GitHubError::Unavailable(e.to_string()))?;
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }

    /// What GitHub's answer means, for a call made as the App about installation `id`.
    fn answered(id: u64, path: &str, status: u16, body: Value) -> Result<Value, GitHubError> {
        match status {
            404 => Err(GitHubError::Refused(format!("GitHub has no installation {id} of the App"))),
            _ => Self::meant(path, status, body),
        }
    }

    /// What GitHub's answer means, whatever the call was about.
    fn meant(path: &str, status: u16, body: Value) -> Result<Value, GitHubError> {
        match status {
            200 | 201 => Ok(body),
            401 => Err(GitHubError::Unavailable(format!(
                "GitHub refused the App's own key at {path}: check WEFT_GITHUB_APP_ID and WEFT_GITHUB_APP_KEY"
            ))),
            422 | 403 => Err(GitHubError::Refused(
                message(&body).unwrap_or_else(|| format!("GitHub answered {status}")),
            )),
            _ => Err(GitHubError::Unavailable(format!("GitHub answered {status} to {path}"))),
        }
    }

    fn installation_token(&self, id: u64, body: &Value) -> Result<Issued, GitHubError> {
        let path = format!("/app/installations/{id}/access_tokens");
        let (status, answer) = self.call("POST", &path, &self.jwt()?, Some(body))?;
        serde_json::from_value(Self::answered(id, &path, status, answer)?)
            .map_err(|e| GitHubError::Unavailable(format!("GitHub sent an odd token: {e}")))
    }

    fn account_blocking(&self, id: u64) -> Result<InstallationAccount, GitHubError> {
        let path = format!("/app/installations/{id}");
        let (status, body) = self.call("GET", &path, &self.jwt()?, None)?;
        let found: Found = serde_json::from_value(Self::answered(id, &path, status, body)?)
            .map_err(|e| GitHubError::Unavailable(format!("GitHub sent an odd installation: {e}")))?;
        let kind =
            if found.account.kind == "Organization" { AccountKind::Organization } else { AccountKind::User };
        Ok(InstallationAccount { login: found.account.login.to_ascii_lowercase(), kind })
    }

    fn events_blocking(&self) -> Result<BTreeSet<String>, GitHubError> {
        let path = "/app";
        let (status, body) = self.call("GET", path, &self.jwt()?, None)?;
        if status == 404 {
            return Err(GitHubError::Refused("GitHub has no such App: check WEFT_GITHUB_APP_ID".to_owned()));
        }
        let subscribed: Subscribed = serde_json::from_value(Self::meant(path, status, body)?)
            .map_err(|e| GitHubError::Unavailable(format!("GitHub sent no list of the App's events: {e}")))?;
        Ok(subscribed.events)
    }

    fn repositories_blocking(&self, id: u64) -> Result<Vec<InstalledRepo>, GitHubError> {
        let token = self.installation_token(id, &json!({ "permissions": { "metadata": "read" } }))?.token;
        let mut repos = Vec::new();
        for page in 1..=MOST_PAGES {
            let path = format!("/installation/repositories?per_page=100&page={page}");
            let (status, body) = self.call("GET", &path, &token, None)?;
            let listed: Listed = serde_json::from_value(Self::answered(id, &path, status, body)?)
                .map_err(|e| GitHubError::Unavailable(format!("GitHub sent an odd list: {e}")))?;
            let full = listed.repositories.len() == 100;
            repos.extend(listed.repositories.into_iter().filter_map(|r| {
                let repo = RepoRef::parse(&r.full_name).ok()?;
                Some(InstalledRepo { repo, private: r.private, default_branch: r.default_branch })
            }));
            if !full {
                break;
            }
        }
        let _ = self.call("DELETE", "/installation/token", &token, None);
        Ok(repos)
    }

    /// A token for `repo` alone, with `permissions` and nothing more.
    fn one_repo_token(&self, id: u64, repo: &RepoRef, permissions: &Value) -> Result<RepoToken, GitHubError> {
        let body = json!({ "repositories": [repo.name()], "permissions": permissions });
        let issued = self.installation_token(id, &body)?;
        // GitHub names repositories within the installation's account: a token asked for `globex/secret` from
        // acme's installation would read acme/secret. Only a token for exactly the repository asked for is kept.
        let exactly = issued.repositories.len() == 1
            && issued.repositories.iter().all(|r| r.full_name.eq_ignore_ascii_case(&repo.to_string()));
        if !exactly {
            let _ = self.call("DELETE", "/installation/token", &issued.token, None);
            return Err(GitHubError::Refused(format!("installation {id} does not cover {repo}")));
        }
        let expires = millis_of(&issued.expires_at).ok_or_else(|| {
            GitHubError::Unavailable(format!("GitHub sent an odd expiry: {}", issued.expires_at))
        })?;
        Ok(RepoToken::new(issued.token, Timestamp::from_millis(expires)))
    }

    fn repo_token_blocking(&self, id: u64, repo: &RepoRef) -> Result<RepoToken, GitHubError> {
        self.one_repo_token(id, repo, &json!({ "contents": "read" }))
    }

    /// Listing a repository's pull requests and commenting on them both take "Pull requests" (decision 0092).
    fn comment_token_blocking(&self, id: u64, repo: &RepoRef) -> Result<RepoToken, GitHubError> {
        self.one_repo_token(id, repo, &json!({ "pull_requests": "write" }))
    }

    fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Self) -> Result<T, GitHubError> + Send + 'static,
    ) -> impl std::future::Future<Output = Result<T, GitHubError>> + Send + 'static {
        let app = self.clone();
        async move {
            tokio::task::spawn_blocking(move || work(&app))
                .await
                .map_err(|e| GitHubError::Unavailable(e.to_string()))?
        }
    }
}

fn message(body: &Value) -> Option<String> {
    body.get("message").and_then(Value::as_str).map(str::to_owned)
}

#[derive(Deserialize)]
struct Issued {
    token: String,
    expires_at: String,
    #[serde(default)]
    repositories: Vec<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    default_branch: Option<String>,
}

#[derive(Deserialize)]
struct Listed {
    repositories: Vec<Repository>,
}

#[derive(Deserialize)]
struct Found {
    account: Account,
}

/// The App itself, as `GET /app` answers.
#[derive(Deserialize)]
struct Subscribed {
    events: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Account {
    login: String,
    #[serde(rename = "type")]
    kind: String,
}

impl GitHubApp for GitHubAppClient {
    fn install_url(&self) -> String {
        format!("{}/apps/{}/installations/new", self.web, crate::encode(&self.slug))
    }

    fn account(
        &self,
        installation: u64,
    ) -> impl std::future::Future<Output = Result<InstallationAccount, GitHubError>> + Send {
        self.blocking(move |app| app.account_blocking(installation))
    }

    fn repositories(
        &self,
        installation: u64,
    ) -> impl std::future::Future<Output = Result<Vec<InstalledRepo>, GitHubError>> + Send {
        self.blocking(move |app| app.repositories_blocking(installation))
    }

    fn repo_token(
        &self,
        installation: u64,
        repo: &RepoRef,
    ) -> impl std::future::Future<Output = Result<RepoToken, GitHubError>> + Send {
        let repo = repo.clone();
        self.blocking(move |app| app.repo_token_blocking(installation, &repo))
    }

    fn comment_token(
        &self,
        installation: u64,
        repo: &RepoRef,
    ) -> impl std::future::Future<Output = Result<RepoToken, GitHubError>> + Send {
        let repo = repo.clone();
        self.blocking(move |app| app.comment_token_blocking(installation, &repo))
    }

    fn events(&self) -> impl std::future::Future<Output = Result<BTreeSet<String>, GitHubError>> + Send {
        self.blocking(Self::events_blocking)
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;

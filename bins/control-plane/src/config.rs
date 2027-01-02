//! Settings, read from the environment once at start.

use std::net::SocketAddr;

pub use crate::abuse_settings::AbuseSettings;
pub use crate::cloud::CloudApis;
pub use crate::github_settings::{GitHubApp, WeftApp};
pub use crate::stripe_settings::StripeSettings;

#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub listen: SocketAddr,
    /// Production URLs: `https://<project>-<scope>.<platform_domain>` (`weft.cx` hosted; never `weft.sh`).
    pub platform_domain: String,
    /// Preview URLs are `https://<branch>--<project>-<scope>.<previews_domain>`; a domain of its own, on the
    /// Public Suffix List in production, so previews can never share cookies with anything else.
    pub previews_domain: String,
    /// The bearer token every API client must send.
    pub token: String,
    /// The token agents send (`WEFT_AGENT_TOKEN`); without one, the agent API refuses every call.
    pub agent_token: Option<String>,
    /// Where projects, deployments and jobs are kept (`WEFT_DATABASE_URL`, a `postgres://` URL); without one
    /// they are kept in memory and lost when the control plane stops.
    pub database_url: Option<String>,
    /// The key environment variables are sealed under (`WEFT_SECRET_KEY`, 64 hexadecimal characters).
    /// Required with a database, since values sealed under a lost key never open again; without one, a
    /// fresh key lives as long as the control plane's memory does.
    pub secret_key: Option<String>,
    /// The secret GitHub signs webhook deliveries with (`WEFT_GITHUB_WEBHOOK_SECRET`); without one, the
    /// webhook is off and pushes deploy nothing.
    pub github_webhook_secret: Option<String>,
    /// Where browsers reach this control plane (`WEFT_PUBLIC_URL`); `http://<listen>` when unset.
    pub public_url: String,
    /// Public MCP host (`WEFT_MCP_URL`); Host-aware OAuth beside `public_url` (decision 0213).
    pub mcp_url: Option<String>,
    /// The GitHub OAuth app people sign in with (`WEFT_GITHUB_CLIENT_ID` and `WEFT_GITHUB_CLIENT_SECRET`);
    /// without one, sign-in is off and only the operator's token works.
    pub github_app: Option<GitHubApp>,
    /// Weft's GitHub App, through which teams' private repositories are cloned (decision 0045): its id
    /// (`WEFT_GITHUB_APP_ID`), its name in its address (`WEFT_GITHUB_APP_SLUG`) and the path of its private
    /// key's PEM file (`WEFT_GITHUB_APP_KEY`); without them, every repository is cloned as anyone would.
    pub weft_app: Option<WeftApp>,
    /// Where servers download Weft's agent and router (`WEFT_RELEASES_URL`), and which release
    /// (`WEFT_RELEASE_VERSION`, this control plane's own by default) (decision 0016).
    pub releases_url: String,
    pub release_version: String,
    /// How long a preview may go without a request before its server freezes it, in seconds
    /// (`WEFT_FREEZE_PREVIEWS_AFTER`, in minutes: 15 by default, `never` to keep previews on) (decision 0017).
    pub freeze_previews_after: Option<u64>,
    /// Where product analytics go (`WEFT_POSTHOG_KEY`, and `WEFT_POSTHOG_HOST`, PostHog's US instance by
    /// default) (decision 0028): the hosted control plane's; without a key nothing is sent anywhere.
    pub posthog: Option<PostHogSettings>,
    /// Which environment this control plane is (`WEFT_ENVIRONMENT`), in the word product analytics tags
    /// every event with (issue 2573): `production` unless it says `preview` or `development`.
    pub environment: &'static str,
    /// A GitHub token that may comment on the team's pull requests (`WEFT_GITHUB_TOKEN`; "Pull requests:
    /// write"), so each gets its preview's link (decision 0032); without one, nothing is commented.
    pub github_token: Option<String>,
    /// Which GitHub: github.com unless `WEFT_GITHUB_URL` and `WEFT_GITHUB_API_URL` name another.
    pub github_urls: GitHubUrls,
    /// The dashboard's built files (`WEFT_DASHBOARD_DIR`, decision 0042), served at every path the API does
    /// not answer; without it, `/` says how to turn the dashboard on.
    pub dashboard_dir: Option<std::path::PathBuf>,
    /// Where each cloud provider's API is: its own, unless `WEFT_DIGITALOCEAN_API_URL`, `WEFT_HETZNER_API_URL`
    /// or `WEFT_VULTR_API_URL` names another (a proxy, or a stand-in for the browser tests and docs/e2e.md).
    pub cloud_apis: CloudApis,
    /// Where Vercel's API is for imports: its own, unless `WEFT_VERCEL_API_URL` names another (a stand-in for the
    /// browser tests and docs/e2e.md).
    pub vercel_api: Option<String>,
    /// Whether anyone who signs in with GitHub and is on no team gets a team of their own (`WEFT_OPEN_SIGN_UP=1`,
    /// the hosted control plane; decision 0041). Off, only people a member adds may act (self-host's default).
    pub open_sign_up: bool,
    /// Whether a team's bucket may be at a private address (`WEFT_STORAGE_PRIVATE_ENDPOINTS=1`: a self-hosted
    /// MinIO on the operator's own network). Off, the control plane checks only buckets on the public internet,
    /// so a bucket's endpoint can never point it at its own network (decision 0046).
    pub private_buckets: bool,
    /// Whether servers may be reached over SSH at private addresses (`WEFT_SSH_PRIVATE_ADDRESSES=1`: servers on the
    /// operator's own network). Off, a server is reached only at a public address, so an address a team gives
    /// can never point the control plane at its own network (decision 0111).
    pub private_ssh: bool,
    /// The operator's Stripe (`WEFT_STRIPE_SECRET_KEY`, `WEFT_STRIPE_WEBHOOK_SECRET`, `WEFT_STRIPE_PRICE`, and
    /// `WEFT_STRIPE_API`), decision 0087; without it nothing is ever charged, asked for or refused for billing.
    pub stripe: Option<StripeSettings>,
    /// A hosted control plane's abuse controls (decision 0088): how old a GitHub account must be for a team of its
    /// own, and how many projects and servers a team may add in a day; nothing, unless the operator says.
    pub abuse: AbuseSettings,
    /// The operator's Google Web Risk key (`WEFT_WEB_RISK_KEY`, and `WEFT_WEB_RISK_API`), decision 0089: each new
    /// production's address checked, and taken down when listed; nothing is checked without it.
    pub web_risk: Option<crate::web_risk_settings::WebRiskSettings>,
    /// Whether the operator's own servers are offered a wildcard certificate for previews, proved by DNS-01
    /// (decision 0101), where names are published and sign-up is closed: on unless `WEFT_PREVIEW_WILDCARD=0`.
    pub preview_wildcard: bool,
    /// Whether anyone may look around a demo team of made-up samples (`WEFT_DEMO=1`, decision 2431); off unless set.
    pub demo: bool,
    /// The email and the password's digest that sign a reviewer in to the demo (`WEFT_DEMO_REVIEWER_EMAIL`,
    /// `WEFT_DEMO_REVIEWER_DIGEST`; decision 2432); nobody signs in to it without them.
    pub reviewer: Option<crate::reviewer_settings::ReviewerSettings>,
}

/// Its secrets (tokens, keys, and the database's URL, which may hold a password) never show in a `{:?}`.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("Config");
        shown.field("listen", &self.listen).field("public_url", &self.public_url);
        shown.field("platform_domain", &self.platform_domain).field("previews_domain", &self.previews_domain);
        shown.finish_non_exhaustive()
    }
}

/// A PostHog project: where, and its key (public by design: it can send events, not read them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostHogSettings {
    pub host: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error(
        "WEFT_TOKEN is not set: set it to the token API clients must send (for example `openssl rand -hex 32`)"
    )]
    MissingToken,
    #[error("WEFT_TOKEN must be at least 32 characters")]
    ShortToken,
    #[error("WEFT_LISTEN `{0}` is not an address such as 127.0.0.1:4700")]
    BadListen(String),
    #[error("WEFT_AGENT_TOKEN must be at least 32 characters, and not the same as WEFT_TOKEN")]
    WeakAgentToken,
    #[error("WEFT_DATABASE_URL must be a postgres:// URL, such as postgres://weft@127.0.0.1/weft")]
    BadDatabaseUrl,
    #[error(
        "WEFT_SECRET_KEY is not set: with a database it is required, or saved secrets could never be opened \
         again (make one with `openssl rand -hex 32` and keep it safe)"
    )]
    MissingSecretKey,
    #[error(
        "set both WEFT_GITHUB_CLIENT_ID and WEFT_GITHUB_CLIENT_SECRET (a GitHub OAuth app's), or neither"
    )]
    HalfAGitHubApp,
    #[error(
        "set all of WEFT_GITHUB_APP_ID, WEFT_GITHUB_APP_SLUG and WEFT_GITHUB_APP_KEY (Weft's GitHub App), or none"
    )]
    HalfAWeftApp,
    #[error("WEFT_PUBLIC_URL must be an http:// or https:// URL, such as https://weft.example.com")]
    BadPublicUrl,
    #[error("WEFT_MCP_URL must be an http:// or https:// URL, such as https://mcp.weft.sh")]
    BadMcpUrl, // decision 0213
    #[error("WEFT_FREEZE_PREVIEWS_AFTER `{0}` is not a number of minutes, or `never`")]
    BadFreezeAfter(String),
    #[error("{0} must be an http:// or https:// URL, such as https://github.example.com")]
    BadGitHubUrl(&'static str),
    #[error("{0} must be an http:// or https:// URL, such as https://api.hetzner.cloud")]
    BadApiUrl(&'static str),
    #[error(
        "WEFT_OPEN_SIGN_UP `{0}` is not 1 (anyone signing in with GitHub gets a team) or 0 (only people members add)"
    )]
    BadOpenSignUp(String),
    #[error("{0} `{1}` is not 1 (on) or 0 (off)")]
    BadSwitch(&'static str, String),
    #[error(
        "set all of WEFT_STRIPE_SECRET_KEY, WEFT_STRIPE_WEBHOOK_SECRET and WEFT_STRIPE_PRICE (to bill), or none"
    )]
    HalfStripe,
    #[error("{0} must be {1}")]
    BadStripe(&'static str, &'static str),
    #[error("{0} `{1}` is not a whole number of at least 1")]
    BadCount(&'static str, String),
    #[error("{0} `{1}` is not requests in seconds, such as 1200/60, or `off`")]
    BadLimit(&'static str, String),
    #[error(
        "WEFT_SIGN_UP_MIN_ACCOUNT_DAYS needs WEFT_OPEN_SIGN_UP=1: closed to sign-up, no team is ever made for anyone"
    )]
    AgeWithoutSignUp,
    #[error(transparent)]
    Reviewer(#[from] crate::reviewer_settings::ReviewerError),
}

/// A switch that is off unless it says on.
fn switch(name: &'static str, value: Option<&str>) -> Result<bool, ConfigError> {
    match value.map(str::trim) {
        None | Some("" | "0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(other) => Err(ConfigError::BadSwitch(name, other.to_owned())),
    }
}

/// A switch that is on unless it says off.
fn on_unless_off(name: &'static str, value: Option<&str>) -> Result<bool, ConfigError> {
    switch(name, value.map(str::trim).filter(|v| !v.is_empty()).or(Some("1")))
}

/// `WEFT_OPEN_SIGN_UP`: off unless it says on.
fn open_sign_up(value: Option<&str>) -> Result<bool, ConfigError> {
    match value.map(str::trim) {
        None | Some("" | "0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(other) => Err(ConfigError::BadOpenSignUp(other.to_owned())),
    }
}

/// A vendor's API at another address, when `name` is set.
pub(crate) fn api_url(
    get: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<Option<String>, ConfigError> {
    match get(name).filter(|u| !u.is_empty()) {
        None => Ok(None),
        Some(u) if u.starts_with("http://") || u.starts_with("https://") => {
            Ok(Some(u.trim_end_matches('/').to_owned()))
        }
        Some(_) => Err(ConfigError::BadApiUrl(name)),
    }
}

/// `WEFT_<PROVIDER>_API_URL`, each when set.
fn cloud_apis(get: &impl Fn(&str) -> Option<String>) -> Result<CloudApis, ConfigError> {
    let url = |name: &'static str| api_url(get, name);
    Ok(CloudApis {
        digitalocean: url("WEFT_DIGITALOCEAN_API_URL")?,
        hetzner: url("WEFT_HETZNER_API_URL")?,
        vultr: url("WEFT_VULTR_API_URL")?,
    })
}

/// Which GitHub people sign in with and pull requests are on: github.com, or a GitHub Enterprise Server
/// (`WEFT_GITHUB_URL` and `WEFT_GITHUB_API_URL`), or a stand-in for the dashboard's browser tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubUrls {
    /// `https://github.com`: where people sign in.
    pub web: String,
    /// `https://api.github.com`: what the control plane asks.
    pub api: String,
}

impl GitHubUrls {
    pub fn github_com() -> Self {
        Self { web: "https://github.com".to_owned(), api: "https://api.github.com".to_owned() }
    }

    fn from_env(get: &impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let url = |name: &'static str, default: String| {
            let url = get(name).filter(|u| !u.is_empty()).unwrap_or(default).trim_end_matches('/').to_owned();
            if url.starts_with("http://") || url.starts_with("https://") {
                Ok(url)
            } else {
                Err(ConfigError::BadGitHubUrl(name))
            }
        };
        let github_com = Self::github_com();
        Ok(Self {
            web: url("WEFT_GITHUB_URL", github_com.web)?,
            api: url("WEFT_GITHUB_API_URL", github_com.api)?,
        })
    }
}

/// Previews freeze after this many idle minutes unless `WEFT_FREEZE_PREVIEWS_AFTER` says otherwise: the PRD
/// leaves the number open, and decision 0017 settles it for now.
pub const DEFAULT_FREEZE_PREVIEWS_AFTER_MINUTES: u64 = 15;

/// `WEFT_FREEZE_PREVIEWS_AFTER`, in seconds: `None` for `never` (or 0).
fn freeze_previews_after(value: Option<String>) -> Result<Option<u64>, ConfigError> {
    let Some(text) = value.filter(|v| !v.is_empty()) else {
        return Ok(Some(DEFAULT_FREEZE_PREVIEWS_AFTER_MINUTES * 60));
    };
    if text.eq_ignore_ascii_case("never") {
        return Ok(None);
    }
    let minutes: u64 = text.trim().parse().map_err(|_| ConfigError::BadFreezeAfter(text.clone()))?;
    Ok((minutes > 0).then(|| minutes.saturating_mul(60)))
}

impl Config {
    pub const DEFAULT_LISTEN: &str = "127.0.0.1:4700";
    pub const DEFAULT_PLATFORM_DOMAIN: &str = "weft.localhost";
    pub const DEFAULT_PREVIEWS_DOMAIN: &str = "preview.weft.localhost";

    /// Reads `WEFT_LISTEN`, `WEFT_PLATFORM_DOMAIN`, `WEFT_PREVIEWS_DOMAIN`, `WEFT_TOKEN`, `WEFT_AGENT_TOKEN`,
    /// `WEFT_DATABASE_URL`, `WEFT_SECRET_KEY`, `WEFT_GITHUB_WEBHOOK_SECRET`, `WEFT_PUBLIC_URL`,
    /// `WEFT_GITHUB_CLIENT_ID`, `WEFT_GITHUB_CLIENT_SECRET`, `WEFT_GITHUB_APP_ID`, `WEFT_GITHUB_APP_SLUG`,
    /// `WEFT_GITHUB_APP_KEY`, `WEFT_RELEASES_URL`, `WEFT_RELEASE_VERSION`,
    /// `WEFT_FREEZE_PREVIEWS_AFTER`, `WEFT_DASHBOARD_DIR`, `WEFT_GITHUB_URL`, `WEFT_GITHUB_API_URL`,
    /// `WEFT_STORAGE_PRIVATE_ENDPOINTS`, `WEFT_STRIPE_*` and each `WEFT_<PROVIDER>_API_URL` through `get`.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let listen_text = get("WEFT_LISTEN").unwrap_or_else(|| Self::DEFAULT_LISTEN.to_owned());
        let listen = listen_text.parse().map_err(|_| ConfigError::BadListen(listen_text))?;
        let token = get("WEFT_TOKEN").filter(|t| !t.is_empty()).ok_or(ConfigError::MissingToken)?;
        if token.len() < 32 {
            return Err(ConfigError::ShortToken);
        }
        let platform_domain =
            get("WEFT_PLATFORM_DOMAIN").unwrap_or_else(|| Self::DEFAULT_PLATFORM_DOMAIN.to_owned());
        let previews_domain =
            get("WEFT_PREVIEWS_DOMAIN").unwrap_or_else(|| Self::DEFAULT_PREVIEWS_DOMAIN.to_owned());
        let agent_token = get("WEFT_AGENT_TOKEN").filter(|t| !t.is_empty());
        // nosemgrep: secret-compared-with-eq -- two of the operator's settings, compared once as it starts, nothing a caller sends
        if agent_token.as_ref().is_some_and(|t| t.len() < 32 || *t == token) {
            return Err(ConfigError::WeakAgentToken);
        }
        let database_url = get("WEFT_DATABASE_URL").filter(|url| !url.is_empty());
        if let Some(url) = &database_url
            && !(url.starts_with("postgres://") || url.starts_with("postgresql://"))
        {
            return Err(ConfigError::BadDatabaseUrl);
        }
        let secret_key = get("WEFT_SECRET_KEY").filter(|key| !key.is_empty());
        if database_url.is_some() && secret_key.is_none() {
            return Err(ConfigError::MissingSecretKey);
        }
        let github_webhook_secret = get("WEFT_GITHUB_WEBHOOK_SECRET").filter(|s| !s.is_empty());
        let public_url = public_url(get("WEFT_PUBLIC_URL"), listen)?;
        let (github_app, weft_app) =
            (crate::github_settings::github_app(&get)?, crate::github_settings::weft_app(&get)?);
        let open_sign_up = open_sign_up(get("WEFT_OPEN_SIGN_UP").as_deref())?;
        Ok(Self {
            listen,
            platform_domain,
            previews_domain,
            token,
            agent_token,
            database_url,
            secret_key,
            github_webhook_secret,
            public_url,
            mcp_url: mcp_url(get("WEFT_MCP_URL"))?,
            github_app,
            weft_app,
            releases_url: get("WEFT_RELEASES_URL")
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "https://github.com/weftsh/weft/releases/download".to_owned()),
            release_version: get("WEFT_RELEASE_VERSION")
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| weft_contracts::VERSION.to_owned()),
            freeze_previews_after: freeze_previews_after(get("WEFT_FREEZE_PREVIEWS_AFTER"))?,
            github_token: get("WEFT_GITHUB_TOKEN").filter(|token| !token.is_empty()),
            github_urls: GitHubUrls::from_env(&get)?,
            dashboard_dir: get("WEFT_DASHBOARD_DIR").filter(|dir| !dir.is_empty()).map(Into::into),
            cloud_apis: cloud_apis(&get)?,
            vercel_api: api_url(&get, "WEFT_VERCEL_API_URL")?,
            open_sign_up,
            abuse: crate::abuse_settings::abuse(&get, open_sign_up)?,
            private_buckets: switch(
                "WEFT_STORAGE_PRIVATE_ENDPOINTS",
                get("WEFT_STORAGE_PRIVATE_ENDPOINTS").as_deref(),
            )?,
            private_ssh: switch("WEFT_SSH_PRIVATE_ADDRESSES", get("WEFT_SSH_PRIVATE_ADDRESSES").as_deref())?,
            stripe: crate::stripe_settings::stripe(&get)?,
            web_risk: crate::web_risk_settings::web_risk(&get)?,
            preview_wildcard: on_unless_off(
                "WEFT_PREVIEW_WILDCARD",
                get("WEFT_PREVIEW_WILDCARD").as_deref(),
            )?,
            demo: switch("WEFT_DEMO", get("WEFT_DEMO").as_deref())?,
            reviewer: crate::reviewer_settings::reviewer(&get, &weft_adapter_crypto::Argon2id)?,
            posthog: get("WEFT_POSTHOG_KEY").filter(|key| !key.is_empty()).map(|key| PostHogSettings {
                host: get("WEFT_POSTHOG_HOST").unwrap_or_else(|| "https://us.i.posthog.com".to_owned()),
                key,
            }),
            environment: environment(get("WEFT_ENVIRONMENT")),
        })
    }
}

/// `WEFT_ENVIRONMENT`: which environment this is, in the word analytics tags its events with: `preview` or
/// `development` where it says so, and `production` otherwise — a control plane serving teams is in
/// production until it says it is not.
fn environment(raw: Option<String>) -> &'static str {
    match raw.as_deref().map(str::trim) {
        Some("preview") => "preview",
        Some("development") => "development",
        _ => "production",
    }
}

/// `WEFT_PUBLIC_URL`: where it listens, unless it says.
fn public_url(raw: Option<String>, listen: SocketAddr) -> Result<String, ConfigError> {
    let url = raw.filter(|url| !url.is_empty()).unwrap_or_else(|| format!("http://{listen}"));
    let url = url.trim_end_matches('/').to_owned();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ConfigError::BadPublicUrl);
    }
    Ok(url)
}

fn mcp_url(raw: Option<String>) -> Result<Option<String>, ConfigError> {
    match raw.filter(|u| !u.is_empty()) {
        None => Ok(None),
        Some(u) if u.starts_with("http://") || u.starts_with("https://") => {
            Ok(Some(u.trim_end_matches('/').to_owned()))
        }
        Some(_) => Err(ConfigError::BadMcpUrl),
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;

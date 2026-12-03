//! Settings, read from the environment once at start.

use std::net::SocketAddr;

pub use crate::cloud::CloudApis;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub listen: SocketAddr,
    /// Production URLs are `https://<project>.<platform_domain>`.
    pub platform_domain: String,
    /// Preview URLs are `https://<branch>--<project>.<previews_domain>`; a domain of its own, on the Public
    /// Suffix List in production, so previews can never share cookies with anything else.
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
    /// Where browsers reach this control plane (`WEFT_PUBLIC_URL`), for GitHub to send people back to:
    /// `http://<listen>` when unset.
    pub public_url: String,
    /// The GitHub OAuth app people sign in with (`WEFT_GITHUB_CLIENT_ID` and `WEFT_GITHUB_CLIENT_SECRET`);
    /// without one, sign-in is off and only the operator's token works.
    pub github_app: Option<GitHubApp>,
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
}

/// A PostHog project: where, and its key (public by design: it can send events, not read them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostHogSettings {
    pub host: String,
    pub key: String,
}

/// A GitHub OAuth app's credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct GitHubApp {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for GitHubApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubApp").field("client_id", &self.client_id).finish_non_exhaustive()
    }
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
    #[error("WEFT_PUBLIC_URL must be an http:// or https:// URL, such as https://weft.example.com")]
    BadPublicUrl,
    #[error("WEFT_FREEZE_PREVIEWS_AFTER `{0}` is not a number of minutes, or `never`")]
    BadFreezeAfter(String),
    #[error("{0} must be an http:// or https:// URL, such as https://github.example.com")]
    BadGitHubUrl(&'static str),
    #[error("{0} must be an http:// or https:// URL, such as https://api.hetzner.cloud")]
    BadApiUrl(&'static str),
}

/// A vendor's API at another address, when `name` is set.
fn api_url(get: &impl Fn(&str) -> Option<String>, name: &'static str) -> Result<Option<String>, ConfigError> {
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
    /// `WEFT_GITHUB_CLIENT_ID`, `WEFT_GITHUB_CLIENT_SECRET`, `WEFT_RELEASES_URL`, `WEFT_RELEASE_VERSION`,
    /// `WEFT_FREEZE_PREVIEWS_AFTER`, `WEFT_DASHBOARD_DIR`, `WEFT_GITHUB_URL`, `WEFT_GITHUB_API_URL` and each
    /// `WEFT_<PROVIDER>_API_URL` through `get`.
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
        let public_url = get("WEFT_PUBLIC_URL")
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| format!("http://{listen}"))
            .trim_end_matches('/')
            .to_owned();
        if !(public_url.starts_with("http://") || public_url.starts_with("https://")) {
            return Err(ConfigError::BadPublicUrl);
        }
        let github_app = match (
            get("WEFT_GITHUB_CLIENT_ID").filter(|s| !s.is_empty()),
            get("WEFT_GITHUB_CLIENT_SECRET").filter(|s| !s.is_empty()),
        ) {
            (Some(client_id), Some(client_secret)) => Some(GitHubApp { client_id, client_secret }),
            (None, None) => None,
            _ => return Err(ConfigError::HalfAGitHubApp),
        };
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
            github_app,
            releases_url: get("WEFT_RELEASES_URL")
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "https://github.com/weftsh/weft/releases/download".to_owned()),
            release_version: get("WEFT_RELEASE_VERSION")
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned()),
            freeze_previews_after: freeze_previews_after(get("WEFT_FREEZE_PREVIEWS_AFTER"))?,
            github_token: get("WEFT_GITHUB_TOKEN").filter(|token| !token.is_empty()),
            github_urls: GitHubUrls::from_env(&get)?,
            dashboard_dir: get("WEFT_DASHBOARD_DIR").filter(|dir| !dir.is_empty()).map(Into::into),
            cloud_apis: cloud_apis(&get)?,
            vercel_api: api_url(&get, "WEFT_VERCEL_API_URL")?,
            posthog: get("WEFT_POSTHOG_KEY").filter(|key| !key.is_empty()).map(|key| PostHogSettings {
                host: get("WEFT_POSTHOG_HOST").unwrap_or_else(|| "https://us.i.posthog.com".to_owned()),
                key,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> =
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    #[test]
    fn starts_on_localhost_with_a_token() {
        let config = Config::from_env(env(&[("WEFT_TOKEN", &"t".repeat(32))])).unwrap();
        assert_eq!(config.listen.to_string(), "127.0.0.1:4700");
        assert_eq!(config.platform_domain, "weft.localhost");
        assert_eq!(config.database_url, None);
    }

    #[test]
    fn keeps_its_data_in_postgres_when_given_one() {
        let token = "t".repeat(32);
        let url = "postgres://weft@127.0.0.1/weft";
        let key = "ab".repeat(32);
        let with = [("WEFT_TOKEN", token.as_str()), ("WEFT_DATABASE_URL", url), ("WEFT_SECRET_KEY", &key)];
        let config = Config::from_env(env(&with)).unwrap();
        assert_eq!(config.database_url.as_deref(), Some(url));
        let keyless = Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_DATABASE_URL", url)]));
        assert_eq!(keyless, Err(ConfigError::MissingSecretKey));
        let mysql = Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_DATABASE_URL", "mysql://x/y")]));
        assert_eq!(mysql, Err(ConfigError::BadDatabaseUrl));
    }

    #[test]
    fn refuses_to_start_without_a_strong_token() {
        assert_eq!(Config::from_env(env(&[])), Err(ConfigError::MissingToken));
        assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", "short")])), Err(ConfigError::ShortToken));
        let bad = Config::from_env(env(&[("WEFT_TOKEN", &"t".repeat(32)), ("WEFT_LISTEN", "nope")]));
        assert_eq!(bad, Err(ConfigError::BadListen("nope".to_owned())));
    }

    #[test]
    fn signs_people_in_with_a_whole_github_app_only() {
        let token = "t".repeat(32);
        let both = [
            ("WEFT_TOKEN", token.as_str()),
            ("WEFT_GITHUB_CLIENT_ID", "Iv1.x"),
            ("WEFT_GITHUB_CLIENT_SECRET", "s"),
        ];
        let config = Config::from_env(env(&both)).unwrap();
        assert_eq!(config.github_app.map(|app| app.client_id).as_deref(), Some("Iv1.x"));
        assert_eq!(config.public_url, "http://127.0.0.1:4700");
        let half = [("WEFT_TOKEN", token.as_str()), ("WEFT_GITHUB_CLIENT_ID", "Iv1.x")];
        assert_eq!(Config::from_env(env(&half)), Err(ConfigError::HalfAGitHubApp));
        let ftp = [("WEFT_TOKEN", token.as_str()), ("WEFT_PUBLIC_URL", "ftp://x")];
        assert_eq!(Config::from_env(env(&ftp)), Err(ConfigError::BadPublicUrl));
    }

    #[test]
    fn signs_in_with_github_com_unless_told_of_another_github() {
        let token = "t".repeat(32);
        let config = Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap();
        assert_eq!(config.github_urls, GitHubUrls::github_com());
        let enterprise = [
            ("WEFT_TOKEN", token.as_str()),
            ("WEFT_GITHUB_URL", "https://github.acme.example/"),
            ("WEFT_GITHUB_API_URL", "https://github.acme.example/api/v3"),
        ];
        let urls = Config::from_env(env(&enterprise)).unwrap().github_urls;
        assert_eq!(
            (urls.web.as_str(), urls.api.as_str()),
            ("https://github.acme.example", "https://github.acme.example/api/v3")
        );
        let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_GITHUB_API_URL", "github.acme.example")];
        assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadGitHubUrl("WEFT_GITHUB_API_URL")));
    }

    #[test]
    fn creates_servers_through_each_providers_own_api_unless_told_of_another() {
        let token = "t".repeat(32);
        let config = Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap();
        assert_eq!(config.cloud_apis, CloudApis::default());
        let stand_in = [("WEFT_TOKEN", token.as_str()), ("WEFT_HETZNER_API_URL", "http://127.0.0.1:4702/")];
        let apis = Config::from_env(env(&stand_in)).unwrap().cloud_apis;
        assert_eq!(apis.hetzner.as_deref(), Some("http://127.0.0.1:4702"));
        assert_eq!((apis.digitalocean, apis.vultr), (None, None));
        let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_VULTR_API_URL", "api.vultr.com")];
        assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadApiUrl("WEFT_VULTR_API_URL")));
    }

    #[test]
    fn imports_through_vercels_own_api_unless_told_of_another() {
        let token = "t".repeat(32);
        assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().vercel_api, None);
        let stand_in = [("WEFT_TOKEN", token.as_str()), ("WEFT_VERCEL_API_URL", "http://127.0.0.1:4703/")];
        let config = Config::from_env(env(&stand_in)).unwrap();
        assert_eq!(config.vercel_api.as_deref(), Some("http://127.0.0.1:4703"));
        let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_VERCEL_API_URL", "api.vercel.com")];
        assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadApiUrl("WEFT_VERCEL_API_URL")));
    }

    #[test]
    fn freezes_previews_after_fifteen_idle_minutes_unless_told_otherwise() {
        let token = "t".repeat(32);
        let with = |value: &str| {
            Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_FREEZE_PREVIEWS_AFTER", value)]))
        };
        assert_eq!(
            Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().freeze_previews_after,
            Some(900)
        );
        assert_eq!(with("5").unwrap().freeze_previews_after, Some(300));
        assert_eq!(with("never").unwrap().freeze_previews_after, None);
        assert_eq!(with("0").unwrap().freeze_previews_after, None);
        assert_eq!(with("soon"), Err(ConfigError::BadFreezeAfter("soon".to_owned())));
    }
}

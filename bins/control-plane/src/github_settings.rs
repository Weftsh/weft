//! GitHub OAuth app and Weft GitHub App settings from the environment.

use crate::config::ConfigError;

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

/// Weft's GitHub App: which, and where its private key is (read once, at start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeftApp {
    pub id: String,
    pub slug: String,
    pub key_path: std::path::PathBuf,
}

/// A GitHub OAuth app's id and secret: both, or neither.
pub(crate) fn github_app(get: &impl Fn(&str) -> Option<String>) -> Result<Option<GitHubApp>, ConfigError> {
    match (
        get("WEFT_GITHUB_CLIENT_ID").filter(|s| !s.is_empty()),
        get("WEFT_GITHUB_CLIENT_SECRET").filter(|s| !s.is_empty()),
    ) {
        (Some(client_id), Some(client_secret)) => Ok(Some(GitHubApp { client_id, client_secret })),
        (None, None) => Ok(None),
        _ => Err(ConfigError::HalfAGitHubApp),
    }
}

/// Weft's GitHub App, which reads private repositories: all three of its settings, or none.
pub(crate) fn weft_app(get: &impl Fn(&str) -> Option<String>) -> Result<Option<WeftApp>, ConfigError> {
    match (
        get("WEFT_GITHUB_APP_ID").filter(|s| !s.is_empty()),
        get("WEFT_GITHUB_APP_SLUG").filter(|s| !s.is_empty()),
        get("WEFT_GITHUB_APP_KEY").filter(|s| !s.is_empty()),
    ) {
        (Some(id), Some(slug), Some(key)) => Ok(Some(WeftApp { id, slug, key_path: key.into() })),
        (None, None, None) => Ok(None),
        _ => Err(ConfigError::HalfAWeftApp),
    }
}

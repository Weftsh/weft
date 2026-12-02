//! Settings, read from the environment once at start.

use std::net::SocketAddr;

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
}

impl Config {
    pub const DEFAULT_LISTEN: &str = "127.0.0.1:4700";
    pub const DEFAULT_PLATFORM_DOMAIN: &str = "weft.localhost";
    pub const DEFAULT_PREVIEWS_DOMAIN: &str = "preview.weft.localhost";

    /// Reads `WEFT_LISTEN`, `WEFT_PLATFORM_DOMAIN`, `WEFT_PREVIEWS_DOMAIN` and `WEFT_TOKEN` through `get`.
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
        Ok(Self { listen, platform_domain, previews_domain, token, agent_token })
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
    }

    #[test]
    fn refuses_to_start_without_a_strong_token() {
        assert_eq!(Config::from_env(env(&[])), Err(ConfigError::MissingToken));
        assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", "short")])), Err(ConfigError::ShortToken));
        let bad = Config::from_env(env(&[("WEFT_TOKEN", &"t".repeat(32)), ("WEFT_LISTEN", "nope")]));
        assert_eq!(bad, Err(ConfigError::BadListen("nope".to_owned())));
    }
}

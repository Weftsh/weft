//! The router's settings, read from the environment once at start.

use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub listen: SocketAddr,
    /// The agent's data directory, where `routes.json` and the builds are.
    pub data_dir: PathBuf,
    /// The scheme visitors reach this router with (`WEFT_ROUTER_SCHEME`): `http` until the router speaks TLS,
    /// or `https` behind something that does. It is the scheme sign-in sends people back on.
    pub scheme: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("WEFT_ROUTER_LISTEN `{0}` is not an address such as 0.0.0.0:8080")]
pub struct ConfigError(pub String);

impl Config {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let listen = get("WEFT_ROUTER_LISTEN").unwrap_or_else(|| "127.0.0.1:8080".to_owned());
        Ok(Self {
            listen: listen.parse().map_err(|_| ConfigError(listen))?,
            data_dir: get("WEFT_DATA_DIR").map_or_else(|| PathBuf::from("/var/lib/weft"), PathBuf::from),
            scheme: match get("WEFT_ROUTER_SCHEME").as_deref() {
                Some("https") => "https".to_owned(),
                _ => "http".to_owned(),
            },
        })
    }
}

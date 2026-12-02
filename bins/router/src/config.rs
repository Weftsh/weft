//! The router's settings, read from the environment once at start.

use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub listen: SocketAddr,
    /// The agent's data directory, where `routes.json` and the builds are.
    pub data_dir: PathBuf,
    /// The scheme visitors reach this router with (`WEFT_ROUTER_SCHEME`): `https` when it serves TLS itself
    /// or sits behind something that does, `http` otherwise. It is the scheme sign-in sends people back on.
    pub scheme: String,
    /// Where it serves HTTPS (`WEFT_ROUTER_TLS_LISTEN`, such as `0.0.0.0:443`), with certificates issued on
    /// the server (decision 0018); plain HTTP only when unset.
    pub tls_listen: Option<SocketAddr>,
    /// The ACME authority's directory (`WEFT_ACME_DIRECTORY`, Let's Encrypt by default).
    pub acme_directory: String,
    /// A test authority's root to trust (`WEFT_ACME_ROOT`, a PEM file), such as Pebble's.
    pub acme_root: Option<PathBuf>,
    /// Where the authority writes about the account (`WEFT_ACME_EMAIL`), if anywhere.
    pub acme_email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0} `{1}` is not an address such as 0.0.0.0:8080")]
pub struct ConfigError(pub &'static str, pub String);

fn address(name: &'static str, text: String) -> Result<SocketAddr, ConfigError> {
    text.parse().map_err(|_| ConfigError(name, text))
}

impl Config {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let listen = get("WEFT_ROUTER_LISTEN").unwrap_or_else(|| "127.0.0.1:8080".to_owned());
        let tls_listen = get("WEFT_ROUTER_TLS_LISTEN").filter(|v| !v.is_empty());
        let tls_listen = tls_listen.map(|text| address("WEFT_ROUTER_TLS_LISTEN", text)).transpose()?;
        let scheme = match get("WEFT_ROUTER_SCHEME").as_deref() {
            Some("https") => "https",
            Some("http") => "http",
            _ if tls_listen.is_some() => "https",
            _ => "http",
        };
        Ok(Self {
            listen: address("WEFT_ROUTER_LISTEN", listen)?,
            data_dir: get("WEFT_DATA_DIR").map_or_else(|| PathBuf::from("/var/lib/weft"), PathBuf::from),
            scheme: scheme.to_owned(),
            tls_listen,
            acme_directory: get("WEFT_ACME_DIRECTORY")
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| weft_adapter_acme::LETS_ENCRYPT.to_owned()),
            acme_root: get("WEFT_ACME_ROOT").filter(|v| !v.is_empty()).map(PathBuf::from),
            acme_email: get("WEFT_ACME_EMAIL").filter(|v| !v.is_empty()),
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
    fn serves_plain_http_until_told_where_to_serve_https() {
        let plain = Config::from_env(env(&[])).unwrap();
        assert_eq!((plain.tls_listen, plain.scheme.as_str()), (None, "http"));
        let tls = Config::from_env(env(&[("WEFT_ROUTER_TLS_LISTEN", "0.0.0.0:443")])).unwrap();
        assert_eq!(tls.tls_listen.map(|a| a.port()), Some(443));
        assert_eq!(tls.scheme, "https", "sign-in sends people back over HTTPS");
        assert_eq!(tls.acme_directory, weft_adapter_acme::LETS_ENCRYPT);
        let bad = Config::from_env(env(&[("WEFT_ROUTER_TLS_LISTEN", "443")]));
        assert_eq!(bad, Err(ConfigError("WEFT_ROUTER_TLS_LISTEN", "443".to_owned())));
    }
}

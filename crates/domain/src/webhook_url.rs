//! HTTPS endpoint URLs for outbound webhooks: no credentials, and no private IP literal (decision 0209).

use core::fmt;
use core::net::IpAddr;

use crate::address::is_public;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhookUrlError {
    #[error(
        "`{0}` is not a webhook URL: use https://host/path with no username or password, and not a private \
         or local address"
    )]
    Refused(String),
}

/// An absolute `https` URL a webhook may POST to. Host may be a DNS name or a public IP literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookUrl {
    /// Lower case host.
    pub host: String,
    pub port: Option<u16>,
    /// Starts with `/`.
    pub path: String,
    /// Without its `?`.
    pub query: Option<String>,
}

impl WebhookUrl {
    pub fn parse(text: &str) -> Result<Self, WebhookUrlError> {
        let refused = || WebhookUrlError::Refused(text.escape_debug().to_string());
        let (scheme, rest) = text.split_once("://").ok_or_else(refused)?;
        if !scheme.eq_ignore_ascii_case("https") {
            return Err(refused());
        }
        let rest = rest.split('#').next().unwrap_or(rest);
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        if authority.is_empty() || authority.contains('@') {
            return Err(refused());
        }
        let (host_raw, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !host.is_empty() && !host.contains(']') => {
                (host, Some(port.parse::<u16>().map_err(|_| refused())?))
            }
            _ => (authority, None),
        };
        let host = host_raw.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase();
        if host.is_empty() || host.len() > 253 {
            return Err(refused());
        }
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !is_public(ip) {
                return Err(refused());
            }
        } else if !host_ok(&host) {
            return Err(refused());
        }
        let (path, query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query.to_owned())),
            None => (tail, None),
        };
        let path = if path.is_empty() { "/".to_owned() } else { path.to_owned() };
        if path.len() > 2048 {
            return Err(refused());
        }
        Ok(Self { host, port, path, query })
    }

    pub fn to_url(&self) -> String {
        let port = self.port.map_or_else(String::new, |p| format!(":{p}"));
        let query = self.query.as_ref().map_or_else(String::new, |q| format!("?{q}"));
        format!("https://{}{port}{}{query}", self.host, self.path)
    }
}

impl fmt::Display for WebhookUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_url())
    }
}

fn host_ok(host: &str) -> bool {
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_https_public_hosts() {
        let url = WebhookUrl::parse("https://hooks.example.com/weft").unwrap();
        assert_eq!(url.to_url(), "https://hooks.example.com/weft");
        assert!(WebhookUrl::parse("https://1.1.1.1/hook").is_ok());
    }

    #[test]
    fn refuses_ssrf_and_non_https() {
        for refused in [
            "http://hooks.example.com/weft",
            "https://user:pass@hooks.example.com/weft",
            "https://127.0.0.1/hook",
            "https://10.0.0.1/hook",
            "https://169.254.169.254/latest",
            "https://192.168.1.1/hook",
            "ftp://hooks.example.com/weft",
            "not-a-url",
        ] {
            assert!(WebhookUrl::parse(refused).is_err(), "{refused}");
        }
    }
}

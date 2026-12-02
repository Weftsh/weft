//! Remote images (decision 0026): which URLs a deployment lets `/_vercel/image` fetch, read as Next.js and
//! Vercel read `images.remotePatterns` and `images.domains`.

use serde::{Deserialize, Serialize};

/// One entry of `images.remotePatterns` (a `domains` entry is one with only its host).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePattern {
    /// `http` or `https`; any when absent.
    pub protocol: Option<String>,
    /// A host, where `*` stands for one label and `**` for one or more: `**.example.com`.
    pub hostname: String,
    /// A port; absent or empty means the scheme's own, and no other.
    pub port: Option<String>,
    /// A path, where `*` stands for characters within one segment and `**` for anything: `/images/**`. Any
    /// when absent.
    pub pathname: Option<String>,
    /// The exact query, `?v=1` (or empty for none); any when absent.
    pub search: Option<String>,
}

/// An absolute `http` or `https` URL, as far as matching and fetching it needs. Never one with credentials
/// in it, or an IPv6 literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    pub scheme: String,
    /// Lower case.
    pub host: String,
    pub port: Option<u16>,
    /// Starts with `/`.
    pub path: String,
    /// Without its `?`.
    pub query: Option<String>,
}

impl RemoteUrl {
    pub fn parse(text: &str) -> Option<Self> {
        let (scheme, rest) = text.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return None;
        }
        let rest = rest.split('#').next().unwrap_or(rest);
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        if authority.is_empty() || authority.contains(['@', '[', ']']) {
            return None;
        }
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port.parse::<u16>().ok()?)),
            None => (authority, None),
        };
        let host = host.to_ascii_lowercase();
        let named = host
            .split('.')
            .all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        if !named {
            return None;
        }
        let (path, query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query.to_owned())),
            None => (tail, None),
        };
        let path = if path.is_empty() { "/".to_owned() } else { path.to_owned() };
        Some(Self { scheme, host, port, path, query })
    }

    /// The URL again, as it is fetched.
    pub fn to_url(&self) -> String {
        let port = self.port.map_or_else(String::new, |p| format!(":{p}"));
        let query = self.query.as_ref().map_or_else(String::new, |q| format!("?{q}"));
        format!("{}://{}{port}{}{query}", self.scheme, self.host, self.path)
    }
}

impl RemotePattern {
    /// A `domains` entry: any URL on exactly this host.
    pub fn domain(host: &str) -> Self {
        Self { hostname: host.to_ascii_lowercase(), ..Self::default() }
    }

    pub fn matches(&self, url: &RemoteUrl) -> bool {
        let protocol = self.protocol.as_deref().map(|p| p.trim_end_matches(':').to_ascii_lowercase());
        let port = self.port.as_deref().filter(|p| !p.is_empty());
        let search = self.search.as_deref().map(|s| s.trim_start_matches('?'));
        protocol.is_none_or(|p| p == url.scheme)
            && labels_match(
                &self.hostname.to_ascii_lowercase().split('.').collect::<Vec<_>>(),
                &url.host.split('.').collect::<Vec<_>>(),
            )
            && port.map(|p| p.parse::<u16>().ok()) == url.port.map(Some)
            && glob(self.pathname.as_deref().unwrap_or("**").as_bytes(), url.path.as_bytes())
            && search.is_none_or(|s| url.query.as_deref().unwrap_or("") == s)
    }
}

/// `*` is one label, `**` one or more.
fn labels_match(pattern: &[&str], host: &[&str]) -> bool {
    match (pattern.split_first(), host.split_first()) {
        (None, None) => true,
        (Some((&"**", rest)), Some(_)) => {
            (1..=host.len()).any(|n| host.get(n..).is_some_and(|h| labels_match(rest, h)))
        }
        (Some((&"*", rest)), Some((_, h))) => labels_match(rest, h),
        (Some((label, rest)), Some((name, h))) => label == name && labels_match(rest, h),
        _ => false,
    }
}

/// `**` is anything, `*` anything but `/`.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match pattern {
        [] => text.is_empty(),
        [b'*', b'*', rest @ ..] => (0..=text.len()).any(|n| text.get(n..).is_some_and(|t| glob(rest, t))),
        [b'*', rest @ ..] => {
            let segment = text.iter().position(|&c| c == b'/').unwrap_or(text.len());
            (0..=segment).any(|n| text.get(n..).is_some_and(|t| glob(rest, t)))
        }
        [c, rest @ ..] => text.split_first().is_some_and(|(t, more)| t == c && glob(rest, more)),
    }
}

#[cfg(test)]
#[path = "remote_images_tests.rs"]
mod tests;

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
    #[error(
        "`{0}` cannot be sent to: its path and its query hold {LONGEST} characters each at most, and no space, double \
         quote, backtick or angle bracket (write a space as %20)"
    )]
    Unsendable(String),
}

/// The most a path, and a query, may hold: what a receiver's own address has, with room for a token in either.
const LONGEST: usize = 2048;

/// The most of a refused address its refusal says.
const MOST_SAID: usize = 200;

/// An absolute `https` URL a webhook may POST to. Host may be a DNS name or a public IP literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookUrl {
    /// Lower case host (IPv6 without brackets).
    pub host: String,
    pub port: Option<u16>,
    /// Starts with `/`.
    pub path: String,
    /// Without its `?`.
    pub query: Option<String>,
}

impl WebhookUrl {
    /// An address as a person names it, held to all that one has to be.
    pub fn parse(text: &str) -> Result<Self, WebhookUrlError> {
        let url = Self::kept(text)?;
        if url.host.parse::<IpAddr>().is_ok_and(|ip| !is_public(ip)) {
            return Err(WebhookUrlError::Refused(said(text)));
        }
        let sendable = |part: &str, but: char| {
            part.len() <= LONGEST && !part.contains(but) && !part.chars().any(never_in_a_request)
        };
        if !sendable(&url.path, '`') || !url.query.as_deref().is_none_or(|query| sendable(query, '"')) {
            return Err(WebhookUrlError::Unsendable(said(text)));
        }
        Ok(url)
    }

    /// An address as a store kept it: its form alone. What else `parse` asks grows with the releases, and a webhook
    /// whose address it would refuse now is its team's still, to be shown, changed and removed. Whether a request can go
    /// there, and to a public address, is judged by what sends it, each time.
    pub fn kept(text: &str) -> Result<Self, WebhookUrlError> {
        let refused = || WebhookUrlError::Refused(said(text));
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
        let (host_raw, port) = authority_host_port(authority).ok_or_else(refused)?;
        let host = host_raw.to_ascii_lowercase();
        let named = !host.is_empty() && host.len() <= 253;
        if !named || (host.parse::<IpAddr>().is_err() && !host_ok(&host)) {
            return Err(refused());
        }
        let (path, query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query.to_owned())),
            None => (tail, None),
        };
        let path = if path.is_empty() { "/".to_owned() } else { path.to_owned() };
        Ok(Self { host, port, path, query })
    }

    pub fn to_url(&self) -> String {
        let host = if self.host.parse::<IpAddr>().is_ok_and(|ip| matches!(ip, IpAddr::V6(_))) {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let port = self.port.map_or_else(String::new, |p| format!(":{p}"));
        let query = self.query.as_ref().map_or_else(String::new, |q| format!("?{q}"));
        format!("https://{host}{port}{}{query}", self.path)
    }
}

impl fmt::Display for WebhookUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_url())
    }
}

/// Characters no HTTP request's address may hold, beside a backtick in its path and a double quote in its query: an
/// address with one could be kept, and never sent to.
fn never_in_a_request(c: char) -> bool {
    c.is_ascii_control() || matches!(c, ' ' | '<' | '>')
}

/// `text` as its refusal says it: without what stands before an `@`, a username and password, and cut short.
fn said(text: &str) -> String {
    let shown: String = match text.rsplit_once('@') {
        Some((_, after)) => format!("...@{after}"),
        None => text.to_owned(),
    };
    shown.chars().take(MOST_SAID).flat_map(char::escape_debug).collect()
}

/// Host and optional port from an authority. Bracketed IPv6 (`[addr]` or `[addr]:port`) is explicit.
fn authority_host_port(authority: &str) -> Option<(&str, Option<u16>)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &rest[..end];
        let after = &rest[end + 1..];
        let port = if after.is_empty() { None } else { Some(after.strip_prefix(':')?.parse().ok()?) };
        return Some((host, port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && !host.contains(']') => {
            Some((host, Some(port.parse().ok()?)))
        }
        _ => Some((authority, None)),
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
    fn takes_and_rebrackets_public_ipv6() {
        let url = WebhookUrl::parse("https://[2606:4700:4700::1111]/hook").unwrap();
        assert_eq!(url.host, "2606:4700:4700::1111");
        assert_eq!(url.port, None);
        assert_eq!(url.to_url(), "https://[2606:4700:4700::1111]/hook");
        let with_port = WebhookUrl::parse("https://[2606:4700:4700::1111]:8443/hook").unwrap();
        assert_eq!(with_port.port, Some(8443));
        assert_eq!(with_port.to_url(), "https://[2606:4700:4700::1111]:8443/hook");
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
            "https://[::1]/hook",
            "https://[fd00::1]/hook",
            "ftp://hooks.example.com/weft",
            "not-a-url",
        ] {
            assert!(WebhookUrl::parse(refused).is_err(), "{refused}");
        }
    }

    /// A query had no limit, so one address could be as long as a request's whole body, kept and read again with every
    /// delivery.
    #[test]
    fn holds_the_path_and_the_query_to_a_length() {
        let long = "a".repeat(LONGEST);
        assert!(
            WebhookUrl::parse(&format!("https://hooks.example.com/x?token={}", "a".repeat(1_000))).is_ok()
        );
        assert!(WebhookUrl::parse(&format!("https://hooks.example.com/x?{long}")).is_ok());
        assert!(WebhookUrl::parse(&format!("https://hooks.example.com/x?{long}a")).is_err());
        assert!(WebhookUrl::parse(&format!("https://hooks.example.com/{long}")).is_err());
    }

    /// Both were told to use https and a public address, which they had.
    #[test]
    fn a_refusal_of_what_no_request_can_carry_says_so() {
        for text in [format!("/{}", "a".repeat(LONGEST)), "/x?a=\"b".to_owned(), "/a b".to_owned()] {
            let refused =
                WebhookUrl::parse(&format!("https://hooks.example.com{text}")).unwrap_err().to_string();
            assert!(refused.contains("2048 characters") && refused.contains("double quote"), "{refused}");
        }
    }

    /// The store's own: one kept before `parse` asked as much still reads, to the same address, and no other form does.
    #[test]
    fn reads_an_address_as_it_was_kept_and_nothing_that_never_was() {
        let long = format!("https://hooks.example.com/x?{}", "a".repeat(LONGEST + 1));
        for text in [long.as_str(), "https://hooks.example.com/a b?c=\"<d>", "https://192.168.1.1:8443/hook"]
        {
            assert!(WebhookUrl::parse(text).is_err(), "{text}");
            assert_eq!(WebhookUrl::kept(text).unwrap().to_url(), text);
        }
        for text in
            ["http://hooks.example.com/x", "https://shop:hunter2@hooks.example.com/x", "https://a_b/x"]
        {
            assert!(WebhookUrl::kept(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_refusal_says_no_username_or_password_and_not_the_whole_of_a_long_address() {
        let refused =
            WebhookUrl::parse("https://shop:hunter2@hooks.example.com/weft").unwrap_err().to_string();
        assert!(refused.contains("hooks.example.com/weft") && !refused.contains("hunter2"), "{refused}");
        assert!(!refused.contains("shop:"), "{refused}");
        let long =
            WebhookUrl::parse(&format!("http://hooks.example.com/{}", "a".repeat(100_000))).unwrap_err();
        assert!(long.to_string().len() < 500);
    }
}

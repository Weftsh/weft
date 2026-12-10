//! Weft's own cookies kept to the host that set them, and how far a preview's cookies reach (decision 0173).
//!
//! A browser lets a page set a cookie for any domain above it short of a public suffix, so every host under one
//! registrable domain can set cookies the others are sent. Previews run code from any branch; where they share a
//! site with each other, with apps or with the control plane, one can set a cookie the others get. Weft's own
//! cookies go by a `__Host-` name over HTTPS, which no other host can set, whatever the domains; for an app's own
//! cookies, only the Public Suffix List keeps a preview's to itself.

use core::net::IpAddr;

/// The prefix that keeps a cookie to the host that set it: a browser takes a `__Host-` cookie only over HTTPS, with
/// `Secure`, `Path=/` and no `Domain`, so no other host, a sibling under the same domain included, can set or
/// replace one.
pub const HOST_PREFIX: &str = "__Host-";

/// The name Weft's cookie `name` goes by: `__Host-<name>` where it is sent over HTTPS, the name alone over plain
/// HTTP, where a browser refuses the prefix.
pub fn own_cookie(name: &str, https: bool) -> String {
    if https { format!("{HOST_PREFIX}{name}") } else { name.to_owned() }
}

/// The site `host` belongs to, as a browser counts it for cookies: its registrable domain by the Public Suffix
/// List (a top-level domain the list lacks counts as one label), or the host itself where it is an address or a
/// public suffix.
pub fn site(host: &str) -> String {
    let host = bare(host);
    if host.parse::<IpAddr>().is_ok() || host.starts_with('[') {
        return host;
    }
    psl::domain_str(&host).map_or_else(|| host.clone(), str::to_owned)
}

/// Whether `domain` is itself on the Public Suffix List, so that a browser refuses a cookie set for all of it.
pub fn public_suffix(domain: &str) -> bool {
    let domain = bare(domain);
    psl::suffix(domain.as_bytes())
        .is_some_and(|suffix| suffix.is_known() && suffix.as_bytes() == domain.as_bytes())
}

fn bare(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// How far a preview's own cookies reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewSite {
    /// The previews domain is on the Public Suffix List: a browser keeps each preview's cookies to it.
    Kept,
    /// A domain of its own, not on the list: a preview's script can set a cookie every other preview is sent.
    OwnDomain,
    /// The same site as `with`, the apps' domain or the control plane's host: a cookie one sets reaches the other.
    SharedWith(String),
}

impl PreviewSite {
    /// Where previews at `previews` stand, beside the apps' domain and the control plane's host in `others`.
    pub fn of(previews: &str, others: &[&str]) -> Self {
        if public_suffix(previews) {
            return Self::Kept;
        }
        let ours = site(previews);
        match others.iter().find(|other| site(other) == ours) {
            Some(other) => Self::SharedWith(bare(other)),
            None => Self::OwnDomain,
        }
    }

    /// What the control plane says of it as it starts.
    pub fn line(&self, previews: &str) -> String {
        let previews = bare(previews);
        match self {
            Self::Kept => {
                format!("previews at {previews}, a public suffix: each preview's cookies stay its own")
            }
            Self::OwnDomain => format!(
                "previews at {previews}, a domain of their own; until it is on the Public Suffix List, one preview's \
                 script can set cookies the others are sent (Weft's own cookies stay with their hosts)"
            ),
            Self::SharedWith(other) => format!(
                "previews at {previews} share a site with {other}, so a preview's script can set cookies {other} is \
                 sent, and the other way round (Weft's own cookies stay with their hosts): give previews a domain of \
                 their own with WEFT_PREVIEWS_DOMAIN"
            ),
        }
    }
}

#[cfg(test)]
#[path = "cookie_site_tests.rs"]
mod tests;

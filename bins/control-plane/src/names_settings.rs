//! Where Weft's names are published (decision 0050), from the control plane's environment: answered by the
//! control plane itself, or put in the operator's Cloudflare zones, Route 53 hosted zones or DigitalOcean
//! domains (decision 0195). One place only.

use std::net::SocketAddr;
use std::time::Duration;

use weft_adapter_route53::Credentials;

/// Where Weft's names are published, and whether private addresses are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub publisher: Publisher,
    /// Whether servers at private addresses get names (`WEFT_DNS_PRIVATE_ADDRESSES=1`: a network of the
    /// operator's own, or a test on one machine). Off, only public addresses are published.
    pub private: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Publisher {
    /// The control plane answers DNS for Weft's domains itself.
    Answer {
        /// Where, over UDP and TCP (`WEFT_DNS_LISTEN`; port 53 on a server the domains' NS records name).
        listen: SocketAddr,
        /// The names its NS records give (`WEFT_DNS_NAMESERVERS`, comma-separated): the host of
        /// `WEFT_PUBLIC_URL` by default. A name inside Weft's own domains is refused: its address would have to
        /// live in the zone.
        nameservers: Vec<String>,
    },
    /// In the operator's Cloudflare zones (`WEFT_CLOUDFLARE_TOKEN`, a token with Zone → DNS → Edit on them),
    /// through Cloudflare's API or the one `WEFT_CLOUDFLARE_API_URL` names.
    Cloudflare { token: String, api: String },
    /// In the operator's Route 53 hosted zones (`WEFT_ROUTE53_ACCESS_KEY_ID` and
    /// `WEFT_ROUTE53_SECRET_ACCESS_KEY`, with `WEFT_ROUTE53_SESSION_TOKEN` for a temporary key), through Route
    /// 53's API or the one `WEFT_ROUTE53_API_URL` names.
    Route53 { credentials: Credentials, api: String },
    /// In the operator's DigitalOcean domains (`WEFT_DIGITALOCEAN_DNS_TOKEN`, a token with domain:read, domain:create
    /// and domain:delete on them), through DigitalOcean's API or the one `WEFT_DIGITALOCEAN_DNS_API_URL` names
    /// (decision 0195).
    DigitalOcean { token: String, api: String },
}

impl std::fmt::Debug for Publisher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Answer { listen, nameservers } => {
                f.debug_struct("Answer").field("listen", listen).field("nameservers", nameservers).finish()
            }
            Self::Cloudflare { api, .. } => {
                f.debug_struct("Cloudflare").field("api", api).finish_non_exhaustive()
            }
            // Credentials show their key id alone.
            Self::Route53 { credentials, api } => {
                f.debug_struct("Route53").field("credentials", credentials).field("api", api).finish()
            }
            Self::DigitalOcean { api, .. } => {
                f.debug_struct("DigitalOcean").field("api", api).finish_non_exhaustive()
            }
        }
    }
}

/// The least time between passes through Cloudflare's API. Each pass lists the zone once, 5,000 records a call;
/// Cloudflare allows 1,200 calls in five minutes, and a pass every two seconds makes 150 with room for every change. A
/// larger zone's passes are further apart, through any provider: listing takes half its allowance at most
/// (`weft_ports::Allowance`, which each says for itself).
pub const CLOUDFLARE_SETTLE: Duration = Duration::from_secs(2);

/// The same through Route 53's, which takes five calls a second for a whole AWS account, other tools' included.
pub const ROUTE53_SETTLE: Duration = Duration::from_secs(5);

/// The same through DigitalOcean's Domains API, which takes 5,000 calls an hour for a token and lists 200 records a
/// call: passes are further apart once Weft has more than a page there, a hundred names or so.
pub const DIGITALOCEAN_SETTLE: Duration = Duration::from_secs(2);

impl Settings {
    /// Reads `WEFT_DNS_LISTEN` (with `WEFT_DNS_NAMESERVERS`), `WEFT_CLOUDFLARE_TOKEN` (with
    /// `WEFT_CLOUDFLARE_API_URL`), `WEFT_ROUTE53_*` or `WEFT_DIGITALOCEAN_DNS_TOKEN`, and
    /// `WEFT_DNS_PRIVATE_ADDRESSES`: `None` when names are published nowhere.
    pub fn from_env(get: impl Fn(&str) -> Option<String>, public_url: &str) -> Result<Option<Self>, String> {
        let set = |key: &str| get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let route53 = ["WEFT_ROUTE53_ACCESS_KEY_ID", "WEFT_ROUTE53_SECRET_ACCESS_KEY"]
            .iter()
            .any(|key| set(key).is_some());
        let chosen: Vec<&str> = [
            ("WEFT_DNS_LISTEN", set("WEFT_DNS_LISTEN").is_some()),
            ("WEFT_CLOUDFLARE_TOKEN", set("WEFT_CLOUDFLARE_TOKEN").is_some()),
            ("WEFT_ROUTE53_ACCESS_KEY_ID", route53),
            ("WEFT_DIGITALOCEAN_DNS_TOKEN", set("WEFT_DIGITALOCEAN_DNS_TOKEN").is_some()),
        ]
        .into_iter()
        .filter_map(|(key, chosen)| chosen.then_some(key))
        .collect();
        let publisher = match chosen.as_slice() {
            [] => return Ok(None),
            ["WEFT_DNS_LISTEN"] => answer(&set, public_url)?,
            ["WEFT_CLOUDFLARE_TOKEN"] => Publisher::Cloudflare {
                token: set("WEFT_CLOUDFLARE_TOKEN").unwrap_or_default(),
                api: api(&set, "WEFT_CLOUDFLARE_API_URL", weft_adapter_cloudflare::API)?,
            },
            ["WEFT_ROUTE53_ACCESS_KEY_ID"] => route_53(&set)?,
            ["WEFT_DIGITALOCEAN_DNS_TOKEN"] => Publisher::DigitalOcean {
                token: set("WEFT_DIGITALOCEAN_DNS_TOKEN").unwrap_or_default(),
                api: api(&set, "WEFT_DIGITALOCEAN_DNS_API_URL", weft_adapter_digitalocean_dns::API)?,
            },
            _ => {
                let (all, last) = chosen.split_at(chosen.len() - 1);
                let both = if all.len() == 1 { "both" } else { "all" };
                return Err(format!(
                    "{} and {} are {both} set: Weft's names are published in one place, so keep one",
                    all.join(", "),
                    last.join("")
                ));
            }
        };
        let private = private_addresses(&get)?;
        Ok(Some(Self { publisher, private }))
    }

    /// The least time between two passes: none when the control plane answers itself, and a provider's own when
    /// its API does, so a burst of changes cannot run it out of calls.
    pub fn settle(&self) -> Duration {
        match self.publisher {
            Publisher::Answer { .. } => Duration::ZERO,
            Publisher::Cloudflare { .. } => CLOUDFLARE_SETTLE,
            Publisher::Route53 { .. } => ROUTE53_SETTLE,
            Publisher::DigitalOcean { .. } => DIGITALOCEAN_SETTLE,
        }
    }
}

fn answer(set: &impl Fn(&str) -> Option<String>, public_url: &str) -> Result<Publisher, String> {
    let listen = set("WEFT_DNS_LISTEN").unwrap_or_default();
    let listen = listen
        .parse()
        .map_err(|_| format!("WEFT_DNS_LISTEN is an address and port, like 0.0.0.0:53, not `{listen}`"))?;
    let nameservers = match set("WEFT_DNS_NAMESERVERS") {
        Some(names) => names.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect(),
        None => vec![host(public_url).ok_or_else(|| {
            format!("WEFT_DNS_NAMESERVERS is not set, and WEFT_PUBLIC_URL ({public_url}) names no host")
        })?],
    };
    Ok(Publisher::Answer { listen, nameservers })
}

fn route_53(set: &impl Fn(&str) -> Option<String>) -> Result<Publisher, String> {
    let (Some(access_key_id), Some(secret_access_key)) =
        (set("WEFT_ROUTE53_ACCESS_KEY_ID"), set("WEFT_ROUTE53_SECRET_ACCESS_KEY"))
    else {
        return Err("WEFT_ROUTE53_ACCESS_KEY_ID and WEFT_ROUTE53_SECRET_ACCESS_KEY go together".to_owned());
    };
    let api = api(set, "WEFT_ROUTE53_API_URL", weft_adapter_route53::API)?;
    let rest = api.split_once("://").map_or("", |(_, rest)| rest);
    if rest.contains('/') {
        return Err(format!(
            "WEFT_ROUTE53_API_URL is a scheme and a host, like {}, not `{api}`",
            weft_adapter_route53::API
        ));
    }
    let session_token = set("WEFT_ROUTE53_SESSION_TOKEN");
    Ok(Publisher::Route53 {
        credentials: Credentials { access_key_id, secret_access_key, session_token },
        api,
    })
}

/// The API URL `key` names, or `default`.
fn api(set: &impl Fn(&str) -> Option<String>, key: &str, default: &str) -> Result<String, String> {
    let api = set(key).unwrap_or_else(|| default.to_owned());
    match api.starts_with("https://") || api.starts_with("http://") {
        true => Ok(api.trim_end_matches('/').to_owned()),
        false => Err(format!("{key} is a URL, like {default}, not `{api}`")),
    }
}

/// The host of `url`, with no port, user or path.
pub(crate) fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => authority.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_owned())
}

/// Whether private addresses are published (`WEFT_DNS_PRIVATE_ADDRESSES`, 1 or 0): read on its own too, by what checks
/// custom domains (decision 0098), which connects to a private address of production's only when they are.
pub(crate) fn private_addresses(get: &impl Fn(&str) -> Option<String>) -> Result<bool, String> {
    match get("WEFT_DNS_PRIVATE_ADDRESSES").as_deref().map(str::trim) {
        None | Some("" | "0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(other) => Err(format!("WEFT_DNS_PRIVATE_ADDRESSES is 1 or 0, not `{other}`")),
    }
}

#[cfg(test)]
#[path = "names_settings_tests.rs"]
mod tests;

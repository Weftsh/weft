//! Where a custom domain stands, as a visitor's browser finds it (decision 0098): whether DNS has a record for it,
//! whether that points at production or somewhere else (named, Vercel by its own names and address), and, where it
//! points at production, whether HTTPS answers there with a certificate valid for it. A domain Cloudflare proxies
//! (decision 0102) resolves to Cloudflare, which Weft cannot see past: it is said to be through Cloudflare, and
//! production's own certificate for it, which Cloudflare's Full (strict) mode needs, is what is asked.

use std::collections::BTreeSet;
use std::fmt;

// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::IpAddr;

/// What DNS said of a domain.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resolved {
    /// The names it is an alias of, in the order DNS followed them: the one its own CNAME names first.
    pub aliases: Vec<String>,
    /// The addresses at the end of those aliases, or its own.
    pub addresses: Vec<IpAddr>,
}

/// Where a domain points, by what DNS said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pointing {
    /// DNS has no record for it.
    Nowhere,
    /// Somewhere other than production, named as `DomainStatus::Elsewhere` names it.
    Elsewhere(String),
    /// At production: these addresses of production's are where a browser would reach it, none while production
    /// runs nowhere.
    Production(Vec<IpAddr>),
    /// At Cloudflare's addresses alone: Cloudflare passes requests on to wherever its record names, which Weft cannot
    /// see. These are production's addresses, where Cloudflare would reach it, none while it runs nowhere.
    Cloudflare(Vec<IpAddr>),
}

/// Where `resolved` points, for a production whose own name is `host` and which is reached at `reached` (its
/// servers' addresses, or the team's edge address). It points at production when one of the names it is an alias of
/// is production's own, or one of its addresses is one production is reached at; at Cloudflare when every address it
/// has is Cloudflare's.
pub fn pointing(resolved: &Resolved, host: &str, reached: &BTreeSet<IpAddr>) -> Pointing {
    let named = |alias: &String| same_name(alias, host);
    if resolved.aliases.iter().any(named) {
        return Pointing::Production(reached.iter().copied().collect());
    }
    let ours: Vec<IpAddr> = resolved.addresses.iter().copied().filter(|a| reached.contains(a)).collect();
    if !ours.is_empty() {
        return Pointing::Production(ours);
    }
    if !resolved.addresses.is_empty()
        && resolved.addresses.iter().all(|a| crate::cloudflare::is_cloudflare(*a))
    {
        return Pointing::Cloudflare(reached.iter().copied().collect());
    }
    if resolved.aliases.is_empty() && resolved.addresses.is_empty() {
        return Pointing::Nowhere;
    }
    Pointing::Elsewhere(elsewhere(resolved))
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim_end_matches('.').eq_ignore_ascii_case(b.trim_end_matches('.'))
}

/// "Vercel (cname.vercel-dns.com)", "shop.netlify.app" or "203.0.113.9, 203.0.113.10": what a domain that does not
/// point at production points at, as its owner set it.
fn elsewhere(resolved: &Resolved) -> String {
    let first = resolved.aliases.first().map(|alias| alias.trim_end_matches('.').to_ascii_lowercase());
    let addresses = || resolved.addresses.iter().map(IpAddr::to_string).collect::<Vec<_>>().join(", ");
    let shown = first.unwrap_or_else(addresses);
    let at_vercel = resolved.aliases.iter().any(|alias| vercel_name(alias))
        || resolved.addresses.iter().any(|address| VERCEL_ADDRESSES.contains(&address.to_string().as_str()));
    if at_vercel { format!("Vercel ({shown})") } else { shown }
}

/// The addresses Vercel asks a zone's own name to point at: its long-standing one, and the one it has shown since
/// 2025.
const VERCEL_ADDRESSES: [&str; 2] = ["76.76.21.21", "216.198.79.1"];

/// Vercel's names for a domain's CNAME: `cname.vercel-dns.com`, and the per-project names under
/// `vercel-dns-<n>.com` it gives since.
fn vercel_name(alias: &str) -> bool {
    let alias = alias.trim_end_matches('.').to_ascii_lowercase();
    let registrable = alias.rsplit('.').take(2).collect::<Vec<_>>();
    match registrable.as_slice() {
        ["com", second] => {
            *second == "vercel-dns"
                || second.strip_prefix("vercel-dns-").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        }
        _ => false,
    }
}

/// Whether a public authority could ever issue a certificate for `host`: names reserved for tests and local networks
/// (decision 0018), and addresses, cannot have one, so the router serves them over HTTP.
pub fn can_have_public_certificate(host: &str) -> bool {
    const RESERVED: [&str; 6] = [".localhost", ".local", ".internal", ".invalid", ".test", ".example"];
    host.contains('.')
        && !RESERVED.iter().any(|suffix| host.ends_with(suffix))
        && host.parse::<IpAddr>().is_err()
        && !host.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// Where a custom domain stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainStatus {
    /// DNS has no record for it: the record shown is still to be made.
    Waiting,
    /// It points somewhere else, at `at`: the record shown goes in its place.
    Elsewhere { at: String },
    /// It points at production, and HTTPS does not answer there yet with a certificate valid for it, for `why`.
    Certificate { why: String },
    /// It points at production, and HTTPS answered with a certificate valid for it.
    Live,
    /// It points at production under a name no public authority issues certificates for, served over HTTP.
    Http,
    /// DNS gave no answer either way, for `why`.
    Unchecked { why: String },
    /// It resolves to Cloudflare, which Weft cannot see past; production serves a certificate valid for it, or does
    /// not, for `why`.
    Cloudflare { why: Option<String> },
}

impl DomainStatus {
    /// Its word on the wire and in tables.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Elsewhere { .. } => "elsewhere",
            Self::Certificate { .. } => "certificate",
            Self::Live => "live",
            Self::Http => "http",
            Self::Unchecked { .. } => "unchecked",
            Self::Cloudflare { .. } => "cloudflare",
        }
    }

    /// With `trouble`, what a router of production's says keeps the certificate away (decision 0210), in place of what
    /// the control plane's own look at HTTPS found: only where the certificate is what is missing. The reason any other
    /// status gives is not about the certificate, as `Elsewhere`'s says where the domain points.
    #[must_use]
    pub fn explained_by(self, trouble: Option<&str>) -> Self {
        let Some(why) = trouble.map(str::to_owned) else { return self };
        match self {
            Self::Certificate { .. } => Self::Certificate { why },
            Self::Cloudflare { why: Some(_) } => Self::Cloudflare { why: Some(why) },
            as_it_was @ (Self::Waiting
            | Self::Elsewhere { .. }
            | Self::Live
            | Self::Http
            | Self::Unchecked { .. }
            | Self::Cloudflare { why: None }) => as_it_was,
        }
    }

    /// What it means for the domain's owner, in a sentence.
    pub fn said(&self) -> String {
        match self {
            Self::Waiting => "DNS has no record for it yet: make the record shown.".to_owned(),
            Self::Elsewhere { at } => format!("It points at {at}: change it to the record shown."),
            Self::Certificate { why } => {
                format!("It points at production; its certificate is not served yet ({why}).")
            }
            Self::Live => "Live: it points at production, with a valid certificate.".to_owned(),
            Self::Http => {
                "Live over HTTP: it points at production, and no public authority issues certificates for its name."
                    .to_owned()
            }
            Self::Unchecked { why } => format!("Not checked: DNS did not answer ({why})."),
            Self::Cloudflare { why: None } => "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see \
                 past, and production serves a valid certificate for it, as Cloudflare's Full (strict) mode needs."
                .to_owned(),
            Self::Cloudflare { why: Some(why) } => format!(
                "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves no \
                 certificate for it yet ({why}): Cloudflare's Full (strict) mode needs one, so turn the proxy off \
                 until it is live."
            ),
        }
    }

    /// Why, where it says: what it points at, or what HTTPS or DNS answered.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Elsewhere { at } => Some(at),
            Self::Certificate { why } | Self::Unchecked { why } => Some(why),
            Self::Cloudflare { why } => why.as_deref(),
            Self::Waiting | Self::Live | Self::Http => None,
        }
    }

    /// The status a word and its detail name, as `word` and `detail` give them; `None` for a word it does not know.
    pub fn from_word(word: &str, detail: Option<&str>) -> Option<Self> {
        let given = detail.filter(|why| !why.is_empty()).map(str::to_owned);
        let detail = || detail.unwrap_or_default().to_owned();
        Some(match word {
            "waiting" => Self::Waiting,
            "elsewhere" => Self::Elsewhere { at: detail() },
            "certificate" => Self::Certificate { why: detail() },
            "live" => Self::Live,
            "http" => Self::Http,
            "unchecked" => Self::Unchecked { why: detail() },
            "cloudflare" => Self::Cloudflare { why: given },
            _ => return None,
        })
    }
}

impl fmt::Display for DomainStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// Which of production's addresses `pointing` at it may be asked over HTTPS: public ones, and private ones only where
/// the operator publishes private addresses (decision 0050); or why none may.
pub fn to_ask(addresses: &[IpAddr], private_published: bool) -> Result<IpAddr, String> {
    let first = addresses.first().ok_or_else(|| "production runs on no server yet".to_owned())?;
    addresses.iter().copied().find(|a| private_published || crate::is_public(*a)).ok_or_else(|| {
        format!("it points at {first}, a private address, which the control plane does not connect to")
    })
}

#[cfg(test)]
#[path = "domain_status_tests.rs"]
mod tests;

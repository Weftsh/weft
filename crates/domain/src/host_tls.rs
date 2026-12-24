//! What a server's router says of each host's certificate (decision 0210): when the one serving it runs out, and what
//! stands between it and its next one, a wait for DNS or the authority's refusal.
//!
//! The word comes from a customer's server into a database every team shares, and is read back with every list of
//! servers, so it is held to a size as it is taken and again as it is read: `ServerTls` holds no more than
//! `MAX_TLS_HOSTS` hosts, and `HostTls` no longer a text or list than its own limits, whoever wrote them.

use core::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::custom_domain::is_hostname;
use crate::text::kept_chars;
use crate::time::Timestamp;

/// The most hosts one server's word is kept of, those with something wrong first.
pub const MAX_TLS_HOSTS: usize = 1000;
/// The most characters of why a host waits or was refused.
pub const MAX_TLS_DETAIL: usize = 500;
/// The most addresses kept of those DNS gives a host, and of those its server is reached at.
pub const MAX_TLS_ADDRESSES: usize = 16;

/// One host's standing as it is sent and stored: nothing in it is checked, so nothing reads it but `HostTls::held`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidTls {
    pub host: String,
    /// `active`, `waiting_dns`, or `refused`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_after: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failures: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expected: Vec<String>,
}

/// One host's standing, held to what the control plane keeps of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostTls {
    host: String,
    /// When the certificate it was last served with runs out; `None` for a host that has had none.
    until: Option<Timestamp>,
    trouble: Option<TlsTrouble>,
}

/// What stands between a host and its next certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsTrouble {
    pub why: TlsWhy,
    pub detail: String,
    /// When its router tries again.
    pub retry_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsWhy {
    /// DNS does not lead here: the addresses it gives, and those the server is reached at.
    WaitingDns { observed: Vec<IpAddr>, expected: Vec<IpAddr> },
    /// The authority refused it, so many times in a row.
    Refused { failures: u32 },
    /// Nothing but its own server, which serves the certificate it has from memory and could not write it down.
    Unkept,
}

impl HostTls {
    /// `said`, each text and list in it cut to its limit; `None` for a host that is no host's name, and for a state
    /// that is not one.
    pub fn held(said: SaidTls) -> Option<Self> {
        if !is_hostname(&said.host) {
            return None;
        }
        let addresses = |said: &[String]| -> Vec<IpAddr> {
            said.iter().filter_map(|address| address.parse().ok()).take(MAX_TLS_ADDRESSES).collect()
        };
        let (observed, expected) = (addresses(&said.observed), addresses(&said.expected));
        let by_dns = !observed.is_empty() || !expected.is_empty();
        let waiting = TlsWhy::WaitingDns { observed, expected };
        let refused = TlsWhy::Refused { failures: said.failures.unwrap_or(1) };
        let (until, why) = match said.state.as_str() {
            // An active certificate says why the next one is not here in the fields that wait or refusal has.
            "active" if said.failures.is_some() => (Some(said.not_after?), Some(refused)),
            "active" if by_dns => (Some(said.not_after?), Some(waiting)),
            "active" => {
                let unkept = said.detail.as_ref().is_some_and(|detail| !detail.is_empty());
                (Some(said.not_after?), unkept.then_some(TlsWhy::Unkept))
            }
            "waiting_dns" => (None, Some(waiting)),
            "refused" => (None, Some(refused)),
            _ => return None,
        };
        let trouble = why.map(|why| TlsTrouble {
            why,
            detail: kept_chars(&said.detail.unwrap_or_default(), MAX_TLS_DETAIL).chars().map(shown).collect(),
            retry_at: said.retry_at.map(Timestamp::from_millis),
        });
        Some(Self { host: said.host, until: until.map(Timestamp::from_millis), trouble })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// Whether a certificate in force serves it at `now`: one that has run out does not, whatever its router last said.
    pub fn serves(&self, now: Timestamp) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    /// When the certificate it was last served with runs out; `None` for a host that has had none.
    pub const fn until(&self) -> Option<Timestamp> {
        self.until
    }

    /// What is said of it at `now`, for a person: `active` only while a certificate in force serves it.
    pub fn said_at(self, now: Timestamp) -> SaidTls {
        let state = match &self.trouble {
            _ if self.serves(now) => "active",
            Some(trouble) => trouble.why.as_str(),
            None => "expired",
        };
        SaidTls { state: state.to_owned(), ..SaidTls::from(self) }
    }

    /// What stands between it and its next certificate, for diagnose and domain status.
    pub const fn trouble(&self) -> Option<&TlsTrouble> {
        self.trouble.as_ref()
    }
}

/// `c` as it is kept: a space for one that does something to a terminal or a page rather than showing on it, a control
/// character or one that turns the text around it the other way (a server's words are printed and drawn as they are).
fn shown(c: char) -> char {
    match c {
        c if c.is_control() => ' ',
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
        c => c,
    }
}

impl TlsWhy {
    const fn as_str(&self) -> &'static str {
        match self {
            Self::WaitingDns { .. } => "waiting_dns",
            Self::Refused { .. } => "refused",
            Self::Unkept => "expired",
        }
    }
}

impl From<HostTls> for SaidTls {
    fn from(host: HostTls) -> Self {
        let mut said = Self { host: host.host, ..Self::default() };
        if let Some(trouble) = host.trouble {
            said.detail = Some(trouble.detail).filter(|detail| !detail.is_empty());
            said.retry_at = trouble.retry_at.map(Timestamp::as_millis);
            let words = |addresses: Vec<IpAddr>| addresses.iter().map(ToString::to_string).collect();
            trouble.why.as_str().clone_into(&mut said.state);
            match trouble.why {
                TlsWhy::WaitingDns { observed, expected } => {
                    said.observed = words(observed);
                    said.expected = words(expected);
                }
                TlsWhy::Refused { failures } => said.failures = Some(failures),
                TlsWhy::Unkept => {}
            }
        }
        if let Some(until) = host.until {
            "active".clone_into(&mut said.state);
            said.not_after = Some(until.as_millis());
        }
        said
    }
}

/// Everything one server said of its hosts, by host, held to `MAX_TLS_HOSTS`: read from what is stored as from what
/// is sent, so no row brings more.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<SaidTls>", into = "Vec<SaidTls>")]
pub struct ServerTls(Vec<HostTls>);

impl ServerTls {
    /// The hosts of `said` that are kept, those with something wrong before those with nothing to say.
    pub fn held(said: impl IntoIterator<Item = SaidTls>) -> Self {
        let mut hosts: Vec<HostTls> = said.into_iter().filter_map(HostTls::held).collect();
        hosts.sort_by_key(|host| host.trouble.is_none());
        hosts.truncate(MAX_TLS_HOSTS);
        hosts.sort_by(|a, b| a.host.cmp(&b.host));
        Self(hosts)
    }

    pub fn iter(&self) -> impl Iterator<Item = &HostTls> {
        self.0.iter()
    }

    /// Whether `name` waits for DNS, which gave its server no address: it has no record, or the lookup failed.
    pub fn finds_no_address(&self, name: &str) -> bool {
        self.iter().filter(|host| host.host == name).any(|host| {
            matches!(host.trouble(), Some(TlsTrouble { why: TlsWhy::WaitingDns { observed, .. }, .. }) if observed.is_empty())
        })
    }

    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl IntoIterator for ServerTls {
    type Item = HostTls;
    type IntoIter = std::vec::IntoIter<HostTls>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl From<Vec<SaidTls>> for ServerTls {
    fn from(said: Vec<SaidTls>) -> Self {
        Self::held(said)
    }
}

impl From<ServerTls> for Vec<SaidTls> {
    fn from(tls: ServerTls) -> Self {
        tls.0.into_iter().map(SaidTls::from).collect()
    }
}

#[cfg(test)]
#[path = "host_tls_tests.rs"]
mod tests;

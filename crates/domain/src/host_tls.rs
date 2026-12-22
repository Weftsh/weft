//! What a server's router says of each host's certificate (decision 0210): when the one serving it runs out, and what
//! stands between it and its next one, a wait for DNS or the authority's refusal.
//!
//! The word comes from a customer's server into a database every team shares, and is read back with every list of
//! servers, so it is held to a size as it is taken and again as it is read: `ServerTls` holds no more than
//! `MAX_TLS_HOSTS` hosts, and `HostTls` no longer a text or list than its own limits, whoever wrote them.

use core::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::text::kept_chars;
use crate::time::Timestamp;

/// The most hosts one server's word is kept of, those with something wrong first.
pub const MAX_TLS_HOSTS: usize = 1000;
/// The most characters of why a host waits or was refused.
pub const MAX_TLS_DETAIL: usize = 500;
/// The most addresses kept of those DNS gives a host, and of those its server is reached at.
pub const MAX_TLS_ADDRESSES: usize = 16;
/// The longest name DNS has.
const MAX_HOST: usize = 253;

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
    /// When the certificate serving it runs out; `None` while none serves it.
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
}

impl HostTls {
    /// `said`, each text and list in it cut to its limit; `None` for a host longer than a name can be or with a NUL in
    /// it, and for a state that is not one.
    pub fn held(said: SaidTls) -> Option<Self> {
        if said.host.is_empty() || said.host.len() > MAX_HOST || said.host.contains('\0') {
            return None;
        }
        let addresses = |said: &[String]| -> Vec<IpAddr> {
            said.iter().filter_map(|address| address.parse().ok()).take(MAX_TLS_ADDRESSES).collect()
        };
        let waiting = || TlsWhy::WaitingDns {
            observed: addresses(&said.observed),
            expected: addresses(&said.expected),
        };
        let refused = || TlsWhy::Refused { failures: said.failures.unwrap_or(1) };
        let (until, why) = match said.state.as_str() {
            "active" => (Some(said.not_after?), None),
            "waiting_dns" => (None, Some(waiting())),
            "refused" => (None, Some(refused())),
            _ => return None,
        };
        let trouble = why.map(|why| TlsTrouble {
            why,
            detail: kept_chars(&said.detail.unwrap_or_default(), MAX_TLS_DETAIL),
            retry_at: said.retry_at.map(Timestamp::from_millis),
        });
        Some(Self { host: said.host, until: until.map(Timestamp::from_millis), trouble })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// When the certificate serving it runs out; `None` while none serves it.
    pub const fn until(&self) -> Option<Timestamp> {
        self.until
    }

    /// What stands between it and its next certificate, for diagnose and domain status.
    pub const fn trouble(&self) -> Option<&TlsTrouble> {
        self.trouble.as_ref()
    }
}

impl From<HostTls> for SaidTls {
    fn from(host: HostTls) -> Self {
        let mut said = Self { host: host.host, ..Self::default() };
        if let Some(trouble) = host.trouble {
            said.detail = Some(trouble.detail).filter(|detail| !detail.is_empty());
            said.retry_at = trouble.retry_at.map(Timestamp::as_millis);
            let words = |addresses: Vec<IpAddr>| addresses.iter().map(ToString::to_string).collect();
            match trouble.why {
                TlsWhy::WaitingDns { observed, expected } => {
                    "waiting_dns".clone_into(&mut said.state);
                    said.observed = words(observed);
                    said.expected = words(expected);
                }
                TlsWhy::Refused { failures } => {
                    "refused".clone_into(&mut said.state);
                    said.failures = Some(failures);
                }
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

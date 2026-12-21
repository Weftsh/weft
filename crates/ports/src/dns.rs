//! Where Weft's own names are published in DNS (decision 0050): by the control plane answering for its
//! domains itself, or through a DNS provider's API. A publisher holds only the records Weft gave it; anything
//! else in the same zone is its owner's, and stays as it is.

use std::collections::BTreeSet;
use std::future::Future;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::{Challenges, Zone};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DnsError {
    /// The provider said no: its token lacks a permission, or the zone is not there. Says which.
    #[error("the DNS provider refused: {0}")]
    Refused(String),
    #[error("DNS is unavailable right now: {0}")]
    Unavailable(String),
}

/// Weft's records in DNS, by name (lowercase, with no final dot).
///
/// - `published` lists the records Weft published, never one someone else put in the same zone. A name a change was cut
///   off at is listed with the addresses it has, or none, for as long as anything of Weft's is there: so the next pass
///   finishes it, or removes it.
/// - `publish` points `name` at exactly `addresses` (an A record for each IPv4 address, an AAAA record for
///   each IPv6 one, each kept by resolvers for `RECORD_TTL_SECONDS`), in place of what Weft had published for
///   it. With no addresses it removes Weft's records for the name. Publishing what is published changes
///   nothing, and removing a name never published is no error.
///
/// And the values of ACME's DNS-01 challenges (decision 0101), apart from the names of apps:
///
/// - `challenges` lists the TXT values Weft published at each challenge name, never a TXT record of anyone
///   else's.
/// - `add_challenge` publishes `value` at `name` beside the values there already; `remove_challenge` takes that
///   one value away and leaves the others. Adding a value that is there, or removing one that is not, changes
///   nothing. Each refuses a name that is not a challenge name (`weft_domain::is_challenge_name`) under the
///   domains it publishes, and a value that is not a challenge's (`weft_domain::is_challenge_value`).
pub trait Dns: Send + Sync {
    fn published(&self) -> impl Future<Output = Result<Zone, DnsError>> + Send;

    fn publish(
        &self,
        name: &str,
        addresses: &BTreeSet<IpAddr>,
    ) -> impl Future<Output = Result<(), DnsError>> + Send;

    fn challenges(&self) -> impl Future<Output = Result<Challenges, DnsError>> + Send;

    fn add_challenge(&self, name: &str, value: &str) -> impl Future<Output = Result<(), DnsError>> + Send;

    fn remove_challenge(&self, name: &str, value: &str) -> impl Future<Output = Result<(), DnsError>> + Send;
}

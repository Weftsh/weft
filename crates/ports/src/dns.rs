//! Where Weft's own names are published in DNS (decision 0050): by the control plane answering for its
//! domains itself, or through a DNS provider's API. A publisher holds only the records Weft gave it; anything
//! else in the same zone is its owner's, and stays as it is.

use std::collections::BTreeSet;
use std::future::Future;
use std::time::Duration;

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
    /// The provider has taken as many calls as it takes for now. One more before `wait` is over is one more refused.
    #[error("the DNS provider takes no more calls for now: {said}")]
    Limited {
        said: String,
        /// How long it said to wait, when it said.
        wait: Option<Duration>,
    },
}

impl DnsError {
    /// `Limited`, as `said`, with the wait an HTTP `Retry-After` in seconds asks for.
    pub fn limited(said: String, retry_after: Option<&str>) -> Self {
        let wait = retry_after.and_then(|seconds| seconds.trim().parse().ok()).map(Duration::from_secs);
        Self::Limited { said, wait }
    }
}

/// What Weft has in DNS, as one listing found it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DnsListing {
    pub names: Zone,
    pub challenges: Challenges,
    /// The calls to the provider's API it took, by which whoever lists again and again keeps to its [`Allowance`].
    pub calls: u32,
}

/// How often a provider lets its API be called, as its documentation says: `calls` within any `within`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowance {
    pub calls: u32,
    pub within: Duration,
}

impl Allowance {
    /// How long to leave after a listing that took `calls` calls before the next, so that listing again and again takes
    /// half of what the provider allows and no more. The other half is for what changes, and for the operator's own
    /// tools on the same account.
    #[must_use]
    pub fn between(self, calls: u32) -> Duration {
        self.within.saturating_mul(calls.saturating_mul(2)) / self.calls.max(1)
    }
}

/// Weft's records in DNS, by name (lowercase, with no final dot).
///
/// - `listed` lists the records Weft published, read afresh at each call: the zone belongs to others too, and to other
///   control planes. `published` is the names of apps in it, never a record someone else put in the same zone. A name a
///   change was cut off at is listed with the addresses it has, or none, for as long as anything of Weft's is there: so
///   the next pass finishes it, or removes it.
/// - `publish` points `name` at exactly `addresses` (an A record for each IPv4 address, an AAAA record for
///   each IPv6 one, each kept by resolvers for `RECORD_TTL_SECONDS`), in place of what Weft had published for
///   it. With no addresses it removes Weft's records for the name. Publishing what is published changes
///   nothing, and removing a name never published is no error.
///
/// And the values of ACME's DNS-01 challenges (decision 0101), apart from the names of apps:
///
/// - `challenges` is the TXT values Weft published at each challenge name, never a TXT record of anyone else's, out of
///   the same listing: a zone is listed once for both, never once for each.
/// - `add_challenge` publishes `value` at `name` beside the values there already; `remove_challenge` takes that
///   one value away and leaves the others. Adding a value that is there, or removing one that is not, changes
///   nothing. Each refuses a name that is not a challenge name (`weft_domain::is_challenge_name`) under the
///   domains it publishes, and a value that is not a challenge's (`weft_domain::is_challenge_value`).
pub trait Dns: Send + Sync {
    /// What its provider allows, or none where no provider is called. Said by every publisher, since a control plane
    /// lists what is published again and again.
    const ALLOWANCE: Option<Allowance>;

    fn listed(&self) -> impl Future<Output = Result<DnsListing, DnsError>> + Send;

    fn published(&self) -> impl Future<Output = Result<Zone, DnsError>> + Send {
        async { Ok(self.listed().await?.names) }
    }

    fn challenges(&self) -> impl Future<Output = Result<Challenges, DnsError>> + Send {
        async { Ok(self.listed().await?.challenges) }
    }

    fn publish(
        &self,
        name: &str,
        addresses: &BTreeSet<IpAddr>,
    ) -> impl Future<Output = Result<(), DnsError>> + Send;

    fn add_challenge(&self, name: &str, value: &str) -> impl Future<Output = Result<(), DnsError>> + Send;

    fn remove_challenge(&self, name: &str, value: &str) -> impl Future<Output = Result<(), DnsError>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_again_and_again_takes_half_of_what_a_provider_allows_at_most() {
        for (calls, within) in [(5_000, 3_600), (1_200, 300), (5, 1)] {
            let allowance = Allowance { calls, within: Duration::from_secs(within) };
            for pages in [1, 2, 7, 60, 5_000] {
                let listings =
                    Duration::from_secs(within).as_secs_f64() / allowance.between(pages).as_secs_f64();
                let taken = listings * f64::from(pages);
                assert!(taken <= f64::from(calls) / 2.0 + 0.01, "{pages} pages each: {taken} of {calls}");
            }
        }
        assert_eq!(Allowance { calls: 5, within: Duration::from_secs(1) }.between(0), Duration::ZERO);
    }

    #[test]
    fn a_wait_is_read_only_from_a_whole_number_of_seconds() {
        let wait = |header| match DnsError::limited("slow down".to_owned(), header) {
            DnsError::Limited { wait, .. } => wait,
            other => panic!("{other:?}"),
        };
        assert_eq!(wait(Some(" 42 ")), Some(Duration::from_secs(42)));
        for unread in [None, Some("soon"), Some("-1"), Some("Mon, 21 Dec 2026 10:00:00 GMT")] {
            assert_eq!(wait(unread), None, "{unread:?}");
        }
    }
}

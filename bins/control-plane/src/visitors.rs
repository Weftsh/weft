//! Who sent a request that names no caller: the visitor, by address. What a route anyone may call is held to a rate by,
//! in the one place a header's word for it is weighed: a visitor writes any `X-Forwarded-For` they like, so it is
//! believed only from a proxy the operator named (`WEFT_TRUSTED_PROXIES`, none unless set), as a router believes it
//! (decision 0056).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::http::{Extensions, HeaderMap};
use tokio::sync::Semaphore;
use weft_domain::{IpNet, RateCounts, RateLimit, Timestamp, client_address, rate_key};

/// How many visitors are counted at once: each a few dozen bytes, whatever a flood of them sends.
const MOST_COUNTED: usize = 10_000;

/// How many files weft.sh's vercel.json checker reads at once, for all visitors together (decision 0211).
const CHECKED_AT_ONCE: usize = 2;

/// Whose request one made in process is: decided where the visitor's own request came in ([`Visitors::address`]), and
/// carried on it as this, which no header can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Visitor(pub(crate) IpAddr);

/// The proxies believed about who a visitor is, and what each visitor may still ask.
#[derive(Debug)]
pub(crate) struct Visitors {
    trusted: Vec<IpNet>,
    counts: Mutex<RateCounts<String>>,
    /// The turns of the files the vercel.json checker reads.
    pub(crate) checks: Arc<Semaphore>,
}

impl Default for Visitors {
    fn default() -> Self {
        Self::behind(Vec::new())
    }
}

impl Visitors {
    /// Visitors named by the `X-Forwarded-For` of a proxy in `trusted`, and otherwise by their own connection.
    pub(crate) fn behind(trusted: Vec<IpNet>) -> Self {
        let checks = Arc::new(Semaphore::new(CHECKED_AT_ONCE));
        Self { trusted, counts: Mutex::new(RateCounts::counting_at_most(MOST_COUNTED)), checks }
    }

    /// Whose request it is: who the request that made it in process said, or whoever is at the other end of the
    /// connection. One with neither is nobody's, and all of those are one.
    pub(crate) fn address(&self, extensions: &Extensions, headers: &HeaderMap) -> IpAddr {
        if let Some(Visitor(address)) = extensions.get() {
            return *address;
        }
        let nobody = IpAddr::from([0, 0, 0, 0]);
        let peer = extensions.get::<ConnectInfo<SocketAddr>>().map_or(nobody, |info| info.0.ip());
        let forwarded: Vec<&str> =
            headers.get_all("x-forwarded-for").iter().filter_map(|value| value.to_str().ok()).collect();
        client_address(peer, &forwarded, &self.trusted)
    }

    /// One request for `what` from `visitor`, who may make `a_minute`: how many more it may make at once, or how many
    /// whole seconds until its next, rounded up, as one asked a moment sooner is refused again. An IPv6 visitor is
    /// counted by its /64, which is what one machine is given.
    pub(crate) fn take(
        &self,
        what: &str,
        Visitor(address): Visitor,
        a_minute: u32,
        now: Timestamp,
    ) -> Result<u32, u64> {
        // None a minute is no limit a rate can say: nobody is let through.
        let limit = RateLimit::new(a_minute, 60).map_err(|_| 60_u64)?;
        let key = format!("{what} {}", rate_key(address));
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        counts.take(key.clone(), &limit, now).map_err(whole_seconds)?;
        Ok(counts.left(&key, &limit, now))
    }
}

fn whole_seconds(wait: Duration) -> u64 {
    u64::try_from(wait.as_millis().div_ceil(1_000)).unwrap_or(u64::MAX).max(1)
}

/// `WEFT_TRUSTED_PROXIES`: the addresses or ranges of the proxies in front of this control plane, split by commas.
pub fn trusted_proxies(get: impl Fn(&str) -> Option<String>) -> Result<Vec<IpNet>, String> {
    let named = get("WEFT_TRUSTED_PROXIES").unwrap_or_default();
    named
        .split(',')
        .map(str::trim)
        .filter(|range| !range.is_empty())
        .map(|range| IpNet::parse(range).map_err(|error| format!("WEFT_TRUSTED_PROXIES: {error}")))
        .collect()
}

/// The line the control plane logs as it starts: whose word it takes for who sent a request. Behind a proxy it was not
/// told of, everybody shares one rate, and nothing else would say why.
pub fn said(proxies: &[IpNet]) -> String {
    if proxies.is_empty() {
        return "who sent a request that names no caller is told by its connection: behind a proxy they are all one, \
                until WEFT_TRUSTED_PROXIES names it"
            .to_owned();
    }
    let named: Vec<String> = proxies.iter().map(ToString::to_string).collect();
    format!("who sent a request is told by the X-Forwarded-For of {}", named.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_as_it_starts_whose_word_it_takes() {
        assert!(said(&[]).contains("until WEFT_TRUSTED_PROXIES names it"));
        let proxies = trusted_proxies(|_| Some("127.0.0.1, 10.0.0.0/8".to_owned())).unwrap();
        assert!(said(&proxies).ends_with("X-Forwarded-For of 127.0.0.1, 10.0.0.0/8"), "{}", said(&proxies));
    }

    fn trusting(proxies: &str) -> Visitors {
        Visitors::behind(trusted_proxies(|_| Some(proxies.to_owned())).unwrap())
    }

    fn from(visitors: &Visitors, peer: &str, forwarded: &[&str]) -> String {
        let mut extensions = Extensions::new();
        extensions.insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 40_000)));
        let mut headers = HeaderMap::new();
        for value in forwarded {
            headers.append("x-forwarded-for", value.parse().unwrap());
        }
        headers.insert("x-real-ip", "198.51.100.99".parse().unwrap());
        visitors.address(&extensions, &headers).to_string()
    }

    #[test]
    fn believes_a_forwarded_address_only_from_a_proxy_the_operator_named() {
        let alone = Visitors::default();
        assert_eq!(from(&alone, "203.0.113.7", &["198.51.100.4"]), "203.0.113.7", "the visitor's own word");
        assert_eq!(
            from(&alone, "127.0.0.1", &["198.51.100.4"]),
            "127.0.0.1",
            "nor this server's, unless named"
        );
        let behind = trusting(" 127.0.0.1, ::1/128 ,");
        assert_eq!(from(&behind, "127.0.0.1", &["198.51.100.4"]), "198.51.100.4");
        assert_eq!(
            from(&behind, "127.0.0.1", &["6.6.6.6, 198.51.100.4"]),
            "198.51.100.4",
            "what the proxy added"
        );
        assert_eq!(from(&behind, "203.0.113.7", &["198.51.100.4"]), "203.0.113.7", "straight to the port");
        assert_eq!(alone.address(&Extensions::new(), &HeaderMap::new()).to_string(), "0.0.0.0");
    }

    #[test]
    fn reads_the_proxies_and_refuses_a_range_it_cannot() {
        assert_eq!(trusted_proxies(|_| None), Ok(Vec::new()), "none unless set");
        let refused = trusted_proxies(|_| Some("10.0.0.0/8,caddy.example".to_owned())).unwrap_err();
        assert!(refused.starts_with("WEFT_TRUSTED_PROXIES: "), "{refused}");
    }

    #[test]
    fn holds_a_visitor_to_a_rate_by_its_address_and_a_v6_one_by_its_network() {
        let visitors = Visitors::default();
        let now = Timestamp::from_millis(1_000_000);
        let ask = |address: &str| visitors.take("/tool", Visitor(address.parse().unwrap()), 3, now);
        assert_eq!([ask("2001:db8::1"), ask("2001:db8::2"), ask("2001:db8::ffff")], [Ok(2), Ok(1), Ok(0)]);
        assert_eq!(ask("2001:db8::3"), Err(20));
        assert_eq!(ask("2001:db8:0:1::3"), Ok(2), "another network");
        assert_eq!(visitors.take("/other", Visitor("2001:db8::1".parse().unwrap()), 3, now), Ok(2));
        assert_eq!(visitors.take("/none", Visitor("2001:db8::1".parse().unwrap()), 0, now), Err(60));
    }

    #[test]
    fn never_says_to_ask_again_in_no_time() {
        let visitors = Visitors::default();
        let ask = |millis: u64| {
            let visitor = Visitor("203.0.113.9".parse().unwrap());
            visitors.take("/tool", visitor, 1, Timestamp::from_millis(1_000_000 + millis))
        };
        assert_eq!(ask(0), Ok(0));
        for early in [1, 500, 999] {
            assert_eq!(ask(60_000 - early), Err(1), "{early} ms early");
        }
        assert_eq!(ask(60_000), Ok(0));
    }
}

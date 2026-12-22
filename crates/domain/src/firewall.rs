//! A project's firewall (decision 0056): addresses blocked, or let in alone, and a rate limit per address, decided
//! by the router before anything else, from the connection's address and never from a header a visitor writes.

use core::net::IpAddr;
use std::time::Duration;

use crate::ip_net::IpNet;
use crate::time::Timestamp;

/// At most this many IP rules a project.
pub const MAX_IP_RULES: usize = 100;
/// A rate limit's bounds: requests in a window, and the window's length.
pub const MAX_LIMIT_REQUESTS: u32 = 1_000_000;
pub const MAX_LIMIT_SECONDS: u64 = 86_400;

/// What a rule does to the addresses it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpAction {
    /// Refused, whatever else allows them.
    Block,
    /// Let in; once any address is, every other is refused.
    Allow,
}

impl IpAction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Allow => "allow",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "block" => Some(Self::Block),
            "allow" => Some(Self::Allow),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpRule {
    pub net: IpNet,
    pub action: IpAction,
}

/// `requests` at once, refilled at one each `per / requests`: an address averages at most `requests` a `per`, and
/// never sends more than `requests` at once (a token bucket, kept as GCRA's one timestamp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    requests: u32,
    per: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FirewallError {
    #[error("a project takes at most {MAX_IP_RULES} IP rules: remove one first")]
    TooManyRules,
    #[error("a rate limit is 1 to {MAX_LIMIT_REQUESTS} requests in 1 to {MAX_LIMIT_SECONDS} seconds")]
    Limit,
    #[error("`{0}` is not on or off")]
    OnOrOff(String),
}

impl RateLimit {
    pub fn new(requests: u32, per_seconds: u64) -> Result<Self, FirewallError> {
        if !(1..=MAX_LIMIT_REQUESTS).contains(&requests) || !(1..=MAX_LIMIT_SECONDS).contains(&per_seconds) {
            return Err(FirewallError::Limit);
        }
        Ok(Self { requests, per: Duration::from_secs(per_seconds) })
    }

    pub const fn requests(&self) -> u32 {
        self.requests
    }

    pub const fn per_seconds(&self) -> u64 {
        self.per.as_secs()
    }

    /// One address's request at `now`, given when its next request was due (`due`, none for an address not seen
    /// or long quiet): when the one after is due, or how long until it may ask again (GCRA, decision 0056).
    pub fn take(&self, due: Option<Timestamp>, now: Timestamp) -> Result<Timestamp, Duration> {
        let each = self.each();
        let burst = self.per.saturating_sub(each);
        let due = due.filter(|due| *due > now).unwrap_or(now);
        let ahead = due.since(now);
        if ahead > burst {
            return Err(ahead - burst);
        }
        Ok(due.plus(each))
    }

    /// How many more requests an address whose next is `due` may make at `now`, all at once.
    pub fn left(&self, due: Option<Timestamp>, now: Timestamp) -> u32 {
        let ahead = due.map_or(Duration::ZERO, |due| due.since(now));
        let left = self.per.saturating_sub(ahead).as_millis() / self.each().as_millis();
        u32::try_from(left).unwrap_or(u32::MAX)
    }

    /// The time each request takes of an address's share: rounded up, so whole milliseconds never let one through
    /// more often than its share.
    fn each(&self) -> Duration {
        let per = u64::try_from(self.per.as_millis()).unwrap_or(u64::MAX);
        Duration::from_millis(per.div_ceil(u64::from(self.requests)).max(1))
    }
}

/// One change to a firewall, as the project store applies it to the firewall it holds, in one step, so two
/// people changing it at once both have their way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirewallChange {
    /// Block or allow a range: a rule for the same range changes its action.
    Set(IpRule),
    /// Take away the rule for a range.
    Remove(IpNet),
    /// Hold each address to a limit, or to none.
    Limit(Option<RateLimit>),
    /// Put Cloudflare in front of the project's custom domains, or take it away (decision 0102).
    Cloudflare(bool),
}

/// A project's firewall. `Default` lets everyone in, as fast as they like.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Firewall {
    pub rules: Vec<IpRule>,
    pub rate_limit: Option<RateLimit>,
    /// Cloudflare is in front of the project's custom domains (decision 0102): they are served to Cloudflare's
    /// addresses alone, and Cloudflare is believed about who the visitor is.
    pub cloudflare: bool,
}

impl Firewall {
    /// Refuses every address, whatever else it holds: what stands for a rule this release cannot read, which may block
    /// somebody. It is two rules like any other, so a person sees them, and takes them away once the rules are right.
    pub fn close(&mut self) {
        let every = IpNet::EVERY.map(|net| IpRule { net, action: IpAction::Block });
        self.rules.retain(|rule| !IpNet::EVERY.contains(&rule.net));
        self.rules.extend(every);
    }

    /// Whether `ip` may reach the project: no block covers it, and, when any address is allowed, an allow does.
    pub fn admits(&self, ip: IpAddr) -> bool {
        let covering = |action| self.rules.iter().any(|r| r.action == action && r.net.contains(ip));
        if covering(IpAction::Block) {
            return false;
        }
        !self.rules.iter().any(|r| r.action == IpAction::Allow) || covering(IpAction::Allow)
    }

    /// Blocks or allows `net`: a rule for the same range changes its action. Whether anything changed.
    pub fn set(&mut self, net: IpNet, action: IpAction) -> Result<bool, FirewallError> {
        if let Some(rule) = self.rules.iter_mut().find(|r| r.net == net) {
            let changed = rule.action != action;
            rule.action = action;
            return Ok(changed);
        }
        if self.rules.len() >= MAX_IP_RULES {
            return Err(FirewallError::TooManyRules);
        }
        self.rules.push(IpRule { net, action });
        Ok(true)
    }

    /// Takes away the rule for `net`. Whether there was one.
    pub fn remove(&mut self, net: IpNet) -> bool {
        let before = self.rules.len();
        self.rules.retain(|r| r.net != net);
        self.rules.len() != before
    }

    /// Makes `change`. Whether anything changed: a rule the firewall already had, or a range it never had,
    /// changes nothing.
    pub fn apply(&mut self, change: FirewallChange) -> Result<bool, FirewallError> {
        match change {
            FirewallChange::Set(rule) => self.set(rule.net, rule.action),
            FirewallChange::Remove(net) => Ok(self.remove(net)),
            FirewallChange::Limit(limit) => {
                let changed = self.rate_limit != limit;
                self.rate_limit = limit;
                Ok(changed)
            }
            FirewallChange::Cloudflare(on) => Ok(core::mem::replace(&mut self.cloudflare, on) != on),
        }
    }

    /// Whether it does anything: a router skips one that does not.
    pub fn is_open(&self) -> bool {
        self.rules.is_empty() && self.rate_limit.is_none() && !self.cloudflare
    }
}

/// Whose request it is (decision 0056): the connection's `peer`, unless the peer is a proxy the server trusts, in
/// which case the rightmost `X-Forwarded-For` address that is not itself a trusted proxy. A header from anyone
/// else is never read, so a visitor cannot name their own address.
pub fn client_address(peer: IpAddr, forwarded_for: &[&str], trusted: &[IpNet]) -> IpAddr {
    let trusts = |ip: IpAddr| trusted.iter().any(|net| net.contains(ip));
    let peer = crate::ip_net::canonical(peer);
    if !trusts(peer) {
        return peer;
    }
    let mut client = peer;
    for hop in forwarded_for.iter().rev().flat_map(|header| header.rsplit(',')) {
        let Ok(ip) = hop.trim().parse::<IpAddr>() else { return client };
        client = crate::ip_net::canonical(ip);
        if !trusts(client) {
            return client;
        }
    }
    client
}

#[cfg(test)]
#[path = "firewall_tests.rs"]
mod tests;

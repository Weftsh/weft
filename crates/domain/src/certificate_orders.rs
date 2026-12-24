//! When a server's router asks its authority for a host's certificate (decisions 0018 and 0210).
//!
//! An order the authority cannot check, because the name still leads to another server, spends one of the five failed
//! validations an hour Let's Encrypt forgives a host, so the router looks DNS up first. What it finds is judged
//! against addresses that are only what a server says of itself: one behind NAT, a load balancer or Cloudflare, or
//! with addresses in both families, does not know every address it is reached at. So DNS may delay an order and never
//! forbid it (`due`): at once where the name leads here, sparingly where DNS cannot tell, and once an hour all the same
//! where it plainly leads elsewhere. A certificate in force is renewed whatever DNS says.
//!
//! A name Weft has published itself is not looked up: the routing table says at which addresses it is, and where they
//! lead here it is asked for at once (`leads_by_word`): `specs/tla/CertificateOrders.tla`.
//!
//! A name at the team's edge address leads to the same address wherever that one is, so its refusals are held against the
//! server the routing table says has it (`Edge`): `specs/tla/EdgeCertificates.tla`.

use core::net::IpAddr;
use std::collections::BTreeSet;
use std::time::Duration;

use crate::address::is_public;
use crate::cloudflare::is_cloudflare;
use crate::time::Timestamp;

/// The longest DNS alone keeps a host from the authority.
pub const HELD_AT_MOST: Duration = Duration::from_secs(3600);

/// The least time from a refusal to the next order while DNS cannot tell where the authority lands: four an hour, under
/// the five failed validations Let's Encrypt forgives a host, where `RETRY_AFTER` alone makes six in the first half hour.
pub const UNSURE_RETRY: Duration = Duration::from_secs(15 * 60);

/// After refusals in a row: 30 s, then 1, 2, 5, 15 minutes, then an hour.
const RETRY_AFTER: [Duration; 6] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(3600),
];

/// How long to wait after `failures` refusals in a row (at least one).
pub fn retry_after(failures: u32) -> Duration {
    let step = usize::try_from(failures.saturating_sub(1)).unwrap_or(usize::MAX);
    RETRY_AFTER.get(step).or(RETRY_AFTER.last()).copied().unwrap_or(HELD_AT_MOST)
}

/// After the first refusal in a row of a name that goes by the routing table's word, being at the edge address or
/// published here by Weft, and after each later one: at 0, 1, 21 and 41 minutes, four in the first hour.
const TOLD_RETRY: Duration = Duration::from_secs(60);
const TOLD_RETRY_LATER: Duration = Duration::from_secs(20 * 60);

/// What DNS, or the routing table in its place, says of where an authority asking for a host's challenge lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leads {
    /// At this server, or at one that passes the challenge on here.
    Here,
    /// Weft has published the name at addresses that are not plainly another server's.
    Published,
    /// It cannot tell: this server knows no public address of its own, or not in the family DNS gives; or the name is at
    /// Cloudflare, at an address only this server's own resolver would give, or at a server that forwards other apps.
    Unsure,
    /// Nowhere yet, or plainly at another server.
    Elsewhere,
}

/// Where an authority asking for a host's challenge may land and be answered by this router.
#[derive(Debug, Clone, Copy)]
pub struct Reached<'a> {
    /// The server's own addresses, as the control plane has them: none, where it knows none a visitor could use.
    pub own: &'a BTreeSet<IpAddr>,
    /// The servers that pass a challenge for the host on here: the one its app is moving here from (decision 0071), and
    /// its app's other servers (decision 0178).
    pub passing: &'a BTreeSet<IpAddr>,
    /// The servers that forward something here, though not said to be this host: a domain left on the address of the
    /// server its app moved off long ago (decision 0071), or the edge's own servers (decision 0086).
    pub forwarding: &'a BTreeSet<IpAddr>,
    /// Whether the host's owner said Cloudflare is in front of it (decision 0102).
    pub behind_cloudflare: bool,
}

/// Where a host that DNS gives `resolved` leads.
pub fn leads(resolved: &[IpAddr], reached: Reached<'_>) -> Leads {
    let ours = |address: &IpAddr| reached.own.contains(address) || reached.passing.contains(address);
    if resolved.is_empty() {
        return Leads::Elsewhere;
    }
    // The authority asks at an AAAA record before an A record.
    let first = resolved.iter().any(IpAddr::is_ipv6);
    if resolved.iter().any(|address| address.is_ipv6() == first && ours(address)) {
        return Leads::Here;
    }
    if resolved.iter().all(|address| is_cloudflare(*address)) {
        return if reached.behind_cloudflare { Leads::Here } else { Leads::Unsure };
    }
    // A server behind NAT knows no public address of its own, and has nothing to hold DNS against.
    let knows_itself = reached.own.iter().any(|address| is_public(*address));
    let cannot_tell = |address: &IpAddr| !is_public(*address) || reached.forwarding.contains(address);
    if !knows_itself || resolved.iter().any(cannot_tell) {
        return Leads::Unsure;
    }
    // Only where every server that would answer has said its public address in a family does an address in that
    // family that is none of theirs say the name leads elsewhere.
    let mut known = resolved.iter().filter(|address| {
        let mut servers = reached.own.iter().chain(reached.passing);
        servers.all(|server| is_public(*server) && server.is_ipv6() == address.is_ipv6())
    });
    match known.next() {
        Some(address) if !ours(address) && !known.any(ours) => Leads::Elsewhere,
        _ => Leads::Unsure,
    }
}

/// Where a host leads that Weft has published at the addresses `published`: the control plane made the record and knows
/// more of it than this server's resolver, which may go on remembering that there was none.
pub fn leads_by_word(published: &[IpAddr], reached: Reached<'_>) -> Leads {
    match leads(published, reached) {
        Leads::Elsewhere => Leads::Elsewhere,
        Leads::Here | Leads::Unsure | Leads::Published => Leads::Published,
    }
}

/// What the routing table says of the team's edge address (decision 0086), for one name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Edge<'a> {
    /// The server the address was last read to be at; none while it is being moved, and where the table does not say.
    pub server: Option<&'a str>,
    /// Whether the name leads to the address, or may through Cloudflare, in a table that says where the address is.
    pub led_to: bool,
}

/// Whether a name at `resolved` is one at the edge address `edge`: so are all at Cloudflare, as nobody else knows where
/// such a name leads on.
pub fn at_edge(resolved: &[IpAddr], edge: IpAddr) -> bool {
    resolved.contains(&edge)
        || (!resolved.is_empty() && resolved.iter().all(|address| is_cloudflare(*address)))
}

/// The authority's last refusal of a host, and how many in a row it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub at: Timestamp,
    pub failures: u32,
    /// The server the edge address was said to be at when the refused order began.
    under: Option<String>,
    /// When the three orders refused before this one were, the newest first.
    earlier: [Option<Timestamp>; 3],
}

impl Refused {
    /// The refusal at `at`, after `before`, of an order for a host that led to `led`, begun while the table said `edge`.
    /// One made while DNS led elsewhere was bound to fail, and counts as the first of a row: once DNS leads here, the
    /// host is asked for soon, however long it was held.
    pub fn after(before: Option<&Self>, led: Leads, edge: Edge<'_>, at: Timestamp) -> Self {
        let failures = match before {
            Some(before) if edge.led_to || led != Leads::Elsewhere => before.failures.saturating_add(1),
            _ => 1,
        };
        let earlier = before.map_or([None; 3], |before| {
            let [second, third, _] = before.earlier;
            [Some(before.at), second, third]
        });
        Self { at, failures, under: edge.server.map(str::to_owned), earlier }
    }

    /// When a name that goes by the routing table's word is asked for again: at once where the edge address it is at is
    /// said to be at another server than when the refused order began, and never while four refused orders lie in the
    /// last hour.
    fn again_as_told(&self, edge: Edge<'_>) -> Timestamp {
        let moved = edge.server.is_some() && edge.server != self.under.as_deref();
        let wait = match self.failures {
            _ if moved => Duration::ZERO,
            0 | 1 => TOLD_RETRY,
            _ => TOLD_RETRY_LATER,
        };
        let [_, _, fourth] = self.earlier;
        self.at.plus(wait).max(fourth.map_or(self.at, |fourth| fourth.plus(HELD_AT_MOST)))
    }
}

/// When the authority is next asked for a host whose certificate runs out at `certificate`, that was last `refused`,
/// that DNS has held back since `parked`, and that leads to `leads` while the table says `edge`: now, or a time not yet
/// come.
pub fn due(
    certificate: Option<Timestamp>,
    refused: Option<&Refused>,
    parked: Option<Timestamp>,
    leads: Leads,
    edge: Edge<'_>,
    now: Timestamp,
) -> Timestamp {
    let in_force = certificate.is_some_and(|until| now < until);
    let after = |least: Duration| {
        refused.map_or(now, |refused| refused.at.plus(retry_after(refused.failures).max(least)))
    };
    let due = match leads {
        _ if in_force => after(Duration::ZERO),
        _ if edge.led_to => refused.map_or(now, |refused| refused.again_as_told(edge)),
        Leads::Published => refused.map_or(now, |refused| refused.again_as_told(Edge::default())),
        Leads::Here => after(Duration::ZERO),
        Leads::Unsure => after(UNSURE_RETRY),
        Leads::Elsewhere => refused.map(|refused| refused.at).or(parked).unwrap_or(now).plus(HELD_AT_MOST),
    };
    due.max(now)
}

#[cfg(test)]
#[path = "certificate_orders_tests.rs"]
mod tests;

//! Where an authority's challenge reaches this router, as the control plane says, and where each host leads by it
//! (decision 0210).

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;
use std::sync::PoisonError;

use weft_contracts::EdgeAt;
use weft_domain::Timestamp;
use weft_domain::certificate_orders::{Reached, at_edge, leads, leads_by_word};

use super::Certificates;
use super::tls_status::Looked;

/// Where an authority's challenge reaches this router, as the control plane last said.
#[derive(Default)]
pub(super) struct ReachedAt {
    /// This server's addresses. With no public one among them (local runs, behind NAT) any A/AAAA is enough to ask.
    own: BTreeSet<IpAddr>,
    /// By host, the servers that pass a challenge for it on here; and those that forward something here.
    passing: HashMap<String, BTreeSet<IpAddr>>,
    forwarding: BTreeSet<IpAddr>,
    /// Custom domains Cloudflare is in front of (decision 0102): their DNS may be Cloudflare anycast alone.
    cloudflare: BTreeSet<String>,
    /// The team's edge address, and the server it is at (decision 0086).
    edge: Option<EdgeAt>,
    /// By host, the addresses Weft has published its own names at.
    published: HashMap<String, BTreeSet<IpAddr>>,
}

impl ReachedAt {
    fn edge_server(&self) -> Option<&str> {
        self.edge.as_ref()?.server.as_deref()
    }
}

impl Certificates {
    fn reach(&self, change: impl FnOnce(&mut ReachedAt)) {
        change(&mut self.reached.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// Addresses ACME HTTP-01 must hit this router at. Empty keeps the resolve-only pre-flight (local/dev).
    pub fn set_reachable(&self, addresses: impl IntoIterator<Item = IpAddr>) {
        self.reach(|reached| reached.own = addresses.into_iter().collect());
    }

    /// The servers that pass an authority's challenge on to this router, by the host it is for, and all those that
    /// forward to it.
    pub fn set_passing(
        &self,
        passing: HashMap<String, BTreeSet<IpAddr>>,
        forwarding: impl IntoIterator<Item = IpAddr>,
    ) {
        self.reach(|reached| {
            reached.passing = passing;
            reached.forwarding = forwarding.into_iter().collect();
        });
    }

    /// Custom domains Cloudflare is in front of (from the routing table's firewalls).
    pub fn set_cloudflare(&self, hosts: impl IntoIterator<Item = impl AsRef<str>>) {
        let hosts = hosts.into_iter().map(|h| h.as_ref().to_ascii_lowercase()).collect();
        self.reach(|reached| reached.cloudflare = hosts);
    }

    /// Where the team's edge address is, as the routing table says.
    pub fn set_edge_at(&self, edge: Option<EdgeAt>) {
        self.reach(|reached| reached.edge = edge);
    }

    /// The addresses Weft has published its own names at, as the routing table says; a host at none is looked up.
    pub fn set_published(&self, published: HashMap<String, BTreeSet<IpAddr>>) {
        self.reach(|reached| reached.published = published);
    }

    /// Whether `host` was looked at too short a while ago to look again. A wildcard is proved by DNS alone, wherever the
    /// edge address is.
    pub(super) fn rests(&self, host: &str, now: Timestamp) -> bool {
        let reached = self.reached.read().unwrap_or_else(PoisonError::into_inner);
        let edge_server = reached.edge_server().filter(|_| !host.starts_with("*."));
        self.pending.rests(host, edge_server, now)
    }

    /// Whether where `host` leads has a say in when it is asked for (decision 0210). It has none while a certificate of
    /// the host's own is in force: that one was issued through whatever is in front of this server, which neither DNS
    /// nor the routing table may show here.
    fn is_judged(&self, host: &str, now: Timestamp) -> bool {
        !self.any_name && self.runs_out(host).is_none_or(|until| until <= now)
    }

    /// Whether DNS is asked where `host` leads: not for a name Weft has published.
    pub(super) fn is_looked_up(&self, host: &str, now: Timestamp) -> bool {
        let reached = self.reached.read().unwrap_or_else(PoisonError::into_inner);
        !reached.published.contains_key(host) && self.is_judged(host, now)
    }

    /// Where `host` leads, which DNS says is at `resolved`; `None` where it was not asked.
    pub(super) fn looked(&self, host: &str, resolved: Option<Vec<IpAddr>>, now: Timestamp) -> Looked {
        let reached = self.reached.read().unwrap_or_else(PoisonError::into_inner);
        let edge_server = reached.edge_server().map(str::to_owned);
        let edge = reached.edge.as_ref().map(|edge| edge.address);
        let word = || reached.published.get(host).filter(|_| self.is_judged(host, now));
        let published = resolved.is_none().then(word).flatten();
        let Some(at) = resolved.or_else(|| published.map(|at| at.iter().copied().collect())) else {
            // Nobody asks DNS where any name at a test authority leads: it may be at the edge address.
            let at_edge = self.any_name && edge.is_some();
            return Looked { edge_server, at_edge, ..Looked::here() };
        };
        let (own, forwarding, nobody) = (&reached.own, &reached.forwarding, BTreeSet::new());
        let passing = reached.passing.get(host).unwrap_or(&nobody);
        let behind_cloudflare = reached.cloudflare.contains(host);
        let reach = Reached { own, passing, forwarding, behind_cloudflare };
        let leads = if published.is_some() { leads_by_word(&at, reach) } else { leads(&at, reach) };
        let at_edge = edge.is_some_and(|edge| at_edge(&at, edge));
        let expected = own.union(passing).copied().collect();
        Looked { leads, published: published.is_some(), at, expected, edge_server, at_edge }
    }
}

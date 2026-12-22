//! How many connections one address may hold open at the control plane: its part of the files the process may have open
//! ([`weft_os::Shares`]), as a server's router holds its visitors (decision 0204). [`crate::serving`] lets go of a caller
//! that keeps it waiting, which bounds how long a connection lasts and not how many one address has. A proxy in front
//! (one on this server, one the operator named, Cloudflare) brings everyone's and is held to nothing.

use std::net::IpAddr;

use weft_domain::{IpNet, cloudflare, rate_key};
use weft_os::{Place, Shares};

/// The connections open now, by the address each came from (an IPv6 address by its /64).
#[derive(Debug)]
pub struct Callers {
    shares: Shares,
    /// The proxies the operator named (`WEFT_TRUSTED_PROXIES`).
    proxies: Vec<IpNet>,
    /// Whether this server's own connections are held to it too: a test has no other address to connect from.
    counts_itself: bool,
}

impl Callers {
    /// Holds each address but those of `proxies` to its part of the files this process may have open now, as
    /// [`crate::serving::raise_open_files`] left them.
    pub fn behind(proxies: Vec<IpNet>) -> Self {
        Self { shares: Shares::of_this_process(), proxies, counts_itself: false }
    }

    /// Lets a connection from `peer` in, for as long as the place is kept, or not at all: closed with nothing said,
    /// since an answer costs more than the connection did.
    pub(crate) fn let_in(&self, peer: IpAddr) -> Option<Place> {
        let peer = peer.to_canonical();
        if let Some(place) = self.shares.one_more(rate_key(peer)) {
            return Some(place);
        }
        if self.carries_others(peer) {
            return Some(Place::uncounted());
        }
        self.shares.say_refused("control plane", peer);
        None
    }

    /// Whether the connections from `peer` are other people's: refusing one would refuse whoever is behind it.
    fn carries_others(&self, peer: IpAddr) -> bool {
        (peer.is_loopback() && !self.counts_itself)
            || cloudflare::is_cloudflare(peer)
            || self.proxies.iter().any(|proxy| proxy.contains(peer))
    }
}

#[cfg(test)]
#[path = "callers_tests.rs"]
mod tests;

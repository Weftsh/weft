//! How many connections one address may hold open here: its part of the files the router may have open
//! ([`weft_os::Shares`]). A visitor's connection takes one, and one more to the app, so an address never has more than a
//! quarter of them. Whoever carries other people's visitors is held to nothing: a trusted proxy, Cloudflare, the team's
//! other servers, and this server itself.

use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use weft_domain::{cloudflare, rate_key};
use weft_os::{Place, Shares};

use crate::state::RouterState;

/// The connections open now, by the address each came from (an IPv6 address by its /64, as the rate limit counts it).
#[derive(Debug)]
pub(crate) struct Connections {
    shares: Shares,
    /// Whether this server's own connections are held to it too: a test has no other address to connect from.
    pub(crate) counts_itself: bool,
}

impl Connections {
    /// Holds each address to its part of the files this process may have open now, as `raise_open_files` left them.
    pub(crate) fn of_this_process() -> Self {
        Self { shares: Shares::of_this_process(), counts_itself: false }
    }
}

/// Lets a connection from `peer` in, for as long as the place is kept, or not at all: closed with nothing said, since
/// an answer costs more than the connection did.
pub(crate) fn let_in(state: &RouterState, peer: IpAddr) -> Option<Place> {
    let shares = &state.connections.shares;
    let peer = peer.to_canonical();
    if let Some(place) = shares.one_more(rate_key(peer)) {
        return Some(place);
    }
    if carries_others(state, peer) {
        return Some(Place::uncounted());
    }
    shares.say_refused("router", peer);
    None
}

/// Whether the connections from `peer` are other people's: refusing one would refuse whoever is behind it.
fn carries_others(state: &RouterState, peer: IpAddr) -> bool {
    (peer.is_loopback() && !state.connections.counts_itself)
        || cloudflare::is_cloudflare(peer)
        || state.trusted_proxies.iter().any(|proxy| proxy.contains(peer))
        || state.table(|table| {
            table.forwarders.iter().any(|address| address.to_canonical() == peer)
                || crate::peers::listed(table).any(|server| server.address.to_canonical() == peer)
        })
}

/// `inner` with its place, which goes wherever the connection does: a WebSocket's outlives the request it began as.
#[derive(Debug)]
pub(crate) struct Counted<S> {
    inner: S,
    _place: Place,
}

impl<S> Counted<S> {
    pub(crate) const fn new(inner: S, place: Place) -> Self {
        Self { inner, _place: place }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;

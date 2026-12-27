//! How many connections one address may hold open here. Every connection takes some of the files the router may have
//! open, so whoever held enough of them would leave no other visitor, of any app on the server, a way in. An address
//! has an eighth of them, some 8,000 connections on a server as Weft installs it: far more than an office or a phone
//! network behind one address opens, and so never the whole. Whoever carries other people's visitors is held to nothing:
//! a trusted proxy, Cloudflare, the team's other servers, and this server itself.

use std::collections::BTreeMap;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use weft_contracts::RoutingTable;
use weft_domain::{Timestamp, cloudflare, rate_key};

use crate::state::RouterState;

/// One address's part of the files the router may have open: a visitor's connection takes one, and one more to the app.
const SHARE: u64 = 8;

/// What an address may hold however few files the router may open: a page and all it loads, for a good many people.
const AT_LEAST: usize = 128;

/// How often a refusal of one kind is written to the router's log at most: whoever is refused asks again at once.
const SAID_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// How many connections each address has open (an IPv6 address by its /64, as the rate limit counts it).
type Open = Arc<Mutex<BTreeMap<IpAddr, usize>>>;

/// When a refusal of one kind was last written to the router's log.
#[derive(Debug, Default)]
pub(crate) struct Said(Mutex<Option<Timestamp>>);

impl Said {
    /// Whether one is written `now`, which is then the last: at most one every [`SAID_EVERY`].
    pub(crate) fn due(&self, now: Timestamp) -> bool {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let due = last.is_none_or(|last| last.plus(SAID_EVERY) <= now);
        if due {
            *last = Some(now);
        }
        due
    }
}

/// The connections open now, by the address each came from.
#[derive(Debug)]
pub(crate) struct Connections {
    open: Open,
    most: usize,
    /// Of an address over its part.
    said: Said,
    /// Of a server the table does not list, which passed a connection on (`edge::open`).
    pub(crate) strangers: Said,
    /// Whether this server's own connections are held to it too: a test has no other address to connect from.
    pub(crate) counts_itself: bool,
}

impl Connections {
    /// Holds each address to its part of the files this process may have open now, as `raise_open_files` left them.
    pub(crate) fn of_this_process() -> Self {
        let files = rustix::process::getrlimit(rustix::process::Resource::Nofile);
        Self::within(files.current.unwrap_or(u64::MAX))
    }

    /// Holds each address to its part of the `files` the router may have open.
    pub(crate) fn within(files: u64) -> Self {
        let share = usize::try_from(files / SHARE).unwrap_or(usize::MAX);
        Self::at_most(share.max(AT_LEAST))
    }

    pub(crate) fn at_most(most: usize) -> Self {
        Self {
            open: Arc::default(),
            most,
            said: Said::default(),
            strangers: Said::default(),
            counts_itself: false,
        }
    }

    fn one_more(&self, address: IpAddr) -> Option<Place> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let held = open.entry(address).or_default();
        if *held >= self.most {
            return None;
        }
        *held += 1;
        Some(Place { held: Some((Arc::clone(&self.open), address)) })
    }
}

/// Lets a connection from `peer` in, for as long as the place is kept, or not at all: closed with nothing said, since
/// an answer costs more than the connection did.
pub(crate) fn let_in(state: &RouterState, peer: IpAddr) -> Option<Place> {
    let connections = &state.connections;
    let peer = peer.to_canonical();
    if let Some(place) = connections.one_more(rate_key(peer)) {
        return Some(place);
    }
    if carries_others(state, peer) {
        return Some(Place { held: None });
    }
    if connections.said.due(state.clock.now()) {
        tracing::warn!(
            %peer,
            most = connections.most,
            "closed a connection from an address that holds as many open as one may"
        );
    }
    None
}

/// Whether the connections from `peer` are other people's: refusing one would refuse whoever is behind it.
fn carries_others(state: &RouterState, peer: IpAddr) -> bool {
    (peer.is_loopback() && !state.connections.counts_itself)
        || cloudflare::is_cloudflare(peer)
        || state.trusted_proxies.iter().any(|proxy| proxy.contains(peer))
        || state.table(|table| of_the_team(table, peer))
        // A change another caller is reading may add the server (`specs/tla/TableLooks.tla`).
        || state.fresh_table(|table| of_the_team(table, peer))
}

/// Whether `table` lists a server of the team's at `peer`.
fn of_the_team(table: &RoutingTable, peer: IpAddr) -> bool {
    table.forwarders.iter().any(|address| address.to_canonical() == peer)
        || crate::peers::listed(table).any(|server| server.address.to_canonical() == peer)
}

/// One connection's place among its address's, given back when dropped.
#[derive(Debug)]
pub(crate) struct Place {
    held: Option<(Open, IpAddr)>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let Some((open, address)) = &self.held else { return };
        let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = open.get_mut(address) {
            *held = held.saturating_sub(1);
            if *held == 0 {
                open.remove(address);
            }
        }
    }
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

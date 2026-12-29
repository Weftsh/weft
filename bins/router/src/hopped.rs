//! A visitor's request sent on to another of the team's routers, and taken from one (decision 0167): the router at an
//! app's old server sends its requests to the server it moved to, and an edge server sends a plain request on to the
//! server its app runs on. Where this router has a key and its table lists one for that server, the request goes over
//! the channel between routers, with the visitor in `HOP_VISITOR`, and the router there believes the visitor only from
//! a server its table says forwards to it, by the key it proved itself with: never from an address, which that server's
//! apps share. Where either has no key (an agent from before keys, or routers that serve no TLS), it goes as before.

use std::net::{IpAddr, SocketAddr};

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::response::Response;
use weft_adapter_crypto::ed25519_spki;
use weft_contracts::LOCAL_KEY_HEADER;

use crate::crossing::Hopped;
use crate::firewall::Visitor;
use crate::forward::Sender;
use crate::https::Secure;
use crate::names::{HOP_CALLER, HOP_PROTO, HOP_SERVICE, HOP_VISITOR};
use crate::peers::{self, Peer};
use crate::state::RouterState;

/// A connection to another of the team's routers, for visitors' requests.
pub(crate) struct Connected {
    sender: Sender,
    /// Whether it is the channel between routers, where the visitor is said in `HOP_VISITOR`.
    channel: bool,
}

/// The key the router at `to` must prove itself with, when requests go to it over the channel: this router has a key
/// and serves HTTPS, and a table lists that server's.
pub(crate) fn over_channel(state: &RouterState, to: &Peer) -> Option<Vec<u8>> {
    let channel = state.forwarder.hop().is_some() && state.forwarder.tls_port().is_some();
    to.key(state).filter(|_| channel).and_then(|key| ed25519_spki(&key))
}

/// A connection to the router at `to` for a visitor's request to `host`: over the channel when this router has a key
/// and its table lists one for that server; else as before, over HTTPS checked for `host`, or plain HTTP where routers
/// serve no TLS or when `plain` (an authority's challenge).
pub(crate) async fn connect(
    state: &RouterState,
    to: &Peer,
    host: &str,
    plain: bool,
) -> Result<Connected, String> {
    if let Some(pinned) = over_channel(state, to) {
        let sender = state.forwarder.connect_hop(to.address, pinned, &state.waits).await?;
        return Ok(Connected { sender, channel: true });
    }
    let sender = state.forwarder.connect(to.address, host, plain, &state.waits).await?;
    Ok(Connected { sender, channel: false })
}

/// `request` for `host` sent on `connected` whole, with who sent it: in `HOP_VISITOR` and `HOP_PROTO` over the
/// channel. Whatever the visitor wrote in those, or as a caller, is taken off first; and a server's own key, which only
/// that server's router reads, goes nowhere else.
pub(crate) async fn send_on(connected: Connected, host: &str, mut request: Request) -> Response {
    for name in [HOP_VISITOR, HOP_PROTO, HOP_CALLER, HOP_SERVICE, LOCAL_KEY_HEADER] {
        request.headers_mut().remove(name);
    }
    if connected.channel {
        let visitor = request.extensions().get::<Visitor>().map(|visitor| visitor.0.to_string());
        let secure = request.extensions().get::<Secure>().is_some();
        if let Some(Ok(visitor)) = visitor.map(HeaderValue::try_from) {
            request.headers_mut().insert(HOP_VISITOR, visitor);
        }
        let proto = HeaderValue::from_static(if secure { "https" } else { "http" });
        request.headers_mut().insert(HOP_PROTO, proto);
    }
    crate::moving::send_on(connected.sender, host, request).await
}

/// A visitor's request another of the team's routers sent over the channel, as this router takes it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Forwarded {
    pub(crate) visitor: SocketAddr,
    pub(crate) secure: bool,
}

/// The visitor `request`, brought over the channel by `from`, was sent on for: none for a call. The visitor is
/// believed only from a server this router's table says forwards to it, or names among those running the app the
/// request is for (decision 0178); from any other, the header is dropped and the request is taken as a call, which its
/// own header decides. Either way no app is sent the headers.
pub(crate) fn taken(
    state: &RouterState,
    request: &mut hyper::Request<hyper::body::Incoming>,
    from: &Hopped,
) -> Option<Forwarded> {
    let named = request.headers_mut().remove(HOP_VISITOR);
    let proto = request.headers_mut().remove(HOP_PROTO);
    let named = named?;
    let runs_the_app = crate::spread_on::sends_here(state, request.headers(), &from.server);
    if !peers::forwards_here(state, &from.server) && !runs_the_app {
        tracing::warn!(
            server = from.server,
            "a server named a visitor over the channel, but neither forwards here nor runs the app it asked for: \
             taken as a call"
        );
        return None;
    }
    let visitor = named.to_str().ok().and_then(|named| named.parse::<IpAddr>().ok());
    let by = SocketAddr::new(from.address, 0);
    let visitor = visitor.map_or(by, |visitor| peers::named_by(SocketAddr::new(visitor, 0), by));
    request.headers_mut().remove(HOP_CALLER);
    Some(Forwarded { visitor, secure: proto.is_some_and(|proto| proto == "https") })
}

#[cfg(test)]
#[path = "hopped_tests.rs"]
mod tests;

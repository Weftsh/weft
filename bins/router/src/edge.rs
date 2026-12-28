//! A router's part in its team's edge (decision 0086). The edge address reaches its holder for every host of the
//! team's, so an edge server's router reads each connection's TLS ClientHello before answering it: one asking for a
//! host whose app runs on another of the team's servers is passed there whole, to its HTTPS port, after a PROXY
//! protocol header naming the visitor, and the TLS is answered there, with that server's certificate; any other is
//! answered here. A production spread across the team's servers (decision 0178) is passed to each server serving it
//! in turn, a connection at a time, and answered here on this server's own turn where it serves it too; a request on
//! a connection that took its turn here is answered here. A connection that starts with a PROXY header is believed only from the team's edge servers (the
//! table's forwarders, as for moves), signed with the sending router's key where the table lists it (decision 0167,
//! `signed_pass`), and closed otherwise; and one passed here is never passed on again, nor is one for an app
//! that comes here passed back to the server it came from where the two have no channel. On port 80 a request for such a
//! host is sent on as a moved app's requests are (`hopped`): over the channel between routers where both have keys.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::response::Response;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use weft_contracts::{HostRoute, RouteMove, RoutingTable};

use crate::firewall::{self, Loaded};
use crate::https::Secure;
use crate::peers::{Peer, Sender, lists};
use crate::prefixed::Prefixed;
use crate::proxy::plain as text;
use crate::state::RouterState;
use crate::{peers, proxy_v2, signed_pass};

/// How long a connection has to send its ClientHello, and a passing server its header, before it is closed.
const HELLO_WITHIN: Duration = Duration::from_secs(10);

/// The most read of a connection before deciding what it is: a ClientHello is a few kilobytes at most.
const MOST_READ: usize = 16 * 1024;

/// How long the server an app runs on may take to take a connection passed to it.
const CONNECT_WITHIN: Duration = Duration::from_secs(5);

/// Marks a request on a connection an edge server passed here: it is never passed on again.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Passed;

/// A connection for this router's own TLS.
pub(crate) struct Here {
    /// The connection, with what was read of it put back.
    pub(crate) stream: Prefixed<TcpStream>,
    /// Whose it is: the visitor a PROXY header named, or whoever connected.
    pub(crate) visitor: SocketAddr,
    /// Whether an edge server passed it here.
    pub(crate) passed: bool,
}

/// What a connection is, once enough of it was read.
enum Decision {
    Here { visitor: SocketAddr, passed: bool },
    Pass { visitor: SocketAddr, to: Peer },
}

/// The connection `stream` from `peer`, read as far as deciding what it is: one for this router's own TLS, or
/// nothing once it was passed on and has ended, or was closed.
/// A client that says nothing, or too little to decide, is closed once [`HELLO_WITHIN`] has passed.
pub(crate) async fn open(state: &RouterState, stream: TcpStream, peer: SocketAddr) -> Option<Here> {
    open_within(state, stream, peer, HELLO_WITHIN).await
}

/// `open`, the connection given `within` to say what it is.
async fn open_within(
    state: &RouterState,
    mut stream: TcpStream,
    peer: SocketAddr,
    within: Duration,
) -> Option<Here> {
    let mut read = Vec::new();
    let decided = tokio::time::timeout(within, decide(state, &mut stream, peer, &mut read)).await;
    match decided.ok().flatten()? {
        Decision::Here { visitor, passed } => {
            Some(Here { stream: Prefixed::new(read, stream), visitor, passed })
        }
        Decision::Pass { visitor, to } => {
            let local = stream.local_addr().ok()?;
            let port = state.forwarder.tls_port().unwrap_or(local.port());
            let first = said(state, (visitor, local), &to);
            pass(stream, read, first, SocketAddr::new(to.address, port)).await;
            None
        }
    }
}

async fn decide(
    state: &RouterState,
    stream: &mut TcpStream,
    peer: SocketAddr,
    read: &mut Vec<u8>,
) -> Option<Decision> {
    more(stream, read).await?;
    if read.starts_with(proxy_v2::SIGNATURE.get(..1).unwrap_or_default()) {
        if !passes_here(state, peer.ip()) {
            return None;
        }
        let (taken, visitor) = loop {
            match proxy_v2::read(read) {
                Ok(Some(header)) => break header,
                Ok(None) => more(stream, read).await?,
                Err(proxy_v2::NotAHeader) => return None,
            }
        };
        if !vouched(state, read.get(..taken)?, peer) {
            return None;
        }
        read.drain(..taken);
        let visitor = visitor.map_or(peer, |visitor| peers::named_by(visitor, peer));
        return Some(Decision::Here { visitor, passed: true });
    }
    let to = server_name(stream, read)
        .await?
        .and_then(|host| passed_on(state, &host).filter(|to| !sent_on_by(state, to, &host, peer.ip())));
    Some(
        to.map_or(Decision::Here { visitor: peer, passed: false }, |to| Decision::Pass { visitor: peer, to }),
    )
}

/// Whether a connection from `peer` for `host`, about to be passed to the server `to`, may be one that server's
/// router opened to send a visitor's request on here, for an app that has moved here and is not led yet (decision
/// 0071): it does so as any client would where the two have no channel, and passed back to it, the request would go
/// round until one of them has no file left to open. With the channel, or for an app that does not come here, it is an
/// app's on that server.
fn sent_on_by(state: &RouterState, to: &Peer, host: &str, peer: IpAddr) -> bool {
    to.address.to_canonical() == peer.to_canonical()
        && crate::hopped::over_channel(state, to).is_none()
        && comes_here(state, host)
}

/// Whether this router's table has `host`'s app on this server or on its way here: a route, and not one that only sends
/// on what still comes for an app that has left. The route of an app that has started here no longer names its move.
fn comes_here(state: &RouterState, host: &str) -> bool {
    state.table(|table| {
        let route = table.routes.iter().find(|route| route.host.eq_ignore_ascii_case(host));
        route.is_some_and(|route| !matches!(route.moving, Some(RouteMove::Forwarding { .. })))
    })
}

/// The name the ClientHello at the start of `read` asks for, reading more of `stream` as it needs: none for a hello
/// that names none or that rustls cannot read (answered here, where TLS says why); nothing once the connection ends.
async fn server_name(stream: &mut TcpStream, read: &mut Vec<u8>) -> Option<Option<String>> {
    let mut acceptor = rustls::server::Acceptor::default();
    let mut fed = 0;
    loop {
        let mut unfed = read.get(fed..).unwrap_or_default();
        while !unfed.is_empty() {
            match acceptor.read_tls(&mut unfed) {
                Ok(0) | Err(_) => return Some(None),
                Ok(taken) => fed += taken,
            }
        }
        match acceptor.accept() {
            Ok(Some(accepted)) => {
                return Some(accepted.client_hello().server_name().map(str::to_ascii_lowercase));
            }
            Ok(None) => more(stream, read).await?,
            Err(_) => return Some(None),
        }
    }
}

/// Reads what `stream` sends next onto `read`: nothing once it ends, fails, or has sent more than is read to decide.
async fn more(stream: &mut TcpStream, read: &mut Vec<u8>) -> Option<()> {
    if read.len() >= MOST_READ {
        return None;
    }
    let mut chunk = [0_u8; 4096];
    let taken = stream.read(&mut chunk).await.ok().filter(|taken| *taken > 0)?;
    read.extend_from_slice(chunk.get(..taken)?);
    Some(())
}

/// The PROXY header naming `visitor` and `local`, the address they reached, for the server `to`: signed with this
/// router's key when it has one and the table that chose that server lists its (decision 0167).
fn said(state: &RouterState, (visitor, local): (SocketAddr, SocketAddr), to: &Peer) -> Vec<u8> {
    let header = proxy_v2::header(visitor, local);
    match (state.forwarder.hop(), to.key(state)) {
        (Some(key), Some(to)) => signed_pass::sign(header, key, second(state), &to),
        _ => header,
    }
}

/// Whether the whole PROXY `header` from `peer` is believed, by what one table says of that server (decision 0167):
/// signed by its router, for this one, when listed with a key; by its address when listed with none; else never.
fn vouched(state: &RouterState, header: &[u8], peer: SocketAddr) -> bool {
    let checked = match Sender::now(state, peer.ip()) {
        Sender::Unlisted => {
            closed_unlisted(state, peer.ip());
            return false;
        }
        Sender::Keyless => Ok(()),
        Sender::Keyed(keys) => peers::signed_by_one_of(state, header, &keys, second(state)),
    };
    if let Err(why) = &checked {
        tracing::warn!(%peer, error = why, "closed a connection passed on with a PROXY header not to be believed");
    }
    checked.is_ok()
}

/// The second it is now, by this router's clock.
fn second(state: &RouterState) -> u64 {
    state.clock.now().as_millis() / 1000
}

/// The visitor's connection passed to `to` whole: `first`, the PROXY header naming the visitor, what was read of it,
/// then everything both ways until either side closes.
async fn pass(mut stream: TcpStream, read: Vec<u8>, mut first: Vec<u8>, to: SocketAddr) {
    let connected = tokio::time::timeout(CONNECT_WITHIN, crate::serving::connect(to)).await;
    let connected = connected.map_err(|_| "no answer within 5 seconds".to_owned());
    let mut onward = match connected.and_then(|connected| connected.map_err(|error| error.to_string())) {
        Ok(onward) => onward,
        Err(error) => return tracing::error!(%to, error, "cannot pass a connection on"),
    };
    first.extend_from_slice(&read);
    if onward.write_all(&first).await.is_ok() {
        // Either side going away ends it: there is nobody to tell.
        let _ended = tokio::io::copy_bidirectional(&mut stream, &mut onward).await;
    }
}

/// Whether the PROXY header a connection from `peer` starts with is an edge server's: one the table does not list is
/// looked for in a change another caller is reading, which may add it, before the connection is closed
/// (`specs/tla/TableLooks.tla`).
fn passes_here(state: &RouterState, peer: IpAddr) -> bool {
    let passes = from_edge_server(state, peer) || state.fresh_table(|table| lists(table, peer));
    if !passes {
        closed_unlisted(state, peer);
    }
    passes
}

/// Says that what `peer`, a server the table does not list, passed on was closed: once a minute, however many come.
fn closed_unlisted(state: &RouterState, peer: IpAddr) {
    if state.connections.strangers.due(state.clock.now()) {
        tracing::warn!(%peer, "closed a connection passed on with a PROXY header by a server the table does not list");
    }
}

/// Whether `peer` is one of the team's edge servers, which this router believes about who connected. Asked of every
/// request, so it waits for nobody: one a change being read adds is not known yet.
fn from_edge_server(state: &RouterState, peer: IpAddr) -> bool {
    state.table(|table| lists(table, peer))
}

/// The servers a table has an edge server pass a host on to, each as that table has it, and whether it takes a turn too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Passing {
    host: String,
    here: bool,
    others: Vec<Peer>,
}

/// The server an edge server passes `host` on to, when this router is one and `host` is passed on: for
/// an app on several servers, the one whose turn it is, or none on this server's own turn (decision 0178).
pub(crate) fn passed_to(state: &RouterState, host: &str) -> Option<Peer> {
    turn_of(state, &state.table(|table| pass_for(table, host))?)
}

/// `passed_to` for a connection, answered here with no certificate for `host` when it is not passed on: a host the table
/// neither passes on nor has a route for is looked for in a change another caller is reading, which may begin to pass it
/// on (`specs/tla/TableLooks.tla`).
fn passed_on(state: &RouterState, host: &str) -> Option<Peer> {
    let known = |table: &Loaded| {
        (pass_for(table, host), table.routes.iter().any(|route| route.host.eq_ignore_ascii_case(host)))
    };
    let pass = match state.table(known) {
        (None, false) => state.fresh_table(|table| pass_for(table, host)),
        (pass, _) => pass,
    };
    turn_of(state, &pass?)
}

/// What `table` has this router do with `host`'s visitors as an edge server.
fn pass_for(table: &RoutingTable, host: &str) -> Option<Passing> {
    let pass = table.edge.as_ref()?.passes.iter().find(|pass| pass.host.eq_ignore_ascii_case(host))?;
    let others = std::iter::once(pass.to).chain(pass.also.iter().copied());
    let others = others.map(|to| Peer::of(table, to)).collect();
    Some(Passing { host: pass.host.clone(), here: pass.here, others })
}

/// The route of `host` in `table`, or else the pass that table has for it (decision 0086): both of one table, since an app
/// deployed all along is in each as one or the other, and in neither for whoever looks for them in two.
pub(crate) fn route_or_pass<'t>(
    table: &'t RoutingTable,
    host: &str,
) -> Result<&'t HostRoute, Option<Passing>> {
    let route = table.routes.iter().find(|route| route.host.eq_ignore_ascii_case(host));
    route.ok_or_else(|| pass_for(table, host))
}

/// The server whose turn it is by `pass`, or none on this one's own.
fn turn_of(state: &RouterState, pass: &Passing) -> Option<Peer> {
    let here = usize::from(pass.here);
    let turn = state.turns.next(&pass.host, here + pass.others.len());
    pass.others.get(turn.checked_sub(here)?).cloned()
}

/// Whether this edge server serves `host`'s app too, taking its own turn among the servers it passes `host` to.
fn takes_a_turn(state: &RouterState, host: &str) -> bool {
    state.table(|table| {
        let passes = table.edge.as_ref().map(|edge| edge.passes.as_slice()).unwrap_or_default();
        passes.iter().any(|pass| pass.here && pass.host.eq_ignore_ascii_case(host))
    })
}

/// Where to send `request` on to, for `host`: the server its app runs on (or whose turn it is), when this router passes
/// `host` on and the request was not itself passed here: on a connection an edge server passed, over the channel, or
/// plain from an edge server, when this router has no channel to it or an authority's challenge is asked for, which
/// routers ask one another in plain HTTP always. Any other plain request from one it has a channel to is an app's there,
/// which shares its address: that router would have used the channel. Should its table be behind, and lack this one's
/// key, what is passed on back to it goes over the channel, and no further (`specs/tla/EdgePasses.tla`). A request
/// over TLS for an app this server serves too is answered here: its connection took its turn as it was opened. So is this
/// server's own (a cron, a job, a smoke test), which comes with its key: a turn elsewhere would take the key there, and
/// be taken there for a visitor's. A challenge another router marked as sent on is answered where it lands too, whoever
/// sent it: the home of a spread asks for the answer of a server here, and may be no edge server.
pub(crate) fn to_pass(state: &RouterState, host: &str, request: &Request) -> Option<Peer> {
    let turned = request.extensions().get::<Secure>().is_some() && takes_a_turn(state, host);
    (!turned && may_pass(state, host, request)).then(|| passed_to(state, host)).flatten()
}

/// `to_pass` by `pass`, of the table that has no route for `host`: that table is newer than the one `to_pass` looked at,
/// where this server still had the app (`specs/tla/EdgeLooks.tla`).
pub(crate) fn late(
    state: &RouterState,
    pass: Option<Passing>,
    host: &str,
    request: &Request,
) -> Option<Peer> {
    // This server's own request has lost its key by the time it is held, and is no visitor's to send on.
    let own = request.extensions().get::<firewall::ThisServer>().is_some();
    pass.filter(|_| !own && may_pass(state, host, request)).and_then(|pass| turn_of(state, &pass))
}

/// What `request` gets for `host`, which has no route in a table that has this `pass` for it, or none.
pub(crate) async fn pass_late(
    state: &RouterState,
    pass: Option<Passing>,
    host: &str,
    request: Request,
) -> Response {
    match late(state, pass, host, &request) {
        Some(to) => send_on(state, &to, host, request).await,
        None => crate::moving::not_here(host),
    }
}

/// Whether `request` for `host` may be passed on, as `to_pass` says, whoever's turn it is.
fn may_pass(state: &RouterState, host: &str, request: &Request) -> bool {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip());
    let by_router = |peer| {
        let no_channel = || crate::hopped::over_channel(state, &Peer::now(state, peer)).is_none();
        from_edge_server(state, peer) && (crate::challenges::is_one(request) || no_channel())
    };
    let passed = request.extensions().get::<Passed>().is_some() || peer.is_some_and(by_router);
    let sent_on = crate::challenges::sent_on(request);
    !(passed || sent_on || firewall::from_ourselves(state, host, request))
}

/// `request` for `host` sent on to the server `to` that runs its app, with who sent it; over HTTPS when it came
/// over HTTPS, else over plain HTTP, as an authority's challenges come.
pub(crate) async fn send_on(state: &RouterState, to: &Peer, host: &str, mut request: Request) -> Response {
    let trusted = state.trusted(&request);
    firewall::note_visitor(&mut request, &trusted);
    let plain = request.extensions().get::<Secure>().is_none();
    match crate::hopped::connect(state, to, host, plain).await {
        Ok(connected) => crate::hopped::send_on(connected, host, request).await,
        Err(why) => {
            tracing::error!(host, to = %to.address, error = why, "cannot pass a request on to the server its app runs on");
            text(StatusCode::BAD_GATEWAY, "The server this app runs on is not answering.")
        }
    }
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "edge_apps_tests.rs"]
mod apps_tests;

#[cfg(test)]
#[path = "edge_signed_tests.rs"]
mod signed_tests;

#[cfg(test)]
#[path = "edge_turns_tests.rs"]
mod turns_tests;

#[cfg(test)]
#[path = "edge_moves_tests.rs"]
mod moves_tests;

#[cfg(test)]
#[path = "edge_looks_tests.rs"]
mod looks_tests;

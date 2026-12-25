//! A call to an app on another of the team's servers (decision 0167). The router behind the app that called sends it
//! on over the channel between routers (`hop`), naming the revision that called; the router of the server the called
//! app runs on takes the channel only from the routers its table lists, each by its key, believes the revision only
//! from a server that runs it, and decides the call again from its own table, as if the app had called it there.
//! A call crosses once: one that came over the channel and does not find its app on this server goes no further.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use rustls::pki_types::CertificateDer;
use weft_adapter_crypto::ed25519_spki;
use weft_contracts::{CallServer, Calls, InternalApp};
use weft_domain::canonical;

use crate::calls::Caller;
use crate::hop::peer_key;
use crate::kept_body::CalledOn;
use crate::names::{HOP_CALLER, HOP_PROTO, HOP_VISITOR};
use crate::proxy::{self, plain as text};
use crate::state::RouterState;

/// The server whose router brought a call over the channel, as the key it proved itself with names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hopped {
    pub(crate) server: String,
    pub(crate) address: IpAddr,
}

/// The server an app that is called runs on, as the table lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunsOn {
    server: CallServer,
    /// The key its router must prove itself with.
    key: Vec<u8>,
    /// Whether the table lists the app on more than one server, as while it spreads or moves: the one a call is sent to
    /// may then not take it, so the call is kept until it does (`kept_body`).
    among_others: bool,
}

/// Sends a call `caller` made to `target`, whose app runs on another of the team's servers, to that server's router
/// (`running`), which decides it again.
pub(crate) async fn send(
    state: &RouterState,
    caller: &Caller,
    target: &str,
    on: Option<RunsOn>,
    mut request: Request,
) -> Response {
    let Some(RunsOn { server, key, among_others }) = on else {
        let why = format!(
            "{target} runs on another of the team's servers, whose router has said no key to reach it by."
        );
        return text(StatusCode::SERVICE_UNAVAILABLE, &why);
    };
    let sender = match state.forwarder.connect_hop(server.address, key).await {
        Ok(sender) => sender,
        Err(error) => {
            tracing::error!(
                server = server.id,
                target,
                error,
                "cannot reach another server's router for a call"
            );
            let why =
                format!("{target} runs on another of the team's servers, which cannot be reached right now.");
            return text(StatusCode::SERVICE_UNAVAILABLE, &why);
        }
    };
    let Ok(revision) = HeaderValue::from_str(&caller.revision) else {
        return text(StatusCode::FORBIDDEN, "This app is in none of its team's networks.");
    };
    // Whatever the app wrote here is replaced: only this router says which app called, and no app names a visitor.
    request.headers_mut().insert(HOP_CALLER, revision);
    request.headers_mut().remove(HOP_VISITOR);
    request.headers_mut().remove(HOP_PROTO);
    let path = request.uri().path_and_query().map_or("/", |path| path.as_str()).to_owned();
    let asked = crate::entry::asked_host(request.headers());
    let asked = asked.map_or_else(|| target.to_owned(), |host| host.to_string());
    let called_on = request.extensions_mut().remove::<CalledOn>().filter(|_| among_others);
    tokio::select! {
        // Nothing sends the call again yet, so what is left of it goes, and the answer stands.
        (answer, _left) = proxy::crossing(sender, &path, &asked, request, among_others) => answer,
        // Read by nobody: with the call dropped, its connection to the other router ends.
        () = CalledOn::closed(called_on) => {
            text(StatusCode::BAD_REQUEST, "The app that made this call closed it before it was answered.")
        }
    }
}

/// The server running the app served at `host`: the one at `moved_to` when it moved off this one.
pub(crate) fn running(calls: &Calls, host: &str, moved_to: Option<IpAddr>) -> Option<RunsOn> {
    let at_host = |app: &&InternalApp| app.host.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(host));
    let app = calls.apps.iter().find(at_host);
    let placed = || {
        let id = app?.server.as_deref()?;
        calls.servers.iter().find(|server| server.id == id)
    };
    let server = match moved_to.map(canonical) {
        Some(to) => calls.servers.iter().find(|server| canonical(server.address) == to)?,
        None => placed()?,
    };
    let on: BTreeSet<&String> = app.iter().flat_map(|app| app.server.iter().chain(&app.also_on)).collect();
    let key = ed25519_spki(&server.router_key)?;
    Some(RunsOn { server: server.clone(), key, among_others: on.len() > 1 })
}

/// How this router takes the channel: from the routers of the servers its table lists, each by its key (those carrying
/// calls and those forwarding visitors); not at all while it lists none, or while this router has no key of its own.
/// The newest table, waiting for a change another caller is reading: the one before it may lack the peer asking.
pub(crate) fn listening(state: &RouterState) -> Option<Arc<rustls::ServerConfig>> {
    let hop = state.forwarder.hop()?;
    let allowed: Vec<Vec<u8>> = state.fresh_table(|table| {
        let keys: BTreeSet<&str> = crate::peers::proven(table).map(|(_, key)| key).collect();
        keys.into_iter().filter_map(ed25519_spki).collect()
    });
    if allowed.is_empty() {
        return None;
    }
    match hop.server(allowed) {
        Ok(config) => Some(Arc::new(config)),
        Err(error) => {
            tracing::error!(%error, "cannot take the channel from the team's other routers");
            None
        }
    }
}

/// The server at `address` whose router proved itself with the certificate `certificates` begins with, by this
/// router's table; none for a key it does not list.
pub(crate) fn from(
    state: &RouterState,
    certificates: Option<&[CertificateDer<'_>]>,
    address: IpAddr,
) -> Option<Hopped> {
    let key = peer_key(certificates)?;
    let find = |table: &crate::firewall::Loaded| {
        let mut proven = crate::peers::proven(table);
        let (id, _) = proven.find(|(_, listed)| ed25519_spki(listed).as_ref() == Some(&key))?;
        Some(id.to_owned())
    };
    // A key the table lacks is looked for again in a change another caller is reading, which may add it.
    let server = state.table(find).or_else(|| state.fresh_table(find))?;
    Some(Hopped { server, address })
}

/// Whether the app running `revision` may call from `server`, by this router's table: the channel is believed about
/// which app called only from the server it is placed on and those it spreads to or moves between.
pub(crate) fn runs_on(calls: &Calls, revision: &str, server: &str) -> bool {
    let on = |app: &InternalApp| app.server.iter().chain(&app.also_on).any(|on| on == server);
    calls.apps.iter().any(|app| app.revision == revision && on(app))
}

/// The revision a request over the channel says called, taken off it so no app is ever sent it. Nor is one sent the
/// `Expect` the other router may have added: this router answers it itself, once it reads the body.
pub(crate) fn caller(request: &mut hyper::Request<hyper::body::Incoming>, from: &Hopped) -> Caller {
    let revision = request.headers_mut().remove(HOP_CALLER);
    request.headers_mut().remove(header::EXPECT);
    let revision = revision.and_then(|value| value.to_str().ok().map(str::to_owned)).unwrap_or_default();
    Caller { revision, from: Some(from.clone()) }
}

#[cfg(test)]
#[path = "crossing_tests.rs"]
pub(crate) mod tests;

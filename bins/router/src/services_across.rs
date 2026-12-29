//! An app's connection to a service on another of the team's servers (decision 2051). The router behind the app asks the
//! one where the service runs for it over the channel between routers (`hop`), as a request that switches to
//! `PROTOCOL` and names the app and the service in `HOP_SERVICE`. That router takes it only there, from the server whose
//! key was proven, and only when its own table links the two and says that the app's project calls from that server
//! (`services::Door`). From then on the two connections are one, which each router ends when its own table no longer
//! links the two. A connection crosses once: the router it was sent to sends it on to none.
//!
//! What a visitor or an app writes in that header is nothing: a router takes it off what it sends on. One from before
//! this header does not, and what holds against it is the `Host` (`asked`): a router asking says `HOP_NAME`, and none
//! sends on a request for that name alone. That none of the three hop headers is there is a second guard, which does
//! not hold by itself: before 0.1.11, whoever wrote the request could have them taken off by naming them in
//! `Connection`.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyper::body::Incoming;
use hyper::upgrade::{OnUpgrade, Upgraded};
use hyper_util::rt::TokioIo;
use weft_adapter_crypto::ed25519_spki;
use weft_contracts::{CallServer, ServiceCallerPort};

use crate::forward::{NoChannel, handshake};
use crate::hop::HOP_NAME;
use crate::names::{HOP_CALLER, HOP_PROTO, HOP_SERVICE, HOP_VISITOR};
use crate::services::{Closed, Door};
use crate::state::RouterState;

/// What the channel switches to for a connection to a service.
const PROTOCOL: &str = "weft-service";

const NO_KEY_HERE: &str = "it runs on another server, and this router has no key to reach it by";
const BAD_KEY: &str = "it runs on another server, whose router has said no key to reach it by";
const UNREACHED: &str = "the server it runs on cannot be reached";
const ANOTHER_KEY: &str = "the server it runs on proved itself with another key than its router has said";
const TURNED_AWAY: &str = "the server it runs on turned the channel away, and may have to be updated";
const EARLIER: &str = "the server it runs on has to be updated: its router takes no connection for a service";
const REFUSED: &str = "the server it runs on refuses it";

/// The request for the connection `listed` names.
fn asking(listed: &ServiceCallerPort) -> Result<Request, String> {
    let named = serde_json::to_string(listed).map_err(|e| e.to_string())?;
    // Of `/`, as every one is that names no path.
    let request = Request::builder()
        .header(header::HOST, HOP_NAME)
        .header(header::CONNECTION, "upgrade")
        .header(header::UPGRADE, PROTOCOL)
        .header(HOP_SERVICE, named);
    request.body(Body::empty()).map_err(|e| e.to_string())
}

/// The connection `listed` names, to its service on `server`, or why there is none: within the time another router has
/// to take a connection.
pub(crate) async fn reach(
    state: &RouterState,
    listed: &ServiceCallerPort,
    server: &CallServer,
) -> Result<TokioIo<Upgraded>, Closed> {
    let closed = |why, detail: String| Closed { why, detail: Some(format!("{}: {detail}", server.id)) };
    let reaching = async {
        let key = ed25519_spki(&server.router_key).ok_or(BAD_KEY)?;
        let channel = state.forwarder.channel(server.address, key).await.map_err(|error| match error {
            NoChannel::NoKey => NO_KEY_HERE.into(),
            NoChannel::Unreached(why) => closed(UNREACHED, why),
            NoChannel::AnotherKey(why) => closed(ANOTHER_KEY, why),
            NoChannel::TurnedAway(why) => closed(TURNED_AWAY, why),
        })?;
        // TLS 1.3 tells this end that its key was refused only once it reads: here, the answer.
        let turned_away = |error: String| closed(TURNED_AWAY, error);
        let mut sender = handshake(channel).await.map_err(turned_away)?;
        let request = asking(listed).map_err(|error| closed(UNREACHED, error))?;
        let mut answer =
            sender.send_request(request).await.map_err(|error| turned_away(error.to_string()))?;
        if let Some(why) = answer.headers().get(HOP_SERVICE) {
            return Err(closed(REFUSED, String::from_utf8_lossy(why.as_bytes()).into_owned()));
        }
        if answer.status() != StatusCode::SWITCHING_PROTOCOLS || !switches(answer.headers()) {
            return Err(closed(EARLIER, answer.status().to_string()));
        }
        let service = hyper::upgrade::on(&mut answer).await;
        service.map(TokioIo::new).map_err(|error| closed(UNREACHED, error.to_string()))
    };
    let within = state.waits.connect;
    tokio::time::timeout(within, reaching)
        .await
        .unwrap_or_else(|_| Err(closed(UNREACHED, format!("no answer within {} seconds", within.as_secs()))))
}

/// A connection for a service that another router asks for.
pub(crate) struct Asked {
    listed: ServiceCallerPort,
    app: OnUpgrade,
}

/// What `request`, brought over the channel, asks for, when it is a connection for a service that the router at the
/// other end asks for itself: not one it sends on, for an app or a visitor who wrote all of this.
pub(crate) fn asked(request: &mut hyper::Request<Incoming>) -> Option<Asked> {
    let named = request.headers_mut().remove(HOP_SERVICE)?;
    let headers = request.headers();
    let sent_on = [HOP_CALLER, HOP_VISITOR, HOP_PROTO].iter().any(|name| headers.contains_key(*name));
    let for_a_router = crate::entry::asked_host(headers).is_some_and(|host| host.to_string() == HOP_NAME);
    if sent_on || !for_a_router || !switches(headers) {
        return None;
    }
    let listed = serde_json::from_slice(named.as_bytes()).ok()?;
    Some(Asked { listed, app: hyper::upgrade::on(request) })
}

fn switches(headers: &HeaderMap) -> bool {
    headers.get(header::UPGRADE).is_some_and(|to| to == PROTOCOL)
}

/// Joins the connection the router of the server `from` asks for to the service here, or says why not.
pub(crate) async fn answer(state: Arc<RouterState>, asked: Asked, from: String) -> Response {
    let Asked { listed, app } = asked;
    let door = Door::new(state, listed, Some(from));
    let service = match door.open_here().await {
        Ok(service) => service,
        Err(why) => {
            return (StatusCode::FORBIDDEN, [(HOP_SERVICE, HeaderValue::from_static(why))]).into_response();
        }
    };
    tokio::spawn(async move {
        // The other router may have gone before it read the answer: there is nobody to tell.
        if let Ok(app) = app.await {
            door.pass_on(TokioIo::new(app), service).await;
        }
    });
    let switching = [(header::CONNECTION, "upgrade"), (header::UPGRADE, PROTOCOL)];
    (StatusCode::SWITCHING_PROTOCOLS, switching).into_response()
}

#[cfg(test)]
#[path = "services_across_tests.rs"]
mod tests;

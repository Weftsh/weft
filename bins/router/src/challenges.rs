//! With TLS on, what a request meets before anything else (decision 0018): the authority's HTTP-01 challenges,
//! answered for any host, or sent on to the server an app moved to when this router has no answer (decision 0071),
//! or tried on the other servers of a production spread across them (decision 0178), an app its team stopped as one
//! that runs, since a moved app's names still lead where they did, and a spread's do until it has ended and left;
//! and plain HTTP sent to HTTPS for every host with a certificate, but for the server's own requests (its crons,
//! background jobs and smoke tests), which follow no redirect and never leave the server.

use std::net::IpAddr;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::RouteMove;

use crate::firewall::Loaded;
use crate::https::Secure;
use crate::moving;
use crate::names::CHALLENGE_SENT_ON;
use crate::proxy::plain as text;
use crate::state::RouterState;

/// Where an ACME authority asks for its HTTP-01 answers.
const ACME_CHALLENGES: &str = "/.well-known/acme-challenge/";

/// Whether `request` is an authority's challenge: what routers ask one another over plain HTTP even where they have the
/// channel between them (`asked_there`).
pub(crate) fn is_one(request: &Request) -> bool {
    request.uri().path().starts_with(ACME_CHALLENGES)
}

/// Whether `request` is a challenge another router marked as sent on here: answered where it lands, and never asked of
/// another server, whichever way this router has to one (its part in the edge, a move, a spread).
pub(crate) fn sent_on(request: &Request) -> bool {
    is_one(request) && request.headers().contains_key(CHALLENGE_SENT_ON)
}

/// What a challenge gets that no router asked has the answer to.
pub(crate) fn none_such() -> Response {
    text(StatusCode::NOT_FOUND, "No such challenge.")
}

/// What comes of a request before anything else looks at it.
pub(crate) enum First {
    /// A challenge, or plain HTTP for a host with a certificate: answered.
    Answered(Response),
    /// Anything else, for the rest of the router.
    Carry(Request),
}

/// The answer of the router at `to` to the challenge at `path` for `host`, asked over plain HTTP, as the authority asks
/// and as a server with no certificate yet can answer. That way is in the clear, so it carries the question alone: never
/// a header, a cookie or a body of whoever asked here, who may be anyone signed in to `host` opening the path. `once`
/// marks it, so that the router there sends it on no further.
pub(crate) async fn asked_there(
    state: &RouterState,
    to: IpAddr,
    host: &str,
    path: &str,
    once: bool,
) -> Result<Response, String> {
    let sender = state.forwarder.connect(to, host, true, &state.waits).await?;
    let mut asked = Request::get(path).header(header::HOST, host);
    if once {
        asked = asked.header(CHALLENGE_SENT_ON, "1");
    }
    let asked = asked.body(Body::empty()).map_err(|error| error.to_string())?;
    Ok(moving::send_on(sender, host, asked).await)
}

/// The answer, when the request is a challenge or plain HTTP for a host with a certificate; else the request back.
pub(crate) async fn first(state: &RouterState, request: Request, host: &str) -> First {
    let Some(certificates) = state.certificates.as_ref() else { return First::Carry(request) };
    if let Some(token) = request.uri().path().strip_prefix(ACME_CHALLENGES) {
        if let Some(key_authorization) = weft_ports::Http01::answer(certificates.as_ref(), token) {
            return First::Answered(key_authorization.into_response());
        }
        if sent_on(&request) {
            return First::Answered(none_such());
        }
        let path = request.uri().path();
        // By one table: one read since `edge::to_pass` looked may pass the host on by now.
        let find = |table: &Loaded| match crate::edge::route_or_pass(table, host) {
            Ok(route) => {
                Ok((route.moving.clone(), route.servers.iter().map(|server| server.address).collect()))
            }
            Err(pass) => crate::stopped::challenges_go(table, host).ok_or(pass),
        };
        // A host the table lacks may be in a change another caller is reading (`specs/tla/TableLooks.tla`).
        let known = match state.table(find) {
            Err(None) => state.fresh_table(find),
            known => known,
        };
        return First::Answered(match known {
            Ok((Some(RouteMove::Forwarding { to, .. }), _)) => moving::challenge(state, to, host, path).await,
            Ok((_, servers)) => crate::spread_on::challenge(state, &servers, host, path).await,
            Err(pass) => match crate::edge::late(state, pass, host, &request) {
                Some(to) => crate::edge::send_on(state, &to, host, request).await,
                None => none_such(),
            },
        });
    }
    if request.extensions().get::<Secure>().is_some()
        || !certificates.has(host)
        || crate::firewall::from_ourselves(state, host, &request)
    {
        return First::Carry(request);
    }
    First::Answered(to_https(host, &request))
}

/// Sends whoever asks for `request` over plain HTTP to the same address over HTTPS.
pub(crate) fn to_https(host: &str, request: &Request) -> Response {
    let path = request.uri().path_and_query().map_or("/", |p| p.as_str());
    let to = format!("https://{host}{path}");
    (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, to)]).into_response()
}

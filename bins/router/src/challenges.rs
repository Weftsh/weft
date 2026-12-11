//! With TLS on, what a request meets before anything else (decision 0018): the authority's HTTP-01 challenges,
//! answered for any host, or sent on to the server an app moved to when this router has no answer (decision 0071),
//! or tried on the other servers of a production spread across them (decision 0178);
//! and plain HTTP sent to HTTPS for every host with a certificate, but for the server's own requests (its crons,
//! background jobs and smoke tests), which follow no redirect and never leave the server.

use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::https::Secure;
use crate::moving;
use crate::state::RouterState;

/// Where an ACME authority asks for its HTTP-01 answers.
const ACME_CHALLENGES: &str = "/.well-known/acme-challenge/";

/// What comes of a request before anything else looks at it.
pub(crate) enum First {
    /// A challenge, or plain HTTP for a host with a certificate: answered.
    Answered(Response),
    /// Anything else, for the rest of the router.
    Carry(Request),
}

/// The answer, when the request is a challenge or plain HTTP for a host with a certificate; else the request back.
pub(crate) async fn first(state: &RouterState, request: Request, host: &str) -> First {
    let Some(certificates) = state.certificates.as_ref() else { return First::Carry(request) };
    if let Some(token) = request.uri().path().strip_prefix(ACME_CHALLENGES) {
        if let Some(key_authorization) = weft_ports::Http01::answer(certificates.as_ref(), token) {
            return First::Answered(key_authorization.into_response());
        }
        return First::Answered(match moving::forwarding_to(state, host) {
            Some(to) => moving::challenge(state, to, host, request).await,
            None => crate::spread_on::challenge(state, host, request).await,
        });
    }
    if request.extensions().get::<Secure>().is_some()
        || !certificates.has(host)
        || crate::firewall::from_ourselves(state, host, &request)
    {
        return First::Carry(request);
    }
    let path = request.uri().path_and_query().map_or("/", |p| p.as_str());
    let to = format!("https://{host}{path}");
    First::Answered((StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, to)]).into_response())
}

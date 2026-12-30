//! Weft's demo team (decision 2431): made-up samples anyone may look at, where the operator turned it on. A request that
//! acts for it is answered here, in front of the idempotency keys, the analytics and every handler, from the request and
//! the time alone: nothing here is given a store to read, and nothing goes on from here.

mod who;

use std::sync::Arc;

use axum::Json;
use axum::extract::{MatchedPath, Request};
use axum::http::header::{HeaderValue, RETRY_AFTER};
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::Argon2id;
use weft_contracts::{ErrorCode, Operation, demo, operation_at};

use crate::config::Config;
use crate::http::Failure;
use crate::reviewer::Reviewer;
use crate::state::{AppState, Stores};
use crate::visitors::Visitor;

/// What the session cookie of a browser in the demo starts with, as no sign-in's does. It is no secret: whoever sends it
/// is answered what everyone is.
const SESSION: &str = "demo_";

/// How many requests a minute the demo takes from one address. Its team's limit would be all its visitors' together.
const A_MINUTE: u32 = 300;

/// What a request of the demo's is told past the token check, where none comes.
pub(crate) const NO_FURTHER: &str = "Weft's demo is answered from samples, and reaches nothing else";

/// The demo as the operator set it.
#[derive(Debug, Clone, Default)]
pub struct Demo {
    /// Whether anyone may look around it.
    pub on: bool,
    /// Tells its reviewer by an email and a password (decision 2432); `None` lets nobody sign in to it.
    pub reviewer: Option<Arc<Reviewer>>,
}

impl Demo {
    /// The control plane says as it starts that the demo is on, and nothing of its reviewer.
    pub(crate) fn of(config: &Config) -> Self {
        if config.demo {
            tracing::info!("the demo is on (WEFT_DEMO): anyone may look around a team of made-up samples");
        }
        let reviewer = config.reviewer.as_ref().map(|set| Arc::new(Reviewer::of(set, Arc::new(Argon2id))));
        Self { on: config.demo, reviewer }
    }
}

/// Whether a browser with `session` for its sign-in is in the demo.
pub(crate) fn is_the_demos(session: &str) -> bool {
    session.starts_with(SESSION)
}

/// What the demo answers to `request`: a sample where the contract lists the operation, and a refusal to every other.
/// `None` for a route that is no operation, such as the one a folder's archive is sent to: this session is nobody's there.
pub(crate) fn answer<S: Stores>(state: &AppState<S>, request: &Request) -> Option<Response> {
    let visitor = Visitor(state.visitors.address(request.extensions(), request.headers()));
    if let Err(wait) = state.visitors.take("demo", visitor, A_MINUTE, state.clock.now()) {
        return Some(too_many(wait));
    }
    let path = request.extensions().get::<MatchedPath>()?;
    let operation = operation_at(request.method().as_str(), path.as_str())?;
    Some(match operation.id {
        "auth.whoami" if demo::answers(operation) => Json(who::sample()).into_response(),
        _ => refused(operation, &state.public_url),
    })
}

/// 403, with what the operation would do and where to sign in to do it.
fn refused(operation: &Operation, public_url: &str) -> Response {
    let why = format!(
        "This is Weft's demo, where only sample data can be looked at. What you asked for is not in it: \"{}\". Sign in \
         with GitHub to do it in a team of your own: {public_url}/v1/auth/github",
        operation.summary
    );
    Failure::new(ErrorCode::Forbidden, why).into_response()
}

/// 429 for an address that has asked the demo more than it may, with how many seconds to wait.
fn too_many(wait: u64) -> Response {
    let seconds = if wait == 1 { "second" } else { "seconds" };
    let why = format!(
        "too many requests from this address: the demo takes {A_MINUTE} a minute, try again in {wait} {seconds}"
    );
    let mut response = Failure::new(ErrorCode::RateLimited, why).into_response();
    response.headers_mut().insert(RETRY_AFTER, HeaderValue::from(wait));
    response
}

#[cfg(test)]
mod tests;

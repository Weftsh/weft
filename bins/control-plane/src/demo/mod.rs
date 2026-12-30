//! Weft's demo team (decision 2431): made-up samples anyone may look at, where the operator turned it on. A request that
//! acts for it is answered here, in front of the idempotency keys, the analytics and every handler, from the request and
//! the time alone: nothing here is given a store to read, and nothing goes on from here.

mod build_logs;
mod deployments;
mod names;
mod projects;
mod who;

use axum::Json;
use axum::extract::{MatchedPath, Request};
use axum::http::Uri;
use axum::http::header::{HeaderValue, RETRY_AFTER};
use axum::response::{IntoResponse, Response};
use weft_contracts::{ErrorCode, Operation, demo, operation_at};
use weft_domain::{Timestamp, transforms};
use weft_ports::Tokens;

use crate::config::Config;
use crate::http::Failure;
use crate::inputs::said_in_query;
use crate::state::{AppState, Stores};
use crate::visitors::Visitor;

/// What the session cookie of a browser in the demo starts with, as no sign-in's does. It is no secret: whoever sends it
/// is answered what everyone is.
const SESSION: &str = "demo_";

/// How many requests a minute the demo takes from one address. Its team's limit would be all its visitors' together.
const A_MINUTE: u32 = 300;

/// What a request of the demo's is told past the token check, where none comes.
pub(crate) const NO_FURTHER: &str = "Weft's demo is answered from samples, and reaches nothing else";

/// Whether the operator turned the demo on; the control plane says so as it starts.
pub(crate) fn turned_on(config: &Config) -> bool {
    if config.demo {
        tracing::info!("the demo is on (WEFT_DEMO): anyone may look around a team of made-up samples");
    }
    config.demo
}

/// Whether a browser with `session` for its sign-in is in the demo.
pub(crate) fn is_the_demos(session: &str) -> bool {
    session.starts_with(SESSION)
}

/// The session of a browser that comes to look around: new each time, as each sign-in has a mark of its own (decision
/// 0259).
pub(crate) fn session(tokens: &dyn Tokens) -> String {
    format!("{SESSION}{}", tokens.issue())
}

/// The mark of a sign-in whose session is `session`: the demo's says that it is, so a page knows before anything has
/// answered, and asks for nothing the demo would refuse.
pub(crate) fn mark(session: &str, digest: String) -> String {
    if is_the_demos(session) { format!("{SESSION}{digest}") } else { digest }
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
    let sample =
        demo::answers(operation).then(|| sample(operation, request.uri(), state.clock.now())).flatten();
    Some(sample.unwrap_or_else(|| refused(operation, &state.public_url)))
}

/// What the demo answers to `operation` at `now`, a mistake in the request refused as a real team's is; `None` where it
/// has no sample.
fn sample(operation: &Operation, uri: &Uri, now: Timestamp) -> Option<Response> {
    if let Err(why) = said_in_query(operation, uri) {
        return Some(Failure::new(ErrorCode::InvalidInput, why).into_response());
    }
    let said = |input| in_path(operation, uri.path(), input);
    Some(match operation.id {
        "auth.whoami" => Json(who::sample()).into_response(),
        "projects.list" => Json(projects::list(now)).into_response(),
        "projects.get" => projects::one(&said("name"), now).map(Json).into_response(),
        "deployments.list" => {
            let project = projects::called(&said("name"), now);
            project.map(|project| Json(deployments::of(&project, now))).into_response()
        }
        "deployments.logs" => match build_logs::Asked::of(uri) {
            Ok(asked) => projects::called(&said("name"), now)
                .and_then(|project| deployments::named(&project, &said("id")))
                .map(|deployment| Json(build_logs::read(deployment, &asked, now)))
                .into_response(),
            Err(refused) => refused.into_response(),
        },
        _ => return None,
    })
}

/// What `path` says for `input`, which `operation` reads there.
fn in_path(operation: &Operation, path: &str, input: &str) -> String {
    let held = format!("{{{input}}}");
    let said = operation.path.split('/').zip(path.split('/')).find(|(part, _)| *part == held);
    // A `+` is one in a path, unlike in a query string.
    said.map(|(_, text)| transforms::decoded(&text.replace('+', "%2B"))).unwrap_or_default()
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
mod samples_tests;
#[cfg(test)]
mod tests;

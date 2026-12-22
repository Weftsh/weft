//! Whoever was let in, judged again while their connection lasts. The gate judges each request by the newest routing
//! table, but a WebSocket, or a stream of events, goes on long after the request it came in on: one opened with a
//! share link, a bypass token or a member's session kept bringing the app's data once the link or token was revoked
//! or the member removed. So each is judged again at every round (`rounds`: as the table changes, and once a minute),
//! and closed once the same request would be turned away. A session is judged as it was when it let them in, by the
//! policy and the members as they are: a browser renews it every hour without the page knowing (decision 0072).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, header};
use axum::response::Response;
use hyper::body::{Bytes, Frame};
use weft_contracts::{BYPASS_HEADER, HostRoute, RouteEnvironment, SHARE_COOKIE};
use weft_domain::{Decision, Timestamp};

use super::{Asked, bypass, decision, session, shared};
use crate::cookies::{cookie, own};
use crate::state::RouterState;

/// What let a request in, kept with a connection that outlives it.
#[derive(Clone)]
pub(crate) struct LetIn(Arc<Kept>);

struct Kept {
    state: Arc<RouterState>,
    host: String,
    project: String,
    /// The request's own credentials, and nothing else of it.
    headers: HeaderMap,
    /// Whether the gate judged it by them: not a call a private network let in, nor the server's own.
    a_visitor: bool,
    at: Timestamp,
}

impl LetIn {
    /// What let `asked` in to `route`, which the gate has just done.
    pub(crate) fn of(state: &Arc<RouterState>, route: &HostRoute, asked: &Asked<'_>) -> Self {
        let credentials =
            asked.headers.iter().filter(|(name, _)| *name == header::COOKIE || *name == BYPASS_HEADER);
        Self(Arc::new(Kept {
            state: Arc::clone(state),
            host: route.host.clone(),
            project: route.project.clone(),
            headers: credentials.map(|(name, value)| (name.clone(), value.clone())).collect(),
            a_visitor: !asked.this_server && asked.internal.is_none(),
            at: state.clock.now(),
        }))
    }

    /// Goes with `request` to the app if it asks to switch to another protocol, for `proxy` to judge the connection by.
    pub(crate) fn stay_with(&self, request: &mut Request) {
        if request.headers().contains_key(header::UPGRADE) {
            request.extensions_mut().insert(self.clone());
        }
    }

    /// Whether the same request would be let in now: never once no route leads from the host to the project.
    fn still(&self) -> bool {
        let Kept { state, host, project, headers, a_visitor, at } = &*self.0;
        let route = state.table(|table| {
            let mut routes = table.routes.iter().chain(&table.private);
            routes.find(|route| route.host.eq_ignore_ascii_case(host) && route.project == *project).cloned()
        });
        route.is_some_and(|route| !a_visitor || opens(state, &route, headers, *at))
    }

    /// Cuts `response` short once whoever asked for it would no longer be let in, if it is a stream of events: any other
    /// ends by itself.
    pub(crate) fn end_with(self, response: &mut Response) {
        let kind = response.headers().get(header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok());
        if kind.is_some_and(|kind| kind.starts_with("text/event-stream")) {
            let body = std::mem::replace(response.body_mut(), Body::empty());
            *response.body_mut() =
                Body::new(Stream { body, let_in: Box::pin(LetIn::taken_back(Some(self))), cut: false });
        }
    }

    /// Ends once whoever was let in no longer would be; never for a connection nobody judged.
    pub(crate) async fn taken_back(let_in: Option<Self>) {
        let Some(let_in) = let_in else { return std::future::pending().await };
        // Listening before the first look: the table may change between the two, and may have since the gate's.
        let mut rounds = let_in.0.state.rounds.again.subscribe();
        while let_in.still() {
            if rounds.changed().await.is_err() {
                return std::future::pending().await;
            }
        }
        eprintln!(
            "weft router closed a connection to {}: whoever opened it is no longer let in",
            let_in.0.host
        );
    }
}

/// Whether what `headers` hold opens `route` now, in the order the gate asks (`judge`), a session as it was `at`.
fn opens(state: &RouterState, route: &HostRoute, headers: &HeaderMap, at: Timestamp) -> bool {
    let policy = state.access_of(&route.project);
    let production = route.environment == RouteEnvironment::Production;
    if production && !policy.protect_production {
        return true;
    }
    let link = || shared(state, route, &policy, cookie(headers, &own(state, SHARE_COOKIE))?);
    if !production && link().is_some() {
        return true;
    }
    let person = state.sign_in().and_then(|sign_in| {
        let grant = session(state, &sign_in, route, headers, at)?;
        Some(matches!(decision(state, &sign_in, route, &grant, &policy), Decision::Allow(_)))
    });
    person.unwrap_or_else(|| bypass(state, route, headers, production).is_some())
}

struct Stream {
    body: Body,
    let_in: Pin<Box<dyn Future<Output = ()> + Send>>,
    cut: bool,
}

impl hyper::body::Body for Stream {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        if self.cut {
            return Poll::Ready(None);
        }
        if self.let_in.as_mut().poll(cx).is_ready() {
            self.cut = true;
            return Poll::Ready(Some(Err(axum::Error::new("whoever asked for this is no longer let in"))));
        }
        Pin::new(&mut self.body).poll_frame(cx)
    }
}

#[cfg(test)]
#[path = "let_in_tests.rs"]
mod tests;

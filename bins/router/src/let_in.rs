//! Whoever was let in, judged again while their connection lasts. The gate judges each request by the newest routing
//! table, but a WebSocket, or an answer with no end, goes on long after the request it came in on: one opened with a
//! share link, a bypass token or a member's session kept bringing the app's data once the link or token was revoked
//! or the member removed. So each is judged again at every round (`rounds`: as the table changes, and once a minute),
//! and closed once the same request would be turned away. A stream of events is one way to answer with no end, and an
//! app may name any other, so every answer that does not say its length is judged: most are pages that end first. A
//! session is judged as it was when it let them in, by the policy and the members as they are: a browser renews it every
//! hour without the page knowing (decision 0072). What came through a service's door is judged so too, by its password.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, header};
use axum::response::Response;
use hyper::body::{Body as _, Bytes, Frame};
use tokio::sync::watch;
use weft_contracts::{BYPASS_HEADER, HostRoute, RouteEnvironment, SHARE_COOKIE};
use weft_domain::{Decision, Timestamp};

use super::{Asked, By, bypass, decision, session, shared};
use crate::cookies::{cookie, own};
use crate::service_hosts::ServiceHost;
use crate::state::RouterState;

/// How the type of a stream of events begins, in either case.
const EVENTS: &[u8] = b"text/event-stream";

/// What let a request in, kept with a connection that outlives it.
#[derive(Clone)]
pub(crate) struct LetIn(Arc<Kept>);

struct Kept {
    state: Arc<RouterState>,
    by: Judge,
    /// The rounds since before it was judged.
    rounds: watch::Receiver<()>,
}

/// What let it in, by which it is judged again.
enum Judge {
    Gate(Visit),
    /// The door of a service, by the password that opened it.
    Door(ServiceHost),
}

/// A visit to an app, as the gate let it in.
struct Visit {
    /// The route it came in on.
    route: HostRoute,
    /// The request's own credentials, and nothing else of it.
    headers: HeaderMap,
    /// Whether the gate judged it by them: not a call a private network let in, nor the server's own.
    a_visitor: bool,
    at: Timestamp,
}

impl LetIn {
    /// What `asked` comes to `route` with. Taken before the gate judges it, so that a round while it does counts, and
    /// nothing is judged a second time until there is one.
    pub(crate) fn of(state: &Arc<RouterState>, route: &HostRoute, asked: &Asked<'_>) -> Self {
        let credentials =
            asked.headers.iter().filter(|(name, _)| *name == header::COOKIE || *name == BYPASS_HEADER);
        let visit = Visit {
            route: route.clone(),
            headers: credentials.map(|(name, value)| (name.clone(), value.clone())).collect(),
            a_visitor: !asked.this_server && asked.internal.is_none(),
            at: state.clock.now(),
        };
        Self::by(state, Judge::Gate(visit))
    }

    /// What came through the door of `service`. Taken before the table is asked for the last time whether it stands.
    pub(crate) fn through_the_door(state: &Arc<RouterState>, service: &ServiceHost) -> Self {
        Self::by(state, Judge::Door(service.clone()))
    }

    fn by(state: &Arc<RouterState>, by: Judge) -> Self {
        Self(Arc::new(Kept { state: Arc::clone(state), by, rounds: state.rounds.again.subscribe() }))
    }

    /// Goes with `request` to the app if it asks to switch to another protocol, for `proxy` to judge the connection by.
    pub(crate) fn stay_with(&self, request: &mut Request) {
        if request.headers().contains_key(header::UPGRADE) {
            request.extensions_mut().insert(self.clone());
        }
    }

    /// Whether the same request would be let in now. Never, once no route leads from the host to the project; but an
    /// answer that may well end by itself (not `endless`) is not cut for that alone, only once its own route would no
    /// longer open: the agent lets an app finish what it is answering before it stops one nothing routes to.
    fn still(&self, endless: bool) -> bool {
        let Kept { state, by, .. } = &*self.0;
        let Visit { route, headers, a_visitor, at } = match by {
            Judge::Gate(visit) => visit,
            Judge::Door(service) => return state.table(|table| service.stands(table)),
        };
        state.table(|table| {
            let mut routes = table.routes.iter().chain(&table.private);
            let same =
                |now: &&HostRoute| now.host.eq_ignore_ascii_case(&route.host) && now.project == route.project;
            let route = routes.find(same).or_else(|| (!endless).then_some(route));
            route.is_some_and(|route| !a_visitor || opens((state, table), route, headers, *at))
        })
    }

    /// Cuts the app's `response` short once whoever asked for it would no longer be let in, unless it says how long it
    /// is: that one ends by itself. A stream of events is cut whatever it says.
    pub(crate) fn end_with(self, response: &mut Response) {
        let (headers, body) = (response.headers(), response.body());
        let kind = headers.get(header::CONTENT_TYPE).map(|kind| kind.as_bytes());
        let endless = kind
            .and_then(|kind| kind.get(..EVENTS.len()))
            .is_some_and(|start| start.eq_ignore_ascii_case(EVENTS));
        let ends = headers.contains_key(header::CONTENT_LENGTH)
            || body.size_hint().exact().is_some()
            || body.is_end_stream();
        if endless || !ends {
            let body = std::mem::replace(response.body_mut(), Body::empty());
            let let_in = Box::pin(self.turned_away(endless));
            *response.body_mut() = Body::new(Stream { body, let_in, cut: false });
        }
    }

    /// Ends once whoever was let in no longer would be; never for a connection nobody judged.
    pub(crate) async fn taken_back(let_in: Option<Self>) {
        match let_in {
            Some(let_in) => let_in.turned_away(true).await,
            None => std::future::pending().await,
        }
    }

    /// Ends at the first round at which it is not let in any more (`still`).
    async fn turned_away(self, endless: bool) {
        let mut rounds = self.0.rounds.clone();
        while rounds.changed().await.is_ok() {
            if !self.still(endless) {
                match &self.0.by {
                    Judge::Gate(Visit { route: HostRoute { host, project, revision, .. }, .. }) => {
                        tracing::info!(
                            host,
                            project,
                            revision,
                            "closed a connection whose visitor is no longer let in"
                        );
                    }
                    Judge::Door(service) => {
                        let service = service.id();
                        tracing::info!(
                            service,
                            "closed a connection to a service that its password no longer opens"
                        );
                    }
                }
                return;
            }
        }
        std::future::pending::<()>().await;
    }
}

/// Whether what `headers` hold opens `route` now, in the order the gate asks (`judge`), a session as it was `at`.
fn opens((state, table): By<'_>, route: &HostRoute, headers: &HeaderMap, at: Timestamp) -> bool {
    let policy = table.access_of(&route.project);
    let production = route.environment == RouteEnvironment::Production;
    if production && !policy.protect_production {
        return true;
    }
    let link = || shared((state, table), route, &policy, cookie(headers, &own(state, SHARE_COOKIE))?);
    if !production && link().is_some() {
        return true;
    }
    let person = table.sign_in.as_ref().and_then(|sign_in| {
        let grant = session((state, table), sign_in, route, headers, at)?;
        Some(matches!(decision(state, sign_in, route, &grant, &policy), Decision::Allow(_)))
    });
    person.unwrap_or_else(|| bypass((state, table), route, headers, production).is_some())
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

    fn is_end_stream(&self) -> bool {
        self.cut || self.body.is_end_stream()
    }
}

#[cfg(test)]
#[path = "let_in_tests.rs"]
mod tests;

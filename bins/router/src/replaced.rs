//! A request that waits for an app to start here (one that just moved here, or whose server restarted) when the app's next
//! deploy goes live. The agent starts no revision the table no longer routes, so what it waits for never comes: it was
//! told to try again once the longest wait was over, with the new deploy serving beside it. It is matched again
//! instead, from the start and by the newest table (`MatchAgain` in `specs/tla/Replicas.tla`), as what came with the build
//! it was matched to, its routes and its middleware, is not the next one's.

use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::Request;
use axum::response::Response;
use hyper::body::{Frame, SizeHint};
use weft_contracts::HostRoute;

use crate::firewall::ThisServer;
use crate::load::Matched;
use crate::serve::{Target, by_route};
use crate::state::RouterState;

/// On a request that may wait for its app to start, and on those the router makes for it: its body, until an app
/// begins to read it, and whether its app was replaced before it was sent there.
#[derive(Clone)]
pub(crate) struct Unsent {
    /// Whether it is this server's own request (a cron or a job), which alone matches a private project.
    ours: bool,
    kept: Arc<Mutex<Kept>>,
}

struct Kept {
    body: Option<Body>,
    replaced: bool,
}

impl Unsent {
    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the newest table serves another revision here than `target`'s, which the request waits for: that one is
    /// not started any more.
    pub(crate) fn replaced(&self, target: &Target<'_>) -> bool {
        let replaced = newest(target.state, target.host, target.route, self.ours).is_some();
        self.kept().replaced |= replaced;
        replaced
    }

    /// The body, where the request is to be matched again and nobody has read any of it.
    fn back(&self) -> Option<Body> {
        let mut kept = self.kept();
        if kept.replaced { kept.body.take() } else { None }
    }
}

/// The route that took the place of `route` at `host`, of the same project and served here.
fn newest(state: &RouterState, host: &str, route: &HostRoute, ours: bool) -> Option<(HostRoute, Matched)> {
    let (newest, matched, ..) = state.match_route(host, ours).ok()?;
    let replaced = newest.project == route.project && newest.revision != route.revision;
    matched.filter(|_| replaced).map(|matched| (newest, matched))
}

/// The answer for a request whose host is `route`'s, or by the time its app has started, that of the route in its place.
pub(crate) async fn for_route(
    state: &Arc<RouterState>,
    host: &str,
    mut route: HostRoute,
    mut matched: Matched,
    mut request: Request,
) -> Response {
    let ours = request.extensions().get::<ThisServer>().is_some();
    while waits_for_its_app(state, &route) {
        let (parts, body) = request.into_parts();
        let (hint, empty) = (body.size_hint(), body.is_end_stream());
        let unsent = Unsent { ours, kept: Arc::new(Mutex::new(Kept { body: Some(body), replaced: false })) };
        let lent = Lent { hint, body: None, from: unsent.clone() };
        let lent = if empty { Body::empty() } else { Body::new(lent) };
        let mut first = Request::from_parts(parts.clone(), lent);
        first.extensions_mut().insert(unsent.clone());
        let answer = by_route(state, host, route.clone(), matched, first).await;
        let Some(body) = unsent.back() else { return answer };
        let Some(next) = newest(state, host, &route, ours) else { return answer };
        (route, matched) = next;
        request = Request::from_parts(parts, body);
    }
    by_route(state, host, route, matched, request).await
}

/// Whether nothing of an app that runs is up here for `route`.
fn waits_for_its_app(state: &RouterState, route: &HostRoute) -> bool {
    !state.has_replica(route) && state.compiled(route).is_ok_and(|build| build.spec.web().is_some())
}

/// A request's body, taken by whoever first reads it.
struct Lent {
    hint: SizeHint,
    body: Option<Body>,
    from: Unsent,
}

impl HttpBody for Lent {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        if self.body.is_none() {
            let taken = self.from.kept().body.take();
            self.body = taken;
        }
        self.body.as_mut().map_or(Poll::Ready(None), |body| Pin::new(body).poll_frame(cx))
    }

    fn is_end_stream(&self) -> bool {
        self.body.as_ref().is_some_and(HttpBody::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        self.body.as_ref().map_or_else(|| self.hint, HttpBody::size_hint)
    }
}

#[cfg(test)]
#[path = "replaced_tests.rs"]
mod tests;

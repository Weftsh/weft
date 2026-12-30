//! The requests a server's router has and has not answered yet, each with since when: what a step that waits in vain for
//! an answer says of the request, so that its log names the server to look at.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use hyper::body::{Frame, SizeHint};
use tokio::time::Instant;

/// Those at one server's router.
#[derive(Debug, Clone, Default)]
pub(crate) struct UnderWay(Arc<Mutex<Requests>>);

#[derive(Debug, Default)]
struct Requests {
    /// How many there have been, which numbers the next.
    came: u64,
    since: BTreeMap<u64, Instant>,
}

/// One request at a router, until dropped: its answer has gone back whole, or whoever sent it has gone.
#[derive(Debug)]
pub(super) struct Asked {
    at: UnderWay,
    number: u64,
}

impl UnderWay {
    fn requests(&self) -> MutexGuard<'_, Requests> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One more, from now until what this returns is dropped.
    pub(super) fn asked(&self) -> Asked {
        let mut requests = self.requests();
        requests.came += 1;
        let number = requests.came;
        // Only told: how long it has waited. No wait ends by it.
        // ast-grep-ignore: step-limit-counts-a-halt
        requests.since.insert(number, Instant::now());
        Asked { at: self.clone(), number }
    }

    /// How long the one that came first has waited.
    fn longest(&self) -> Option<Duration> {
        self.requests().since.values().map(Instant::elapsed).max()
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.at.requests().since.remove(&self.number);
    }
}

/// The layer that notes them, in front of a router that listens.
pub(super) async fn note(State(at): State<UnderWay>, request: Request, next: Next) -> Response {
    let asked = at.asked();
    next.run(request).await.map(|body| Body::new(Answering { body, _until_the_last: asked }))
}

/// An answer's body, under way until it is dropped. All else is as the body itself says it: without its length the
/// answer would go out in chunks, as the real router's does not.
struct Answering {
    body: Body,
    _until_the_last: Asked,
}

impl HttpBody for Answering {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// How long the request that waits has waited at each of `servers`, the longest first: one sent on from a server to
/// another waits at both, and the last named is the one it got to.
pub(super) fn waiting<'a>(servers: impl IntoIterator<Item = (&'a str, &'a UnderWay)>) -> String {
    let waits = servers.into_iter().filter_map(|(id, at)| Some((at.longest()?, id)));
    let mut waits: Vec<(Duration, &str)> = waits.collect();
    waits.sort_by(|one, other| other.cmp(one));
    let said: Vec<String> =
        waits.iter().map(|(waited, id)| format!("{:.1} s at {id}", waited.as_secs_f64())).collect();
    match said.is_empty() {
        true => "none waits at a server".to_owned(),
        false => format!("the last has waited {}", said.join(", of which ")),
    }
}

#[cfg(test)]
#[path = "under_way_tests.rs"]
mod tests;

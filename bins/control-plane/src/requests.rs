//! Each request's id: made here and never taken from who asks, in the span of every line written for the request, and on
//! what error tracking is told of it, so that one is found from the other.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use tracing::Instrument;

use crate::state::{AppState, Stores};

tokio::task_local! {
    static ID: String;
}

/// Outside every other layer: the request, all of it, in a span with its id and method. Never the path as asked, which
/// can carry names. A call that MCP passes on to the API is part of the request it came in.
pub(crate) async fn in_its_span<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let id = state.ids.next("req");
    let span = tracing::info_span!("request", %id, method = request.method().as_str());
    ID.scope(id, next.run(request)).instrument(span).await
}

/// The id of the request being answered; none outside one.
pub(crate) fn id() -> Option<String> {
    ID.try_with(Clone::clone).ok()
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;

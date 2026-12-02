//! Product analytics (decision 0028): every successful operation is an event named by its id in the contract
//! (the PRD's gate, "PostHog event for every new user action"), and the funnel's steps the control plane sees
//! (`signed_in`, `server_connected`, `live_url`). Off unless the operator sets a PostHog key: a self-hosted
//! control plane sends nothing anywhere. Events go by team, never by a person's name or login, and are sent
//! on the side: a failure is logged and changes nothing a request does.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use weft_contracts::operation_at;
use weft_domain::{Caller, Captured};
use weft_ports::{Analytics, AnalyticsError};

use crate::state::{AppState, Stores};

/// `Analytics` with a boxed future, so the state can hold any of them.
pub(crate) trait Capture: Send + Sync {
    fn capture_boxed(
        &self,
        events: Vec<Captured>,
    ) -> Pin<Box<dyn Future<Output = Result<(), AnalyticsError>> + Send + '_>>;
}

impl<T: Analytics> Capture for T {
    fn capture_boxed(
        &self,
        events: Vec<Captured>,
    ) -> Pin<Box<dyn Future<Output = Result<(), AnalyticsError>> + Send + '_>> {
        Box::pin(self.capture(events))
    }
}

impl<S: Stores> AppState<S> {
    /// Sends `event` for the team, with `properties`, on the side.
    pub(crate) fn capture(&self, event: &str, properties: BTreeMap<String, String>) {
        let Some(analytics) = self.analytics.clone() else { return };
        let captured = Captured {
            event: event.to_owned(),
            distinct_id: self.team.to_string(),
            properties,
            at: self.clock.now(),
        };
        tokio::spawn(async move {
            if let Err(error) = analytics.capture_boxed(vec![captured]).await {
                eprintln!("analytics: {error}");
            }
        });
    }
}

/// Wraps every API route: a request that succeeds is the event its operation's id names, with who made it
/// (the operator's token or a member's).
pub(crate) async fn capture_operations<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let operation = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|path| operation_at(request.method().as_str(), path.as_str()));
    let by = match request.extensions().get::<Caller>() {
        Some(Caller::Member(_)) => "member",
        _ => "operator",
    };
    let response = next.run(request).await;
    if let Some(operation) = operation.filter(|_| response.status().is_success()) {
        state.capture(operation.id, BTreeMap::from([("by".to_owned(), by.to_owned())]));
    }
    response
}

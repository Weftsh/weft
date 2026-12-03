//! Product analytics (decision 0028): every successful operation is an event named by its id in the contract
//! (the PRD's gate, "PostHog event for every new user action"), and the funnel's steps the control plane sees
//! (`signed_in`, `server_connected`, `live_url`). The same layer keeps the audit trail: every change a person
//! makes goes in the activity log under who made it (decision 0029). Off unless the operator sets a PostHog key: a self-hosted
//! control plane sends nothing anywhere. Events go by team, never by a person's name or login, and are sent
//! on the side: a failure is logged and changes nothing a request does.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use weft_contracts::{Method, operation_at};
use weft_domain::{Activity, Caller, Captured, TeamId};
use weft_ports::{ActivityStore, Analytics, AnalyticsError};

use crate::http::Team;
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
    /// Sends `event` for `team`, with `properties`, on the side.
    pub(crate) fn capture(&self, team: &TeamId, event: &str, properties: BTreeMap<String, String>) {
        let Some(analytics) = self.analytics.clone() else { return };
        let captured = Captured {
            event: event.to_owned(),
            distinct_id: team.to_string(),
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

/// Marks a dry run's answer (in the response's extensions, which never leave the server): it changed
/// nothing, so the audit trail writes it down as not done, and its event says it was a dry run.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DryRun;

/// Wraps every API route: a request that succeeds is the event its operation's id names, with who made it
/// (the operator's token or a member's), and a change it made goes in the audit trail.
pub(crate) async fn capture_operations<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let operation = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|path| operation_at(request.method().as_str(), path.as_str()));
    let caller = request.extensions().get::<Caller>().cloned().unwrap_or(Caller::Operator);
    let team = request.extensions().get::<Team>().map_or_else(TeamId::first, |Team(team)| team.clone());
    let by = match caller {
        Caller::Operator => "operator",
        Caller::Member(_) => "member",
        Caller::Agent { .. } => "agent",
        Caller::App(_) => "app",
    };
    // An app's own requests (its background jobs) are its traffic, not a change to the team's setup: however many
    // it sends, neither the audit trail nor analytics hear of them (decision 0057).
    let traffic = matches!(caller, Caller::App(_));
    let who = caller.named();
    let path = request.uri().path().to_owned();
    let response = next.run(request).await;
    if let Some(operation) = operation.filter(|_| response.status().is_success() && !traffic) {
        let dry_run = response.extensions().get::<DryRun>().is_some();
        let mut properties = BTreeMap::from([("by".to_owned(), by.to_owned())]);
        if dry_run {
            properties.insert("dry_run".to_owned(), "true".to_owned());
        }
        state.capture(&team, operation.id, properties);
        if operation.method != Method::Get {
            audit(&state, &team, who, operation.id, &path, dry_run).await;
        }
    }
    response
}

/// The audit trail (decision 0029): a change, by whom, as the operation and the path it named, or a dry run
/// of one, written down as not done. Never a body, so never a variable's value. A trail that cannot be written is logged: the change itself stands.
async fn audit<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    who: String,
    operation: &str,
    path: &str,
    dry_run: bool,
) {
    let what = if dry_run {
        format!("{operation} {path} (dry run, not done)")
    } else {
        format!("{operation} {path}")
    };
    let entry = Activity {
        team: team.clone(),
        at: state.clock.now(),
        by: who,
        what,
        why: String::new(),
        done: !dry_run,
    };
    if let Err(error) = state.activity.record(entry).await {
        eprintln!("audit trail: {error}");
    }
}

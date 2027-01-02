//! Product analytics (decision 0028): every successful operation is an event named by its id in the contract
//! (the PRD's gate, "PostHog event for every new user action"), and the funnel's steps the control plane sees
//! (`signed_in`, `user_signed_up`, `server_connected`, `live_url`). Every event is tagged with the product,
//! the app, this control plane's environment and the release it runs (issue 2573), as the frontends tag
//! theirs, so an event is never read as another product's or another build's. The same layer keeps the audit trail (`crate::audit`): every change
//! a person makes goes in the activity log under who made it (decision 0029), and every request refused (0190). Off unless the operator sets a PostHog key: a self-hosted
//! control plane sends nothing anywhere. Events go by team, under an id that says nothing of who it is
//! (`crate::analytics_id`), never by a person's name or login, and are sent on the side: a failure is logged and changes
//! nothing a request does.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use axum::extract::{MatchedPath, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_contracts::secrets::handed_out_by;
use weft_contracts::{Method, operation_at};
use weft_domain::{Caller, Captured, Property, TeamId, Through};
use weft_ports::{Analytics, AnalyticsError};

use crate::audit::{self, AlsoNamed, Asked, Done, Refused};
use crate::http::Team;
use crate::state::{AppState, Stores};
use crate::timing::Untimed;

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
    pub(crate) fn capture(&self, team: &TeamId, event: &str, properties: BTreeMap<String, Property>) {
        self.capture_with(team, event, properties, BTreeMap::new());
    }

    /// The same, with `numbers` beside its words.
    pub(crate) fn capture_with(
        &self,
        team: &TeamId,
        event: &str,
        mut properties: BTreeMap<String, Property>,
        numbers: BTreeMap<String, u64>,
    ) {
        let Some(analytics) = self.analytics.clone() else { return };
        // Every event says which product and app sent it, in which environment, under which release
        // (issue 2573) — unless the event itself says otherwise, which none does today.
        properties.entry("product".to_owned()).or_insert_with(|| "weft".into());
        properties.entry("app".to_owned()).or_insert_with(|| "weft".into());
        properties.entry("environment".to_owned()).or_insert_with(|| self.environment.into());
        properties
            .entry("release".to_owned())
            .or_insert_with(|| Property::release(weft_contracts::release()));
        let captured = Captured {
            event: event.to_owned(),
            distinct_id: self.analytics_id(team).to_string(),
            properties,
            numbers,
            at: self.clock.now(),
        };
        crate::loops::aside(async move {
            if let Err(error) = analytics.capture_boxed(vec![captured]).await {
                tracing::warn!(%error, "an analytics event was not sent");
            }
        });
    }
}

/// Marks a dry run's answer (in the response's extensions, which never leave the server): it changed
/// nothing, so the audit trail writes it down as not done, and its event says it was a dry run.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DryRun;

/// Marks the answer to a removal that found nothing to remove, as `DryRun` marks a dry run's: it is a success, asked for
/// twice or not, and changed nothing. The log said "deleted the network shop" of one that never was.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NothingThere;

/// Marks the answer to a request that has only begun what its operation is named for, with what it did: the log would say
/// "deleted shop-db" of a service that is still there, and may stay.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OnlyBegan(pub(crate) &'static str);

/// What a removal answers: every one whose answer says whether there was anything to remove goes through here
/// (`removal-unmarked`, the Rust rule pack's).
pub(crate) fn removal(there: bool, answer: impl serde::Serialize) -> Response {
    let mut response = axum::Json(answer).into_response();
    if !there {
        response.extensions_mut().insert(NothingThere);
    }
    response
}

/// Wraps every API route: a request that succeeds is the event its operation's id names, with who made it
/// (the operator's token or a member's), and a change it made, or a secret it read, goes in the audit trail; a
/// request refused goes there too, with why (decision 0190).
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
    // The token check outside this layer names the team of every request it lets in.
    let Some(Team(team)) = request.extensions().get::<Team>().cloned() else {
        return next.run(request).await;
    };
    let through = request.extensions().get::<Through>().cloned();
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    let Some(operation) = operation else { return response };
    let through = through.as_ref();
    let asked = Asked { team: &team, caller: &caller, through, operation: operation.id, path: &path };
    if response.status() == StatusCode::FORBIDDEN {
        let why = response.extensions().get::<Refused>().map(|Refused(why)| why.clone()).unwrap_or_default();
        audit::write(&state, &asked, Done::Refused(why)).await;
        return response;
    }
    // An app's own requests (its background jobs) are its traffic, not a change to the team's setup: however many
    // it sends, neither the audit trail nor analytics hear of them (decision 0057).
    if !response.status().is_success() || matches!(caller, Caller::App(_)) {
        return response;
    }
    let dry_run = response.extensions().get::<DryRun>().is_some();
    let by = match caller {
        Caller::Operator => "operator",
        Caller::Member(_) => "member",
        Caller::Agent { .. } => "agent",
        Caller::Reader { .. } => "reader",
        Caller::App(_) => "app",
        Caller::Demo => "demo",
    };
    let mut properties = BTreeMap::from([("by".to_owned(), by.into())]);
    if dry_run {
        properties.insert("dry_run".to_owned(), true.into());
    }
    // Sent once all the request asks of the database is counted, the audit trail's own write below with it.
    response.extensions_mut().insert(Untimed { team: team.clone(), event: operation.id, properties });
    // Secret reads first: `env.export` is POST but still hands out a one-time key (decision 0200).
    if handed_out_by(operation.id).is_some() {
        audit::write(&state, &asked, Done::SecretRead).await;
    } else if operation.method != Method::Get {
        let also = response.extensions().get::<AlsoNamed>().map(|AlsoNamed(also)| also.clone());
        let not = match response.extensions().get::<NothingThere>() {
            _ if dry_run => Some("dry run, not done"),
            Some(NothingThere) => Some("nothing there, not done"),
            None => None,
        };
        let done = match response.extensions().get::<OnlyBegan>() {
            Some(OnlyBegan(what)) => Done::Begun(what),
            None => Done::Change { not, also: also.unwrap_or_default() },
        };
        audit::write(&state, &asked, done).await;
    }
    response
}

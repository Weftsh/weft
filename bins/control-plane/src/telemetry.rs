//! Where the control plane's lines and telemetry go (decision 0172). Lines go through `tracing`'s formatter to
//! standard error, one per event with the spans it is in, so each line about a job names it: no time (what runs the
//! control plane stamps each line), no colour, and a line the output refuses is dropped, since the formatter would
//! say so with `eprintln!`, which panics once the disk is full (CLAUDE.md, "Known fixes"). A telemetry event (target
//! `weft::telemetry`) is a line too, and, where the operator set a PostHog key, product analytics under its project's
//! team (decision 0028): the layer here hands each to a loop that looks the team up and sends it. Weft's own lines go
//! to the operator's PostHog project too where they turned that on: `posthog_logs.rs`. sqlx's word of each statement is
//! only counted, for the request that ran it: `timing.rs`.

use std::collections::BTreeMap;
use std::fmt::Debug;

use tokio::sync::mpsc;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::{Context, SubscriberExt};
use weft_domain::analytics::telemetry;
use weft_domain::{Outside, ProjectId, Property, TeamId};
use weft_ports::ProjectStore;

use crate::loops::Loops;
use crate::posthog_logs::Switch;
use crate::state::{AppState, Stores};

/// How many telemetry events may wait for the loop; past that, while product analytics lag, new ones are dropped.
const WAITING: usize = 1024;

/// One telemetry event on its way: its name, its project, and what else it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub event: String,
    pub project: String,
    pub properties: BTreeMap<String, String>,
}

/// The telemetry events the layer passes on, for `forward` to send.
#[derive(Debug)]
pub struct Events(mpsc::Receiver<Told>);

/// Makes the subscriber every line and telemetry event goes through the process's own, and hands back its events and
/// what has its lines sent to PostHog.
///
/// # Errors
/// When the process already has a subscriber of its own.
pub fn init() -> Result<(Events, Switch), tracing::subscriber::SetGlobalDefaultError> {
    let (subscriber, events, logs) = subscriber();
    tracing::subscriber::set_global_default(subscriber)?;
    Ok((events, logs))
}

/// The control plane's lines and its telemetry layer, the events that layer passes on, and the switch of the layer that
/// keeps lines for PostHog, which is off.
pub fn subscriber() -> (impl Subscriber + Send + Sync, Events, Switch) {
    let (sender, receiver) = mpsc::channel(WAITING);
    let lines = tracing_subscriber::fmt::layer()
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .with_writer(std::io::stderr)
        .log_internal_errors(false);
    let logs = Switch::default();
    // The filter is these three's own: what counts statements is told of each, and the log is not.
    let told = lines.and_then(PassOn(sender)).and_then(logs.clone()).with_filter(said());
    let subscriber = tracing_subscriber::registry().with(told).with(crate::timing::statements());
    (subscriber, Events(receiver), logs)
}

/// Weft's own lines from `info`; the libraries' (hyper's, sqlx's) from `warn`, so their tracing stays quiet.
fn said() -> Targets {
    Targets::new().with_default(Level::WARN).with_target("weft", Level::INFO)
}

/// Starts the loop that sends telemetry as product analytics, where the operator set a PostHog key; without one, the
/// events go nowhere but the log.
pub fn start<S: Stores>(state: &AppState<S>, events: Events, loops: &mut Loops) {
    if state.analytics.is_none() {
        return;
    }
    let state = state.clone();
    loops.start("telemetry", async move {
        forward(events, &*state.projects, |team, event, properties| state.capture(team, event, properties))
            .await;
    });
}

/// Sends each telemetry event under its project's team, until the layer is gone. One whose project is not (or no
/// longer) known is dropped: a team is the only one an event may be counted for.
pub async fn forward(
    mut events: Events,
    projects: &impl ProjectStore,
    send: impl Fn(&TeamId, &str, BTreeMap<String, Property>),
) {
    while let Some(told) = events.0.recv().await {
        let Ok(id) = ProjectId::parse(&told.project) else { continue };
        match projects.by_id(&id).await {
            Ok(Some(project)) => {
                let field = |(name, text)| (name, Property::outside(Outside::Telemetry, text));
                let mut properties: BTreeMap<_, _> = told.properties.into_iter().map(field).collect();
                properties.insert("project".to_owned(), (&id).into());
                send(&project.team, &told.event, properties);
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, event = told.event, "telemetry not sent"),
        }
    }
}

/// The layer: each event with the telemetry target and a project, passed on as it is, never waiting.
struct PassOn(mpsc::Sender<Told>);

impl<S: Subscriber> Layer<S> for PassOn {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if event.metadata().target() != telemetry::TARGET {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let (Some(name), Some(project)) = (fields.0.remove("event"), fields.0.remove("project")) else {
            return;
        };
        fields.0.remove("message");
        // Full while product analytics lag, or closed without a PostHog key: either way, it is in the log.
        let _ = self.0.try_send(Told { event: name, project, properties: fields.0 });
    }
}

#[derive(Default)]
struct Fields(BTreeMap<String, String>);

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().to_owned(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod tests;

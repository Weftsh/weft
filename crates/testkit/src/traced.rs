//! What code under test traced (decision 0172): each event, with its fields and the spans it was in, recorded by a
//! subscriber that is the default only on the calling thread, for as long as the code runs. And the three ways for a test
//! to set a subscriber of its own, which then hears every line too: [`heard_by`], [`heard_while_kept`], [`heard_through`].

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::span::{Attributes, Id};
use tracing::subscriber::DefaultGuard;
use tracing::{Dispatch, Event, Subscriber};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, Registry};

/// One event: its target, its fields (the message under `message`) and the spans it was in, innermost first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TracedEvent {
    pub target: String,
    pub level: String,
    pub fields: BTreeMap<String, String>,
    pub spans: Vec<TracedSpan>,
}

/// A span an event was in: its name and the fields it was made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TracedSpan {
    pub name: String,
    pub fields: BTreeMap<String, String>,
}

impl TracedEvent {
    /// The event's message, or "" for an event without one.
    pub fn message(&self) -> &str {
        self.fields.get("message").map_or("", String::as_str)
    }

    /// The innermost span named `name` the event was in.
    pub fn span(&self, name: &str) -> Option<&TracedSpan> {
        self.spans.iter().find(|span| span.name == name)
    }
}

/// Runs `code` with a recording subscriber as this thread's default, and returns what it gave back and every event
/// it traced, in order. Work moved to another thread is not recorded: drive futures with `block_on`.
pub fn traced<T>(code: impl FnOnce() -> T) -> (T, Vec<TracedEvent>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = Registry::default().with(Recorder { events: Arc::clone(&events) });
    let given = heard_by(subscriber, code);
    let recorded = std::mem::take(&mut *events.lock().unwrap_or_else(PoisonError::into_inner));
    (given, recorded)
}

/// Runs `work` as [`traced`] runs code, whichever thread carries it on: the recorder goes with the future. What `work`
/// starts as a task of its own is not recorded.
pub async fn traced_through<T>(work: impl Future<Output = T>) -> (T, Vec<TracedEvent>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = Registry::default().with(Recorder { events: Arc::clone(&events) });
    let given = heard_through(subscriber, work).await;
    let recorded = std::mem::take(&mut *events.lock().unwrap_or_else(PoisonError::into_inner));
    (given, recorded)
}

/// Runs `code` with `subscriber` as this thread's default, and gives back what it gave.
pub fn heard_by<T>(subscriber: impl Into<Dispatch>, code: impl FnOnce() -> T) -> T {
    asks_every_time();
    tracing::dispatcher::with_default(&subscriber.into(), code)
}

/// Has `subscriber` be this thread's default until what this gives is dropped.
#[must_use = "dropped at once, nothing is heard"]
pub fn heard_while_kept(subscriber: impl Into<Dispatch>) -> DefaultGuard {
    asks_every_time();
    tracing::dispatcher::set_default(&subscriber.into())
}

/// Runs `work` with `subscriber` as the default of whichever thread carries it on. What `work` starts as a task of its own
/// is not heard, unless it is given the subscriber (`with_current_subscriber`).
pub async fn heard_through<T>(subscriber: impl Into<Dispatch>, work: impl Future<Output = T>) -> T {
    asks_every_time();
    work.with_subscriber(subscriber).await
}

/// Has `tracing` ask every subscriber whether a line is wanted, and not the thread that comes to the line first: one with
/// no subscriber says no, and then nobody else records it either. It asks so while there are two, and this is a second
/// one, nobody's default, which lives as long as the process.
fn asks_every_time() {
    static SECOND: OnceLock<Dispatch> = OnceLock::new();
    SECOND.get_or_init(|| Dispatch::new(Registry::default()));
}

struct Recorder {
    events: Arc<Mutex<Vec<TracedEvent>>>,
}

/// A span's fields, kept with it in the registry.
struct Fields(BTreeMap<String, String>);

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Recorder {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let mut fields = Fields(BTreeMap::new());
        attributes.record(&mut fields);
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let mut fields = Fields(BTreeMap::new());
        event.record(&mut fields);
        let spans = context
            .event_scope(event)
            .map(|scope| {
                scope
                    .map(|span| TracedSpan {
                        name: span.name().to_owned(),
                        fields: span.extensions().get::<Fields>().map(|f| f.0.clone()).unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let metadata = event.metadata();
        let traced = TracedEvent {
            target: metadata.target().to_owned(),
            level: metadata.level().to_string(),
            fields: fields.0,
            spans,
        };
        self.events.lock().unwrap_or_else(PoisonError::into_inner).push(traced);
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_each_event_with_the_spans_it_was_in() {
        let ((), events) = traced(|| {
            let outer = tracing::info_span!("job", id = "job_1", kind = "build");
            outer.in_scope(|| {
                tracing::info_span!("step", n = 2_u32).in_scope(|| tracing::warn!(attempt = 3_u32, "failed"));
                tracing::info!(target: "weft::telemetry", event = "job.finished");
            });
            tracing::info!("outside");
        });
        let [failed, finished, outside] = events.as_slice() else { panic!("three events: {events:?}") };
        assert_eq!((failed.message(), failed.level.as_str()), ("failed", "WARN"));
        assert_eq!(failed.fields.get("attempt").map(String::as_str), Some("3"));
        let names: Vec<&str> = failed.spans.iter().map(|span| span.name.as_str()).collect();
        assert_eq!(names, ["step", "job"], "innermost first");
        assert_eq!(
            failed.span("job").and_then(|job| job.fields.get("id")).map(String::as_str),
            Some("job_1")
        );
        assert_eq!(finished.target, "weft::telemetry");
        assert_eq!(finished.fields.get("event").map(String::as_str), Some("job.finished"));
        assert!(outside.spans.is_empty());
    }

    fn says() {
        tracing::info!("said");
    }

    #[test]
    fn records_a_line_another_thread_came_to_first() {
        let ((), events) = crate::block_on(traced_through(async {
            std::thread::spawn(says).join().unwrap();
            says();
        }));
        assert_eq!(events.iter().map(TracedEvent::message).collect::<Vec<_>>(), ["said"]);
    }

    #[test]
    fn records_from_code_a_line_another_thread_came_to_first() {
        let ((), events) = traced(|| {
            std::thread::spawn(says).join().unwrap();
            says();
        });
        assert_eq!(events.iter().map(TracedEvent::message).collect::<Vec<_>>(), ["said"]);
    }

    /// A subscriber of a test's own, and the messages it heard.
    fn own() -> (impl Subscriber + Send + Sync, impl Fn() -> Vec<String>) {
        let events = Arc::new(Mutex::new(Vec::<TracedEvent>::new()));
        let subscriber = Registry::default().with(Recorder { events: Arc::clone(&events) });
        (subscriber, move || events.lock().unwrap().iter().map(|event| event.message().to_owned()).collect())
    }

    #[test]
    fn a_subscriber_for_a_closure_hears_a_line_another_thread_came_to_first() {
        let (subscriber, heard) = own();
        heard_by(subscriber, || {
            std::thread::spawn(says).join().unwrap();
            says();
        });
        says();
        assert_eq!(heard(), ["said"]);
    }

    #[test]
    fn a_subscriber_that_is_kept_hears_a_line_another_thread_came_to_first() {
        let (subscriber, heard) = own();
        let kept = heard_while_kept(subscriber);
        std::thread::spawn(says).join().unwrap();
        says();
        drop(kept);
        says();
        assert_eq!(heard(), ["said"]);
    }

    #[test]
    fn a_subscriber_for_a_future_hears_a_line_another_thread_came_to_first() {
        let (subscriber, heard) = own();
        crate::block_on(heard_through(subscriber, async {
            std::thread::spawn(says).join().unwrap();
            says();
        }));
        says();
        assert_eq!(heard(), ["said"]);
    }

    #[test]
    fn records_what_a_future_traces_and_nothing_after_it() {
        let ((), events) = crate::block_on(traced_through(async { tracing::info!("inside") }));
        tracing::info!("after");
        assert_eq!(events.iter().map(TracedEvent::message).collect::<Vec<_>>(), ["inside"]);
    }
}

//! How long an operation took and how much of that was the database (decision 0028): said on the answer, in the
//! `Server-Timing` header a browser's network panel shows, and on the operation's event. sqlx tells of every statement
//! as a `tracing` event, inside the task that asked; the layer here adds its time to that task's own count, and reads
//! nothing else of it. What a request starts on the side is a task of its own, so it is not counted.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use weft_domain::{Property, TeamId};

use crate::state::{AppState, Stores};

tokio::task_local! {
    static WAITED: Cell<Waited>;
}

/// The statements a request ran so far, and how long it waited for them.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Waited {
    pub(crate) statements: u64,
    time: Duration,
}

/// Marks the answer to a caller the token check let in: a stranger is not told how long a refusal took.
#[derive(Debug, Clone, Copy)]
struct Known;

/// An operation's event, left on its answer until all it is to say is counted.
#[derive(Debug, Clone)]
pub(crate) struct Untimed {
    pub(crate) team: TeamId,
    pub(crate) event: &'static str,
    pub(crate) properties: BTreeMap<String, Property>,
}

/// Just inside the token check, which nobody it refuses gets past.
pub(crate) async fn known(mut answer: Response) -> Response {
    answer.extensions_mut().insert(Known);
    answer
}

/// Outside the token check, whose own statements a caller waits for too: says on the answer how long it took, and sends
/// the operation's event with the same times.
pub(crate) async fn timed<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let began = Instant::now();
    let (mut answer, waited) = counted(next.run(request)).await;
    let total = began.elapsed();
    if answer.extensions_mut().remove::<Known>().is_some() {
        // Digits and these words are always a header's value.
        if let Ok(said) = HeaderValue::from_str(&header(total, waited)) {
            answer.headers_mut().insert(HeaderName::from_static("server-timing"), said);
        }
    }
    if let Some(Untimed { team, event, properties }) = answer.extensions_mut().remove() {
        state.capture_with(&team, event, properties, numbers(total, waited));
    }
    answer
}

/// What `request` gives, and the statements it ran itself.
pub(crate) async fn counted<T>(request: impl Future<Output = T>) -> (T, Waited) {
    WAITED
        .scope(Cell::default(), async {
            let given = request.await;
            (given, WAITED.with(Cell::get))
        })
        .await
}

fn header(total: Duration, waited: Waited) -> String {
    let [total, database] = [total, waited.time].map(|time| time.as_secs_f64() * 1_000.0);
    format!("total;dur={total:.1}, db;dur={database:.1};desc=\"{} statements\"", waited.statements)
}

fn numbers(total: Duration, waited: Waited) -> BTreeMap<String, u64> {
    let whole =
        |time: Duration| u64::try_from((time + Duration::from_micros(500)).as_millis()).unwrap_or(u64::MAX);
    let numbers = [
        ("took_ms", whole(total)),
        ("database_ms", whole(waited.time)),
        ("database_statements", waited.statements),
    ];
    numbers.map(|(name, number)| (name.to_owned(), number)).into()
}

/// The layer that counts each statement for the request whose task ran it, and one of no request (a loop's) for nobody.
pub(crate) fn statements<S: Subscriber + for<'a> LookupSpan<'a>>() -> impl Layer<S> {
    Count.with_filter(Targets::new().with_target("sqlx::query", Level::DEBUG))
}

struct Count;

impl<S: Subscriber> Layer<S> for Count {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut took = Took(None);
        event.record(&mut took);
        let Some(time) = took.0.and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()) else { return };
        let _ = WAITED.try_with(|waited| {
            let before = waited.get();
            waited.set(Waited { statements: before.statements + 1, time: before.time + time });
        });
    }
}

/// How long a statement took, in seconds. Its words are among the event's fields, and are passed over.
struct Took(Option<f64>);

impl Visit for Took {
    fn record_f64(&mut self, field: &Field, value: f64) {
        if field.name() == "elapsed_secs" {
            self.0 = Some(value);
        }
    }

    fn record_debug(&mut self, _: &Field, _: &dyn Debug) {}
}

#[cfg(test)]
#[path = "timing_tests.rs"]
mod tests;

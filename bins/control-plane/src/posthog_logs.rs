//! The control plane's own log lines on their way to its operator's PostHog project, where they turned that on
//! (decision 0262): a layer that puts each in a buffer and never waits, and a loop that takes them out in batches,
//! cleans them and sends each batch once. What is dropped on the way is counted, and told on standard error. What
//! happens as requests write while the loop sends is `specs/tla/LogsLeaving.tla`.

use std::fmt::Debug;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::Instant;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use weft_adapter_system::SystemClock;
use weft_domain::analytics::telemetry;
use weft_domain::log_line::{self, FieldValue, LogLine};
use weft_ports::{Clock, ControlPlaneLog};

/// How many lines may wait to be sent; past that, while PostHog is slow, new ones are dropped.
const WAITING: usize = 1_024;
/// How many lines are sent at once, at most.
const BATCH: usize = 100;
/// How long a line waits for others to go with, at most.
const GATHERED_FOR: Duration = Duration::from_secs(5);
/// How long after telling of dropped lines the next may be told of.
const TOLD_EVERY: Duration = Duration::from_secs(60);
/// The target of the line that tells of dropped ones. It never leaves: a PostHog that is down would make lines of its
/// own being down.
const STAYS: &str = "weft::stays";

/// Which build wrote a line, for as long as the process runs.
static RELEASE: LazyLock<String> = LazyLock::new(weft_contracts::release);

/// The layer's own switch. The subscriber is made before the settings are read, so the layer starts off, and keeps
/// nothing until it is turned on.
#[derive(Debug, Clone, Default)]
pub struct Switch(Arc<OnceLock<Buffer>>);

/// Where the layer puts lines.
#[derive(Debug)]
struct Buffer {
    from: Level,
    lines: mpsc::Sender<LogLine>,
    dropped: Arc<AtomicU64>,
}

/// The loop's end of the buffer: the lines, and how many found it full.
#[derive(Debug)]
pub struct Kept {
    lines: mpsc::Receiver<LogLine>,
    dropped: Arc<AtomicU64>,
}

impl Switch {
    /// Keeps lines of level `from` and above from here on, for [`send_on`] to send; nothing when it is on already.
    pub fn on(&self, from: Level) -> Option<Kept> {
        let (sender, lines) = mpsc::channel(WAITING);
        let dropped = Arc::new(AtomicU64::new(0));
        let buffer = Buffer { from, lines: sender, dropped: Arc::clone(&dropped) };
        self.0.set(buffer).ok().map(|()| Kept { lines, dropped })
    }
}

/// The module of Weft's own that a span or a line is from; none for a library's.
fn own_module(metadata: &Metadata<'static>) -> Option<&'static str> {
    metadata.module_path().filter(|module| module.starts_with("weft_"))
}

/// The id of the request a span is, kept with it.
struct RequestId(String);

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Switch {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let metadata = attributes.metadata();
        if self.0.get().is_none() || metadata.name() != "request" || own_module(metadata).is_none() {
            return;
        }
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        let request = fields.named.into_iter().find_map(|(name, value)| match value {
            FieldValue::Text(id) if name == "id" => Some(RequestId(id)),
            _ => None,
        });
        if let (Some(request), Some(span)) = (request, context.span(id)) {
            span.extensions_mut().insert(request);
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let Some(buffer) = self.0.get() else { return };
        let metadata = event.metadata();
        let Some(module) = own_module(metadata) else { return };
        if *metadata.level() > buffer.from || [telemetry::TARGET, STAYS].contains(&metadata.target()) {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let request_id = context.event_scope(event).and_then(|mut spans| {
            spans.find_map(|span| span.extensions().get::<RequestId>().map(|RequestId(id)| id.clone()))
        });
        let line = LogLine {
            at: SystemClock.now(),
            level: level(*metadata.level()),
            module,
            release: RELEASE.as_str(),
            request_id,
            message: fields.message,
            fields: fields.named,
        };
        if buffer.lines.try_send(line).is_err() {
            buffer.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn level(level: Level) -> log_line::Level {
    match level {
        Level::ERROR => log_line::Level::Error,
        Level::WARN => log_line::Level::Warn,
        Level::INFO => log_line::Level::Info,
        Level::DEBUG => log_line::Level::Debug,
        Level::TRACE => log_line::Level::Trace,
    }
}

/// What a line says and each field it carries, as it was written: what of them may leave is `LogLine::leaving`'s to say.
#[derive(Default)]
struct Fields {
    message: String,
    named: Vec<(String, FieldValue)>,
}

impl Fields {
    fn add(&mut self, field: &Field, value: FieldValue) {
        match value {
            FieldValue::Text(said) if field.name() == "message" => self.message = said,
            value => self.named.push((field.name().to_owned(), value)),
        }
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.add(field, FieldValue::Text(value.to_owned()));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.add(field, FieldValue::Whole(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        let whole =
            i64::try_from(value).map_or_else(|_| FieldValue::Text(value.to_string()), FieldValue::Whole);
        self.add(field, whole);
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.add(field, FieldValue::Fraction(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.add(field, FieldValue::Flag(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.add(field, FieldValue::Text(format!("{value:?}")));
    }
}

/// Sends what is kept to `log`, cleaned, for as long as the layer is there: one batch at a time, each tried once.
pub async fn send_on(mut kept: Kept, log: impl ControlPlaneLog) {
    let mut lost = Lost::default();
    let mut open = true;
    while open {
        let mut batch = Vec::new();
        open = kept.gather(&mut batch).await;
        let lines = batch.len();
        if lines > 0
            && let Err(error) = log.send(batch.into_iter().map(LogLine::leaving).collect()).await
        {
            lost.refused += lines;
            lost.why = error.to_string();
        }
        lost.tell(&kept.dropped);
    }
}

impl Kept {
    /// Fills `batch` until it is full or its time is up, empty or not, and answers whether more can come. That it ends
    /// with nothing in it is what has the last dropped lines told of once all is quiet.
    async fn gather(&mut self, batch: &mut Vec<LogLine>) -> bool {
        let until = Instant::now() + GATHERED_FOR;
        while batch.len() < BATCH {
            let room = BATCH - batch.len();
            match tokio::time::timeout_at(until, self.lines.recv_many(batch, room)).await {
                Ok(0) => return false,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        true
    }
}

/// The dropped lines nobody has been told of yet, beside those the layer counts.
#[derive(Default)]
struct Lost {
    refused: usize,
    /// Why PostHog did not take the last of them.
    why: String,
    told: Option<Instant>,
}

impl Lost {
    /// Says how many lines were dropped since it last said so, and why, unless that was less than a minute ago.
    fn tell(&mut self, dropped: &AtomicU64) {
        if self.told.is_some_and(|told| told.elapsed() < TOLD_EVERY) {
            return;
        }
        // Read and set to nothing in one step, or one dropped in between would never be told of.
        let full = dropped.swap(0, Ordering::Relaxed);
        let refused = std::mem::take(&mut self.refused);
        let why = match (full, refused) {
            (0, 0) => return,
            (_, 0) => format!("{WAITING} waited already"),
            (0, _) => std::mem::take(&mut self.why),
            _ => format!("for {full} of them {WAITING} waited already, and for {refused} {}", self.why),
        };
        self.told = Some(Instant::now());
        let lines = full.saturating_add(u64::try_from(refused).unwrap_or(u64::MAX));
        tracing::warn!(target: STAYS, lines, "log lines were dropped, not sent to PostHog: {why}");
    }
}

#[cfg(test)]
#[path = "posthog_logs_tests.rs"]
mod tests;

//! The control plane's own log lines on their way to its operator's PostHog project, where they turned that on
//! (decision 0262): a layer that puts each in a buffer and never waits, and a loop that takes them out in batches,
//! cleans them and sends each batch once. What is dropped on the way is counted, and told on standard error. What
//! happens as requests write while the loop sends is `specs/tla/LogsLeaving.tla`. The lines that come from servers wait
//! in a buffer of their own, made of the same parts: `server_lines.rs`.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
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
use weft_domain::TeamId;
use weft_domain::analytics::telemetry;
use weft_domain::log_line::{self, FieldValue, LeavingLine, LogLine, Origin};
use weft_ports::{Clock, ControlPlaneLog, ControlPlaneLogError};

use crate::analytics_id::AnalyticsKey;

/// How many lines may wait in each buffer to be sent; past that, while PostHog is slow, new ones are dropped.
pub(crate) const WAITING: usize = 1_024;
/// How many lines are sent at once, at most.
pub(crate) const BATCH: usize = 100;
/// How long a line waits for others to go with, at most.
const GATHERED_FOR: Duration = Duration::from_secs(5);
/// How long after telling of dropped lines the next may be told of.
const TOLD_EVERY: Duration = Duration::from_secs(60);
/// The target of the line that tells of dropped ones. It never leaves: a PostHog that is down would make lines of its
/// own being down.
pub(crate) const STAYS: &str = "weft::stays";
/// Why a line that finds its buffer full is dropped.
static FULL: LazyLock<String> = LazyLock::new(|| format!("{WAITING} waited already"));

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
    way_in: WayIn,
}

/// The way into a buffer, for whoever has lines for it.
#[derive(Debug)]
pub(crate) struct WayIn {
    lines: mpsc::Sender<LogLine>,
    dropped: Arc<Dropped>,
}

/// The loop's end of a buffer: the lines, and how many were dropped on their way in.
#[derive(Debug)]
pub struct Kept {
    pub(crate) lines: mpsc::Receiver<LogLine>,
    dropped: Arc<Dropped>,
    whose: Whose,
    /// What a team's id in PostHog is made with. Without it a line says that it is about a team, and not which.
    teams: Option<AnalyticsKey>,
}

/// Whose lines a buffer holds, in the words standard error is told of those dropped.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Whose {
    ControlPlane,
    Servers,
}

/// How many lines were dropped on their way in that nobody has been told of yet, by why, in a fixed word of the
/// program's own. Its lock is held only to add to it or to empty it, never while anything is waited for.
#[derive(Debug, Default)]
// The keys are the program's own words for why, a handful, and `take` empties it each time dropped lines are told of.
// ast-grep-ignore: map-that-only-grows
struct Dropped(Mutex<BTreeMap<&'static str, u64>>);

/// A buffer of its own for `whose` lines: the way in, and what [`send_on`] takes them out of.
pub(crate) fn buffer(whose: Whose) -> (WayIn, Kept) {
    let (sender, lines) = mpsc::channel(WAITING);
    let dropped = Arc::new(Dropped::default());
    (WayIn { lines: sender, dropped: Arc::clone(&dropped) }, Kept { lines, dropped, whose, teams: None })
}

impl WayIn {
    /// Puts `line` in, or drops and counts it when there is no room. It never waits.
    pub(crate) fn put(&self, line: LogLine) {
        if self.lines.try_send(line).is_err() {
            self.count_dropped(FULL.as_str(), 1);
        }
    }

    /// Counts `lines` that were dropped before they came here, in one step.
    pub(crate) fn count_dropped(&self, why: &'static str, lines: u64) {
        if lines == 0 {
            return;
        }
        let mut dropped = self.dropped.0.lock().unwrap_or_else(PoisonError::into_inner);
        let counted = dropped.entry(why).or_default();
        *counted = counted.saturating_add(lines);
    }
}

impl Dropped {
    /// What was counted, set to nothing in the same step: a line dropped in between would never be told of.
    fn take(&self) -> BTreeMap<&'static str, u64> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Switch {
    /// Keeps lines of level `from` and above from here on, for [`send_on`] to send; nothing when it is on already.
    pub fn on(&self, from: Level) -> Option<Kept> {
        let (way_in, kept) = buffer(Whose::ControlPlane);
        self.0.set(Buffer { from, way_in }).ok().map(|()| kept)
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
            origin: Origin::control_plane(module, RELEASE.as_str()),
            request_id,
            message: fields.message,
            fields: fields.named,
        };
        buffer.way_in.put(line);
    }
}

pub(crate) fn level(level: Level) -> log_line::Level {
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

/// Sends what is kept to `log`, cleaned, for as long as there is a way in: one batch at a time, each tried once.
pub async fn send_on(mut kept: Kept, log: impl ControlPlaneLog) {
    let mut lost = Lost::default();
    let mut open = true;
    while open {
        let mut batch = Vec::new();
        open = kept.gather(&mut batch).await;
        let lines = batch.len();
        if lines > 0
            && let Err(ControlPlaneLogError::NotTaken(why)) =
                log.send(batch.into_iter().map(|line| kept.leaving(line)).collect()).await
        {
            lost.refused = lost.refused.saturating_add(u64::try_from(lines).unwrap_or(u64::MAX));
            lost.why = why;
        }
        lost.tell(&kept.dropped, kept.whose);
    }
}

impl Kept {
    /// Has each line name its team by the id that `key` makes, the one the team's events go under.
    pub(crate) fn naming_teams_by(self, key: AnalyticsKey) -> Self {
        Self { teams: Some(key), ..self }
    }

    /// What may leave of `line`, with its team under the id PostHog knows it by.
    fn leaving(&self, mut line: LogLine) -> LeavingLine {
        for (name, value) in &mut line.fields {
            if name == "team"
                && let (Some(key), FieldValue::Text(team)) = (&self.teams, value)
                && let Ok(own) = TeamId::parse(team)
            {
                *team = key.id_of(&own).to_string();
            }
        }
        line.leaving()
    }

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

/// The dropped lines nobody has been told of yet, beside those counted on their way in.
#[derive(Default)]
struct Lost {
    refused: u64,
    /// Why PostHog did not take the last of them.
    why: String,
    told: Option<Instant>,
}

impl Lost {
    /// Says how many of `whose` lines were dropped since it last said so, and why, unless that was less than a minute ago.
    fn tell(&mut self, dropped: &Dropped, whose: Whose) {
        if self.told.is_some_and(|told| told.elapsed() < TOLD_EVERY) {
            return;
        }
        let on_the_way_in = dropped.take();
        let mut each: Vec<(u64, String)> =
            on_the_way_in.into_iter().map(|(why, lines)| (lines, why.to_owned())).collect();
        let refused = std::mem::take(&mut self.refused);
        if refused > 0 {
            let why = std::mem::take(&mut self.why);
            let whose = match whose {
                Whose::ControlPlane => "the control plane's log lines",
                Whose::Servers => "servers' log lines",
            };
            each.push((refused, format!("{whose} were not taken: {why}")));
        }
        let Some(why) = in_words(&each) else { return };
        self.told = Some(Instant::now());
        let lines = each.iter().fold(0_u64, |all, (lines, _)| all.saturating_add(*lines));
        match whose {
            Whose::ControlPlane => {
                tracing::warn!(target: STAYS, lines, %why, "log lines were dropped, not sent to PostHog");
            }
            Whose::Servers => {
                tracing::warn!(target: STAYS, lines, %why, "servers' log lines were dropped, not sent to PostHog");
            }
        }
    }
}

/// Why lines were dropped: the one reason there is, or how many were for each; none when none were.
fn in_words(each: &[(u64, String)]) -> Option<String> {
    match each {
        [] => None,
        [(_, why)] => Some(why.clone()),
        [(lines, first), others @ .., (of_last, last)] => {
            let others: Vec<String> =
                others.iter().map(|(lines, why)| format!(", for {lines} {why}")).collect();
            Some(format!("for {lines} of them {first}{}, and for {of_last} {last}", others.concat()))
        }
    }
}

#[cfg(test)]
#[path = "posthog_logs_tests.rs"]
mod tests;

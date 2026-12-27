//! The agent's own lines on their way to the control plane, while it asks for them (decision 0939): a layer that puts
//! each in a buffer and never waits, and a thread of its own that takes them out in batches, cleans them (decision 0252)
//! and sends each batch once. Off from the start and after every restart; the control plane's answer to a claim is all
//! that turns it on (`specs/tla/LinesSwitch.tla`). What is dropped on the way is counted, and told in the agent's
//! journal alone (`specs/tla/LogsLeaving.tla`). Nothing of it touches the disk. The router's lines have a second one of
//! all this to themselves, filled by `router_lines.rs`, so visitors who make the router talk push out nothing of the
//! agent's.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Debug;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use weft_adapter_system::SystemClock;
use weft_contracts::weft_lines::{LinesOf, MOST_LINES};
use weft_contracts::{LARGEST_LINE, LinesFrom};
use weft_domain::log_line::{FieldValue, Level, LogLine, Origin, Program, may_leave};
use weft_ports::Clock as _;

use crate::client::Client;

/// How many lines may wait to be sent; past that new ones are dropped.
const WAITING: usize = 1_024;
/// How long a line waits for others to go with, at most. The router's batches are this far apart too: 1,200 lines a
/// minute, half of what the control plane takes from a server, so the other half is there for the agent's.
const GATHERED_FOR: Duration = Duration::from_secs(5);
/// How long after telling of dropped lines the next may be told of.
const TOLD_EVERY: Duration = Duration::from_secs(60);

/// Why a line is dropped before it is sent, in the journal's words.
const FULL: &str = "1024 waited already";
pub(crate) const TOO_LONG: &str = "they were longer than 16 KB";

thread_local! {
    /// Whether this is the thread that sends lines. What it says is never sent: a control plane that takes none would
    /// make lines about itself.
    static SENDS: Cell<bool> = const { Cell::new(false) };
}

/// The switch, the buffer behind it and the layer that fills it, shared by whoever has a clone.
#[derive(Debug, Clone, Default)]
pub struct LinesLeaving(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    /// Held only to look, to add or to take out: never while a line is made or a call is under way.
    held: Mutex<Held>,
    /// Told once a whole batch waits.
    full: Condvar,
    /// Told as it is turned on.
    turned: Condvar,
}

#[derive(Debug, Default)]
struct Held {
    /// From which level lines are kept. None while it is off, and then nothing waits.
    from: Option<Level>,
    /// The thread that sends has ended, so nothing turns it on again.
    ended: bool,
    waiting: VecDeque<LogLine>,
    /// How often it was turned off: a line begun before the last time is not kept after it.
    stops: u64,
    /// How many were dropped that nobody has been told of yet, by why.
    dropped: BTreeMap<&'static str, u64>,
}

impl Held {
    fn turn(&mut self, from: Option<Level>) {
        if from.is_none() {
            self.waiting.clear();
            self.stops = self.stops.wrapping_add(1);
        }
        self.from = from;
    }

    fn drop_one(&mut self, why: &'static str) {
        let counted = self.dropped.entry(why).or_default();
        *counted = counted.saturating_add(1);
    }
}

/// The level an answer names; none where it names none, or one this release does not know.
fn level(from: Option<LinesFrom>) -> Option<Level> {
    match from? {
        LinesFrom::Error => Some(Level::Error),
        LinesFrom::Warn => Some(Level::Warn),
        LinesFrom::Info => Some(Level::Info),
        LinesFrom::Unknown => None,
    }
}

impl LinesLeaving {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes what the answer to a claim says, which turns it on or off.
    pub(crate) fn told_by_a_claim(&self, from: Option<LinesFrom>) {
        let mut held = self.held();
        let from = level(from).filter(|_| !held.ended);
        held.turn(from);
        self.0.turned.notify_all();
    }

    /// Waits until it is on, and says how often it was turned off by then.
    pub(crate) fn until_on(&self) -> u64 {
        let off = |held: &mut Held| held.from.is_none();
        self.0.turned.wait_while(self.held(), off).unwrap_or_else(PoisonError::into_inner).stops
    }

    /// Whether it has been on without a break since it had been turned off `stops` times.
    pub(crate) fn on_since(&self, stops: u64) -> bool {
        self.wants(Level::Error) == Some(stops)
    }

    /// Counts a line dropped before it was one, if it has been on since then.
    pub(crate) fn drop_unread(&self, why: &'static str, stops: u64) {
        let mut held = self.held();
        if held.from.is_some() && held.stops == stops {
            held.drop_one(why);
        }
    }

    /// Takes what the answer to a batch says. It may have been on its way since before a claim was told to stop, so it
    /// never turns on what is off.
    fn told_by_a_batch(&self, from: Option<LinesFrom>) {
        let mut held = self.held();
        if held.from.is_some() {
            held.turn(level(from));
        }
    }

    /// Whether a line of `level` is kept now, as how often it was turned off by then.
    fn wants(&self, level: Level) -> Option<u64> {
        let held = self.held();
        held.from.filter(|from| level <= *from).map(|_| held.stops)
    }

    /// Puts in `line`, begun when it had been turned off `stops` times, or drops and counts it. It never waits.
    pub(crate) fn put(&self, line: LogLine, stops: u64) {
        let too_long = size(&line) > LARGEST_LINE;
        let mut held = self.held();
        if held.from.is_none_or(|from| line.level > from) || held.stops != stops {
            return;
        }
        if too_long {
            return held.drop_one(TOO_LONG);
        }
        if held.waiting.len() >= WAITING {
            return held.drop_one(FULL);
        }
        held.waiting.push_back(line);
        if held.waiting.len() >= MOST_LINES {
            self.0.full.notify_one();
        }
    }

    /// The next batch, once it is full or `within` has passed, empty or not: all of one release, as two routers write
    /// while one takes over from the other.
    fn gather(&self, within: Duration) -> Vec<LogLine> {
        let began = Instant::now();
        let mut held = self.held();
        while held.waiting.len() < MOST_LINES {
            let Some(left) = within.checked_sub(began.elapsed()).filter(|left| !left.is_zero()) else {
                break;
            };
            held = self.0.full.wait_timeout(held, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        let (mut batch, mut others) = (Vec::<LogLine>::new(), VecDeque::new());
        for line in held.waiting.drain(..) {
            let goes = batch.len() < MOST_LINES
                && batch.first().is_none_or(|first| first.origin.release() == line.origin.release());
            if goes { batch.push(line) } else { others.push_back(line) }
        }
        held.waiting = others;
        batch
    }

    /// Sends what is kept of the lines of `of` through `client`, for as long as the process runs.
    pub(crate) fn send_on(&self, client: &Client, of: LinesOf) {
        SENDS.set(true);
        let mut lost = Lost::default();
        loop {
            let began = Instant::now();
            self.send_next(client, of, &mut lost, GATHERED_FOR);
            if of == LinesOf::Router {
                std::thread::sleep(GATHERED_FOR.saturating_sub(began.elapsed()));
            }
        }
    }

    /// Sends the next batch, tried once, and tells of what was dropped.
    fn send_next(&self, client: &Client, of: LinesOf, lost: &mut Lost, within: Duration) {
        let batch = self.gather(within);
        let lines = u64::try_from(batch.len()).unwrap_or(u64::MAX);
        if let Some(release) = batch.first().map(|line| line.origin.release().to_owned()) {
            match client.weft_lines(of, &release, batch.into_iter().map(LogLine::leaving)) {
                Ok(from) => self.told_by_a_batch(from),
                Err(error) => lost.not_taken(lines, error.message),
            }
        }
        if let Some((lines, why)) = lost.tells(|| std::mem::take(&mut self.held().dropped)) {
            match of {
                LinesOf::Agent => {
                    tracing::warn!(lines, %why, "this agent's own lines were dropped, not sent to the control plane");
                }
                LinesOf::Router => {
                    tracing::warn!(lines, %why, "the router's own lines were dropped, not sent to the control plane");
                }
            }
        }
    }

    /// Off for good, as the thread that sends has ended: what waited is let go of, and jobs and apps go on.
    pub(crate) fn no_longer_sent(&self, of: LinesOf) {
        let lines = {
            let mut held = self.held();
            let lines = held.waiting.len();
            held.ended = true;
            held.turn(None);
            lines
        };
        let program = if of == LinesOf::Router { "weft-router" } else { "weft-agent" };
        tracing::error!(
            lines,
            program,
            "this agent sends the control plane no more lines until it starts again"
        );
    }
}

/// How many bytes `line` says, which is what waiting costs.
fn size(line: &LogLine) -> usize {
    let of = |(name, value): &(String, FieldValue)| match value {
        FieldValue::Text(text) => name.len().saturating_add(text.len()),
        _ => name.len(),
    };
    line.fields.iter().map(of).fold(line.message.len(), usize::saturating_add)
}

/// The dropped lines nobody has been told of yet that were in a batch, beside those counted before they were in one.
#[derive(Default)]
struct Lost {
    lines: u64,
    /// Why the last batch of them was not taken.
    why: String,
    told: Option<Instant>,
}

impl Lost {
    fn not_taken(&mut self, lines: u64, why: String) {
        self.lines = self.lines.saturating_add(lines);
        self.why = why;
    }

    /// How many lines were dropped since this last said so, and why, with those that `dropped` takes; nothing when none
    /// were, or when that was less than a minute ago.
    fn tells(&mut self, dropped: impl FnOnce() -> BTreeMap<&'static str, u64>) -> Option<(u64, String)> {
        if self.told.is_some_and(|told| told.elapsed() < TOLD_EVERY) {
            return None;
        }
        let mut each: Vec<(u64, String)> =
            dropped().into_iter().map(|(why, lines)| (lines, why.to_owned())).collect();
        if self.lines > 0 {
            each.push((std::mem::take(&mut self.lines), std::mem::take(&mut self.why)));
        }
        if each.is_empty() {
            return None;
        }
        self.told = Some(Instant::now());
        let lines = each.iter().fold(0_u64, |all, (lines, _)| all.saturating_add(*lines));
        let why: Vec<String> = each.into_iter().map(|(lines, why)| format!("{lines}: {why}")).collect();
        Some((lines, why.join("; ")))
    }
}

/// The module that a span or a line is from, if its crate is on the list of those whose lines the control plane takes
/// from an agent; none for a library's.
fn own_module(module: Option<&'static str>) -> Option<&'static str> {
    let listed = |name: &str| Program::Agent.crates_of_servers().contains(&name);
    module.filter(|module| module.split("::").next().is_some_and(listed))
}

/// What a span says of the lines in it, kept with it.
struct OfSpan(Vec<(String, FieldValue)>);

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for LinesLeaving {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        if own_module(attributes.metadata().module_path()).is_none() || self.wants(Level::Error).is_none() {
            return;
        }
        let mut said = Said::default();
        attributes.record(&mut said);
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(OfSpan(said.fields));
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let level = match *event.metadata().level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            _ => return,
        };
        let Some(stops) = self.wants(level).filter(|_| !SENDS.get()) else { return };
        let Some(module) = own_module(event.metadata().module_path()) else { return };
        let Some(origin) = Origin::of_server(Program::Agent, module, weft_contracts::VERSION) else { return };
        let mut said = Said::default();
        event.record(&mut said);
        // The innermost span first, and the line's own words before any span's.
        for span in context.event_scope(event).into_iter().flatten() {
            if let Some(OfSpan(fields)) = span.extensions().get::<OfSpan>() {
                let new = |(name, _): &&(String, FieldValue)| said.fields.iter().all(|(had, _)| had != name);
                let more: Vec<_> = fields.iter().filter(new).cloned().collect();
                said.fields.extend(more);
            }
        }
        let Said { message, fields } = said;
        self.put(LogLine { at: SystemClock.now(), level, origin, request_id: None, message, fields }, stops);
    }
}

/// What a line or a span says: its message, and those of its fields that may leave at all. The others hold what builds,
/// apps and people said, so they are not even kept until the line is cleaned.
#[derive(Default)]
struct Said {
    message: String,
    fields: Vec<(String, FieldValue)>,
}

impl Said {
    fn add(&mut self, field: &Field, value: impl FnOnce() -> FieldValue) {
        if field.name() == "message" {
            if let FieldValue::Text(message) = value() {
                self.message = message;
            }
        } else if may_leave(field.name()) {
            self.fields.push((field.name().to_owned(), value()));
        }
    }
}

impl Visit for Said {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.add(field, || FieldValue::Text(value.to_owned()));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.add(field, || FieldValue::Whole(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.add(field, || {
            i64::try_from(value).map_or_else(|_| FieldValue::Text(value.to_string()), FieldValue::Whole)
        });
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.add(field, || FieldValue::Fraction(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.add(field, || FieldValue::Flag(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.add(field, || FieldValue::Text(format!("{value:?}")));
    }
}

#[cfg(test)]
#[path = "lines_leaving_tests.rs"]
mod tests;

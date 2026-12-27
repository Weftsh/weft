//! The router's own lines on their way to the agent beside it, which hands them on where the server's team has that
//! switched on (decision 1336). The router holds no credentials and calls nobody: each line is one datagram to a socket
//! that is there only while they are asked for. Nothing here ever waits, as lines are written while a visitor waits for
//! an answer: a line that finds no room, or nobody, is dropped and counted (`specs/tla/RouterLines.tla`). What has the
//! name of a host, a path or an address in a field of its own is not even handed over; the rest the agent cleans.

use std::fmt::Debug;
use std::io::ErrorKind;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use weft_contracts::weft_lines::{WeftField, WeftLine, WeftValue};
use weft_contracts::{LARGEST_LINE, RouterLine, VERSION};
use weft_domain::log_line::{Level, Program, may_leave};

/// How long after telling of dropped lines the next are told of.
const TOLD_EVERY: Duration = Duration::from_secs(60);

/// The layer that hands lines over, shared by whoever has a clone. It hands over none until it is told where to.
#[derive(Debug, Clone, Default)]
pub struct LinesLeaving(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    agent: OnceLock<(UnixDatagram, PathBuf)>,
    /// How many were dropped that the journal has not told of, by why.
    no_room: AtomicU64,
    nobody: AtomicU64,
    too_long: AtomicU64,
}

impl LinesLeaving {
    /// Hands lines to the agent's socket at `path` from here on, whenever there is one.
    pub fn go_to(&self, path: PathBuf) {
        let made = UnixDatagram::unbound().and_then(|socket| socket.set_nonblocking(true).map(|()| socket));
        match made {
            Ok(socket) => drop(self.0.agent.set((socket, path))),
            Err(error) => tracing::warn!(%error, "this router cannot hand its own lines to the agent"),
        }
    }

    /// Tells the journal what was dropped, once a minute at most, for as long as the router runs.
    pub async fn tell_of_dropped(self) {
        loop {
            tokio::time::sleep(TOLD_EVERY).await;
            self.tell();
        }
    }

    /// Lines of this module are never handed over, so one that says some were dropped makes no more of them.
    fn tell(&self) {
        let shared = &self.0;
        let counts = [
            (&shared.no_room, "the agent had not read those before them"),
            (&shared.nobody, "no agent took them"),
            (&shared.too_long, "they were longer than 16 KB"),
        ];
        let counts = counts.map(|(count, why)| (count.swap(0, Ordering::Relaxed), why));
        let lines = counts.iter().fold(0_u64, |all, (lines, _)| all.saturating_add(*lines));
        if lines > 0 {
            let why =
                counts.iter().filter(|(lines, _)| *lines > 0).map(|(lines, why)| format!("{lines}: {why}"));
            let why = why.collect::<Vec<_>>().join("; ");
            tracing::warn!(lines, why, "this router's own lines were dropped, not handed to the agent");
        }
    }

    fn hand_over(&self, said: Said, level: Level, module: &str) {
        let Some((socket, path)) = self.0.agent.get() else { return };
        let line = WeftLine {
            at: now_ms(),
            level: level.as_str().into(),
            module: module.into(),
            message: said.message.as_str().into(),
            fields: said.fields.into(),
        };
        let datagram = serde_json::to_vec(&RouterLine { release: VERSION.into(), line }).unwrap_or_default();
        // Text is cut to what one field may hold as it is put in a line, so what it was is looked at too.
        if said.bytes > LARGEST_LINE || datagram.len() > LARGEST_LINE {
            return count(&self.0.too_long);
        }
        match socket.send_to(&datagram, path) {
            Ok(_) => {}
            // The server is switched off, or its agent is of a release before this: nobody asked for the line.
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => count(&self.0.no_room),
            Err(_) => count(&self.0.nobody),
        }
    }
}

fn count(dropped: &AtomicU64) {
    dropped.fetch_add(1, Ordering::Relaxed);
}

fn now_ms() -> u64 {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(at.as_millis()).unwrap_or(u64::MAX)
}

/// The module a line is from, when it is one of the router's own whose lines go to the agent.
fn own_module(module: Option<&'static str>) -> Option<&'static str> {
    let listed = |name: &str| Program::Router.crates_of_servers().contains(&name);
    module
        .filter(|module| *module != module_path!())
        .filter(|module| module.split("::").next().is_some_and(listed))
}

impl<S: Subscriber> Layer<S> for LinesLeaving {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = match *event.metadata().level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            _ => return,
        };
        let Some(module) = own_module(event.metadata().module_path()) else { return };
        let mut said = Said::default();
        event.record(&mut said);
        self.hand_over(said, level, module);
    }
}

/// What a line says: its message, and those of its fields that may leave at all.
#[derive(Default)]
struct Said {
    message: String,
    fields: Vec<WeftField>,
    /// How much text that is, before any of it is cut.
    bytes: usize,
}

impl Said {
    fn add(&mut self, field: &Field, value: WeftValue) {
        if may_leave(field.name()) {
            self.fields.push(WeftField { name: field.name().into(), value });
        }
    }

    fn add_text(&mut self, field: &Field, text: &str) {
        let message = field.name() == "message";
        if message || may_leave(field.name()) {
            self.bytes = self.bytes.saturating_add(text.len());
        }
        if message {
            text.clone_into(&mut self.message);
        } else {
            self.add(field, WeftValue::Text(text.into()));
        }
    }
}

impl Visit for Said {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.add_text(field, value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.add(field, WeftValue::Whole(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        match i64::try_from(value) {
            Ok(whole) => self.add(field, WeftValue::Whole(whole)),
            Err(_) => self.add_text(field, &value.to_string()),
        }
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.add(field, WeftValue::Fraction(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.add(field, WeftValue::Flag(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.add_text(field, &format!("{value:?}"));
    }
}

#[cfg(test)]
#[path = "lines_leaving_tests.rs"]
mod tests;

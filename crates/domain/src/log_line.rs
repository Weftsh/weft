//! A line of the control plane's own log, and what of it may leave the server (decision 0252). The server holds every
//! team's credentials, so a field leaves only when [`FIELDS`] names it, and text only once it is cleaned: what could be a
//! value, an address or a key is replaced by a word that says what stood there.

mod cleaned;
mod encoded;
mod spans;

use crate::Timestamp;
use crate::ids::is_id;
use cleaned::{cleaned, holds_a_key};

/// The most characters of a message, or of a field, that leave.
pub const MOST_CHARS: usize = 1_000;

/// The fields that may leave. `reason` and `why` are never among them: they can hold what a build, an app or an agent
/// said. Nor are `host`, `domain`, `login`, `name`, `repo`, `branch` and `path`, which say whose line it is.
const FIELDS: [&str; 24] = [
    "request_id",
    "method",
    "route",
    "status",
    "code",
    "id",
    "kind",
    "project",
    "revision",
    "deployment",
    "server",
    "team",
    "webhook",
    "delivery",
    "event",
    "attempt",
    "attempts",
    "outcome",
    "seconds",
    "bytes",
    "rows",
    "left_out",
    "loop",
    "error",
];

/// Those that hold one of Weft's own ids, which leaves as it is however long it is.
const HOLD_IDS: [&str; 9] =
    ["request_id", "id", "project", "revision", "deployment", "server", "team", "webhook", "delivery"];

/// How much a line matters, those that matter most first: `Level::Warn < Level::Info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Level {
    pub const ALL: [Self; 5] = [Self::Error, Self::Warn, Self::Info, Self::Debug, Self::Trace];

    /// The word for it between a server and the control plane.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == text)
    }
}

/// What a field holds. A number or a yes or no says nothing that has to be cleaned.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Text(String),
    Whole(i64),
    Fraction(f64),
    Flag(bool),
}

/// One line as the control plane wrote it. The module and the release are words of the program itself, never made as it
/// runs, so they need no cleaning.
#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    pub at: Timestamp,
    pub level: Level,
    pub module: &'static str,
    pub release: &'static str,
    pub request_id: Option<String>,
    pub message: String,
    pub fields: Vec<(String, FieldValue)>,
}

/// What may leave of a line. [`LogLine::leaving`] is the only way to one, so whatever sends lines cannot be handed one
/// that was not cleaned.
#[derive(Debug, Clone, PartialEq)]
pub struct LeavingLine {
    at: Timestamp,
    level: Level,
    module: &'static str,
    release: &'static str,
    request_id: Option<String>,
    message: String,
    fields: Vec<(&'static str, FieldValue)>,
}

impl LogLine {
    /// What may leave of this line: its named fields, and its text cleaned.
    #[must_use]
    pub fn leaving(self) -> LeavingLine {
        let fields = self.fields.into_iter().filter_map(|(name, value)| {
            let name = FIELDS.into_iter().find(|listed| *listed == name)?;
            Some((name, leaving_value(name, value)))
        });
        LeavingLine {
            at: self.at,
            level: self.level,
            module: self.module,
            release: self.release,
            request_id: self.request_id.map(|id| leaving_text("request_id", id)),
            message: cleaned(&self.message),
            fields: fields.collect(),
        }
    }
}

impl LeavingLine {
    pub fn at(&self) -> Timestamp {
        self.at
    }

    pub fn level(&self) -> Level {
        self.level
    }

    pub fn module(&self) -> &'static str {
        self.module
    }

    pub fn release(&self) -> &'static str {
        self.release
    }

    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn fields(&self) -> &[(&'static str, FieldValue)] {
        &self.fields
    }
}

fn leaving_value(name: &str, value: FieldValue) -> FieldValue {
    match value {
        FieldValue::Text(text) => FieldValue::Text(leaving_text(name, text)),
        number => number,
    }
}

fn leaving_text(name: &str, text: String) -> String {
    if HOLD_IDS.contains(&name) && is_own_id(&text) { text } else { cleaned(&text) }
}

/// Whether `text` is an id as Weft makes them: its kind, `_`, and the rest (`prj_4x7k`, `team_gh_mona-lisa`). A bare run
/// of hexadecimal is an id by its letters alone and could be a key, so it is not one here.
fn is_own_id(text: &str) -> bool {
    let kind_of_id = |(kind, rest): (&str, &str)| {
        (2..=8).contains(&kind.len()) && kind.chars().all(|c| c.is_ascii_lowercase()) && !rest.is_empty()
    };
    is_id(text) && text.split_once('_').is_some_and(kind_of_id) && !holds_a_key(text)
}

#[cfg(test)]
#[path = "log_line_tests.rs"]
mod tests;

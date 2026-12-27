//! A line of the control plane's own log, or of the agent's or the router's that a server sent, and what of it may leave
//! (decision 0252). The control plane's server holds every team's credentials, and a customer's its apps', so a field
//! leaves only when [`FIELDS`] names it, and text only once it is cleaned: what could be a value, an address or a key is
//! replaced by a word that says what stood there.

mod cleaned;
mod encoded;
mod level;
mod origin;
mod spans;

use crate::Timestamp;
use crate::ids::is_id;
use cleaned::{cleaned, holds_a_key, holds_a_team};
pub use level::Level;
pub use origin::{Origin, Program};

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

/// Those that hold one of Weft's own ids, which leaves as it is however long it is. A team's own never does: in `team`
/// what sends the line puts the id PostHog knows the team by, and one that nobody replaced is cleaned like any text.
const HOLD_IDS: [&str; 9] =
    ["request_id", "id", "project", "revision", "deployment", "server", "team", "webhook", "delivery"];

/// Whether a field of this name may leave at all: whoever makes lines need not keep one that never does.
#[must_use]
pub fn may_leave(name: &str) -> bool {
    FIELDS.contains(&name)
}

/// What a field holds. A number or a yes or no says nothing that has to be cleaned.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Text(String),
    Whole(i64),
    Fraction(f64),
    Flag(bool),
}

/// One line as its program wrote it. Its [`Origin`] is made of the control plane's own words or was checked, so it needs
/// no cleaning.
#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    pub at: Timestamp,
    pub level: Level,
    pub origin: Origin,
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
    origin: Origin,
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
            origin: self.origin,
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

    pub fn program(&self) -> Program {
        self.origin.program()
    }

    pub fn module(&self) -> &str {
        self.origin.module()
    }

    pub fn release(&self) -> &str {
        self.origin.release()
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

/// Whether `text` is an id as Weft makes them: its kind, `_`, and the rest (`prj_4x7k`, `srv_mona-lisa`). A bare run
/// of hexadecimal is an id by its letters alone and could be a key, so it is not one here, nor is what has a team's in it.
fn is_own_id(text: &str) -> bool {
    let kind_of_id = |(kind, rest): (&str, &str)| {
        (2..=8).contains(&kind.len()) && kind.chars().all(|c| c.is_ascii_lowercase()) && !rest.is_empty()
    };
    is_id(text) && text.split_once('_').is_some_and(kind_of_id) && !holds_a_key(text) && !holds_a_team(text)
}

#[cfg(test)]
#[path = "log_line_tests.rs"]
mod tests;

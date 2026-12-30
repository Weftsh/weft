//! How often the agent says that something keeps failing. Its loops look every second, and a failure that stays would be
//! said at each look, which buries what else is in the server's journal: the same line, by its message and its fields, is
//! said once a minute, and one that differs at once.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use crate::apps::Apps;

const SAY_AGAIN_AFTER_MS: u64 = 60_000;

/// The lines said in the last minute, each with when, in milliseconds.
#[derive(Debug, Default)]
pub(crate) struct Said(Mutex<BTreeMap<Vec<String>, u64>>);

impl Said {
    /// Whether `line` is to be said, which counts as said then. `now` is asked once nobody else is in here, so of two
    /// threads with the same line the later one never has the earlier time, which would read as a clock set back.
    fn is_due(&self, line: &[&str], now: impl FnOnce() -> u64) -> bool {
        let mut said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = now();
        // One said at a time that is yet to come was said before the clock was set back.
        said.retain(|_, at| now.checked_sub(*at).is_some_and(|since| since < SAY_AGAIN_AFTER_MS));
        let line: Vec<String> = line.iter().map(|&part| part.to_owned()).collect();
        let is_new = !said.contains_key(&line);
        if is_new {
            said.insert(line, now);
        }
        is_new
    }
}

impl Apps {
    /// Whether a line about a failure that may last is to be said now: `line` is what tells its message from every other
    /// one's, and then its fields.
    pub(crate) fn is_to_say(&self, line: &[&str]) -> bool {
        self.said.is_due(line, || self.now().as_millis())
    }

    /// Those of the `problems` with apps not run as their routes say that are to be said now, whichever loop met them.
    pub(crate) fn not_said_lately(&self, mut problems: Vec<String>) -> Vec<String> {
        problems.retain(|problem| self.is_to_say(&["not run as routed", problem]));
        problems
    }
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;

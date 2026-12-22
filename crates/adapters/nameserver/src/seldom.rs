//! What the name server says of trouble that anyone on the internet can cause it, as often as they like: once a minute,
//! with how often it happened, so that nobody can fill the log, and never by a panic (`eprintln!` panics when what it
//! writes to is full).

use std::fmt::Display;
use std::io::Write;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(60);

/// One kind of trouble, counted between the times it is said.
#[derive(Debug)]
pub(crate) struct Seldom {
    what: &'static str,
    unsaid: u64,
    said: Option<Instant>,
}

impl Seldom {
    /// Trouble with `what`, in the plural: "answers that could not be sent".
    pub(crate) fn of(what: &'static str) -> Self {
        Self { what, unsaid: 0, said: None }
    }

    /// Counts one more, and says so unless some were said less than a minute before `now`.
    pub(crate) fn happened(&mut self, error: &impl Display, now: Instant) {
        if let Some(line) = self.line(error, now) {
            // Nowhere is left to say that this could not be said.
            drop(writeln!(std::io::stderr(), "{line}"));
        }
    }

    fn line(&mut self, error: &impl Display, now: Instant) -> Option<String> {
        self.unsaid = self.unsaid.saturating_add(1);
        if self.said.is_some_and(|said| now.duration_since(said) < EVERY) {
            return None;
        }
        self.said = Some(now);
        let count = std::mem::take(&mut self.unsaid);
        Some(format!("name server: {}: {count} since last said, the newest for: {error}", self.what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_trouble_at_once_and_then_once_a_minute_with_how_often_it_came() {
        let mut unsent = Seldom::of("answers that could not be sent");
        let start = Instant::now();
        let first =
            "name server: answers that could not be sent: 1 since last said, the newest for: no route";
        assert_eq!(unsent.line(&"no route", start).as_deref(), Some(first));
        for n in 0..5_000 {
            assert_eq!(unsent.line(&"no route", start + Duration::from_millis(n * 10)), None);
        }
        let later =
            "name server: answers that could not be sent: 5001 since last said, the newest for: port 0";
        assert_eq!(unsent.line(&"port 0", start + EVERY).as_deref(), Some(later));
    }
}

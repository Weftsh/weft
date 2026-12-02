//! When a crashed process may start again (`weft_application::restart_delay`): crashes in a row back off, and a
//! process that stayed up `STABLE_AFTER` is forgiven its earlier ones.

use std::sync::PoisonError;

use weft_application::{STABLE_AFTER, restart_delay};
use weft_domain::Timestamp;

use super::Apps;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Crashes {
    /// When it was last started.
    started: Timestamp,
    /// Crashes in a row, each within `STABLE_AFTER` of its start.
    count: u32,
    /// Set when the latest crash waits for a restart: not before then.
    waiting_until: Option<Timestamp>,
}

impl Apps {
    /// Whether a process that exited may start again now (`weft_application::restart_delay`), counting the
    /// crash if so. A process that stayed up `STABLE_AFTER` is forgiven its earlier crashes.
    pub(crate) fn may_restart(&self, id: &str, exited: bool) -> bool {
        let now = self.clock.now();
        let mut crashes = self.crashes.lock().unwrap_or_else(PoisonError::into_inner);
        if !exited {
            return true;
        }
        let entry =
            crashes.entry(id.to_owned()).or_insert(Crashes { started: now, count: 0, waiting_until: None });
        if let Some(until) = entry.waiting_until {
            if now < until {
                return false;
            }
            entry.waiting_until = None;
            entry.started = now;
            return true;
        }
        // A crash not seen before: count it, and restart now or later.
        entry.count = if now.since(entry.started) >= STABLE_AFTER { 1 } else { entry.count + 1 };
        let delay = restart_delay(entry.count);
        if delay.is_zero() {
            entry.started = now;
            return true;
        }
        entry.waiting_until = Some(now.plus(delay));
        false
    }
}

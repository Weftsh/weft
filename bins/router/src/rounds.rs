//! What the router goes over again as the routing table changes, and once a minute besides: what it knows of each
//! revision's visits (`lifecycle`) and of its cached pages (`page_cache`), let go of once no route names it, and
//! whoever still holds a connection open, judged again (`preview::let_in`). A router serves for weeks and a preview for
//! an afternoon: both once grew until the router was started again, and so did the report it writes every second.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use weft_contracts::Upstreams;
use weft_domain::Timestamp;

use crate::firewall::Loaded;
use crate::state::RouterState;

/// How long what is kept of a revision outlasts its last route. A rollback, or a table without it for a moment, finds
/// it as it was: above all a frozen app still known as frozen, and woken before it is sent a request. The agent has
/// long let go of it by then, and starts it afresh if it is ever routed again.
const KEPT_FOR: Duration = Duration::from_secs(10 * 60);

const MINUTE_MS: u64 = 60_000;

#[derive(Debug)]
pub(crate) struct Rounds {
    last: Mutex<Last>,
    /// Told after each round.
    pub(crate) again: watch::Sender<()>,
}

impl Default for Rounds {
    fn default() -> Self {
        Self { last: Mutex::default(), again: watch::channel(()).0 }
    }
}

/// The round before.
#[derive(Debug, Default)]
struct Last {
    table: Arc<Loaded>,
    minute: u64,
    revisions: Revisions,
}

/// The revisions the table routes, by their keys, and those it did within [`KEPT_FOR`], each with when it stopped.
#[derive(Debug, Default)]
pub(crate) struct Revisions {
    routed: BTreeSet<String>,
    before: BTreeMap<String, Timestamp>,
}

impl Revisions {
    fn now_routed(&mut self, routed: BTreeSet<String>, now: Timestamp) {
        for gone in std::mem::replace(&mut self.routed, routed) {
            self.before.entry(gone).or_insert(now);
        }
        self.before.retain(|key, since| !self.routed.contains(key) && since.plus(KEPT_FOR) > now);
    }

    /// Whether what is kept of the revision `key` (`<project>/<revision>`) stays.
    pub(crate) fn keep(&self, key: &str) -> bool {
        self.routed.contains(key) || self.before.contains_key(key)
    }
}

impl RouterState {
    /// Goes round, if `table`, the newest, is not the one of the round before, or a minute has begun since.
    pub(crate) fn go_round(&self, table: &Arc<Loaded>) {
        let now = self.clock.now();
        let minute = now.as_millis() / MINUTE_MS;
        let mut last = self.rounds.last.lock().unwrap_or_else(PoisonError::into_inner);
        if Arc::ptr_eq(&last.table, table) && last.minute == minute {
            return;
        }
        let routed =
            table.every_route().map(|route| Upstreams::key(&route.project, &route.revision)).collect();
        last.revisions.now_routed(routed, now);
        if let Some(lifecycle) = &self.lifecycle {
            lifecycle.keep_only(&last.revisions);
        }
        self.pages.keep_only(&last.revisions);
        (last.table, last.minute) = (Arc::clone(table), minute);
        drop(last);
        self.rounds.again.send_replace(());
    }
}

#[cfg(test)]
#[path = "rounds_tests.rs"]
mod tests;

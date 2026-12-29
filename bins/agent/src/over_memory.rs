//! Saying in an app's log that the kernel stopped it, or something it started, for going over its memory, and how to give
//! it more: before, its output only broke off. The runtime says what was counted (`Runtime::memory_stops`); this looks at
//! every turn, and once more before a container goes with its counts, and tells of each stop once.
//!
//! What was stopped while its process ran on is told of a turn later: a process that ends right after its child was
//! stopped, as `npm start` does with its server, went over its memory itself. One that runs on says so at most once a
//! minute.
//!
//! What went over its memory itself and is started again is also counted for its app (`over_memory_kept`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use weft_application::WantedProcess;
use weft_contracts::{RoutingTable, Upstreams};
use weft_domain::Timestamp;
use weft_domain::placement::MOST_MEMORY_MB;
use weft_ports::{MemoryStops, ProcessStatus};

use super::turns::Look;
use super::{Apps, split_id};

/// How often at most a process says that something it started was stopped.
const CHILDREN_EVERY: Duration = Duration::from_secs(60);

/// What was counted of each process, by its id.
#[derive(Debug, Default)]
pub(super) struct Watch(Mutex<BTreeMap<String, Watched>>);

#[derive(Debug, Default)]
struct Watched {
    /// What had been counted when it was last looked at.
    counted: MemoryStops,
    /// Something was stopped since the last turn, held to this many MB, and is not told of yet.
    fresh: Option<u64>,
    /// The same, before that, and the process ran on.
    child: Option<u64>,
    /// When it last said so of something it started.
    said: Option<Timestamp>,
}

impl Watch {
    /// What the agent before this one had counted.
    pub(super) fn new(counted: BTreeMap<String, (u64, u64)>) -> Self {
        let watched = |(stopped, at_limit)| Watched {
            counted: MemoryStops { stopped, at_limit, limit_mb: 0 },
            ..Watched::default()
        };
        Self(Mutex::new(counted.into_iter().map(|(id, counts)| (id, watched(counts))).collect()))
    }

    /// What the next agent goes on counting from.
    pub(super) fn counted(&self) -> BTreeMap<String, (u64, u64)> {
        let counts = |watched: &Watched| (watched.counted.stopped, watched.counted.at_limit);
        self.all().iter().map(|(id, watched)| (id.clone(), counts(watched))).collect()
    }

    /// `id` runs in a new container, whose counts start at nothing.
    pub(super) fn begin(&self, id: &str) {
        let mut all = self.all();
        let watched = all.entry(id.to_owned()).or_default();
        (watched.counted, watched.fresh) = (MemoryStops::default(), None);
    }

    pub(super) fn end(&self, id: &str) {
        self.all().remove(id);
    }

    fn all(&self) -> MutexGuard<'_, BTreeMap<String, Watched>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Apps {
    /// The limit, in MB, that `id` went over since the last turn, itself or something it started: looked at now. A
    /// process this agent neither started nor was told of by the one before it is counted from now on.
    pub(super) fn over_memory(&self, id: &str) -> Option<u64> {
        let now = self.runtime.memory_stops(id);
        let mut all = self.memory.all();
        if let Some(now) = now {
            let watched =
                all.entry(id.to_owned()).or_insert_with(|| Watched { counted: now, ..Watched::default() });
            if now.over_since(&watched.counted) {
                watched.fresh = Some(now.limit_mb);
            }
            watched.counted = now;
        }
        all.get(id)?.fresh
    }

    /// Looks at each process of `actual` and tells of what was stopped; those of `wanted` that ended are started again.
    pub(super) fn tell_of_memory(
        &self,
        actual: &[(String, ProcessStatus)],
        wanted: &[WantedProcess],
        look: &Look<'_>,
    ) {
        self.forget_old_stops();
        let here: BTreeSet<&str> = actual.iter().map(|(id, _)| id.as_str()).collect();
        self.memory.all().retain(|id, _| here.contains(id.as_str()) || look.leaves(id));
        for (id, status) in actual {
            let ended = matches!(status, ProcessStatus::Exited { .. });
            if !ended {
                self.ran_on(id);
            }
            self.over_memory(id);
            self.say_over_memory(id, ended, ended && wanted.iter().any(|process| process.id == *id));
        }
    }

    /// The same of one process whose container is about to go, and its counts with it; `again` when it is started again.
    pub(super) fn tell_of_memory_at_last(&self, id: &str, again: bool) {
        if self.over_memory(id).is_none() {
            return;
        }
        // Not told whether it ended, it says neither.
        let Ok(all) = self.runtime.processes() else { return };
        let ended = all.iter().any(|(found, s)| found == id && matches!(s, ProcessStatus::Exited { .. }));
        if !ended {
            self.ran_on(id);
        }
        self.say_over_memory(id, ended, again);
    }

    /// Whether this server starts `<project>/<revision>` again by itself when it could not start now: not one a job
    /// builds here, whose deploy fails, nor a frozen one, which the next visitor wakes.
    pub(super) fn is_kept_up(&self, project: &str, revision: &str) -> bool {
        !self.builds(&Upstreams::key(project, revision)) && !self.is_frozen(project, revision)
    }

    /// What was stopped before now did not end the process: it was something it started.
    fn ran_on(&self, id: &str) {
        if let Some(watched) = self.memory.all().get_mut(id) {
            watched.child = watched.fresh.take().or(watched.child);
        }
    }

    /// Writes into the app's log what is known of `id` and may be said now, after all it has printed.
    fn say_over_memory(&self, id: &str, ended: bool, again: bool) {
        let now = self.now();
        let (child, itself) = {
            let mut all = self.memory.all();
            let Some(watched) = all.get_mut(id) else { return };
            let due = watched.said.is_none_or(|said| now.since(said) >= CHILDREN_EVERY);
            let child = if due { watched.child.take() } else { None };
            if child.is_some() {
                watched.said = Some(now);
            }
            (child, if ended { watched.fresh.take() } else { None })
        };
        let Some((project, revision, process)) = split_id(id) else { return };
        if child.is_none() && itself.is_none() {
            return;
        }
        if let Some(mb) = itself.filter(|_| again) {
            self.count_over_memory(Upstreams::key(project, revision), mb);
        }
        self.keep_last_words(id);
        let table = crate::last_routes(&self.data_dir).unwrap_or_default();
        let whose = table.names.get(project).map_or_else(|| "the".to_owned(), |name| format!("{name}'s"));
        let more = |mb| to_give_it_more(&table, project, revision, mb);
        if let Some(mb) = child {
            let said = format!(
                "something {whose} {process} process started went over the {mb} MB of memory the two share, and was \
                 stopped.{}",
                more(mb)
            );
            self.note(project, revision, "memory", said);
        }
        if let Some(mb) = itself {
            let again = if again { " It is started again." } else { "" };
            let said = format!(
                "{whose} {process} process went over its {mb} MB of memory and was stopped.{again}{}",
                more(mb)
            );
            self.note(project, revision, "memory", said);
        }
    }
}

/// How a person gives the app more than `mb`, as the end of a line; nothing where that is the most there is. The command
/// is named only where `table` says both the project's name and whose memory it is, production's or the previews'.
fn to_give_it_more(table: &RoutingTable, project: &str, revision: &str, mb: u64) -> String {
    if mb >= u64::from(MOST_MEMORY_MB) {
        return String::new();
    }
    let known = table.names.get(project).zip(table.runs_as_production(project, revision));
    let command = known.map(|(name, production)| {
        let flag = if production { "--memory-production" } else { "--memory-previews" };
        format!("`weft projects update {name} {flag} <MB>`, or ")
    });
    format!(" To give it more: {}Settings on the dashboard, and then deploy.", command.unwrap_or_default())
}

#[cfg(test)]
#[path = "over_memory_tests.rs"]
mod tests;

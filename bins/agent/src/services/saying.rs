//! What this server says of its services: the newest word on each, sent when it changes and until it is heard, and all of
//! them again once a minute while there is a service to run, for a word that came when it could not count, as during a
//! backup. One thread sends them, one call at a time, so no older word on a service follows a newer one.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_application::redact;
use weft_contracts::agent_services::ServiceWhy;
use weft_contracts::{
    AgentService, AgentServices, EndedServiceWork, ReportedService, ServiceState, ServiceWorkEnd, StartStep,
};
use weft_domain::{Text, without_nul};

use super::Again;

/// How often all of it is said, changed or not.
const AT_LEAST_EVERY: Duration = Duration::from_secs(60);

/// How a service stands, its texts whole and as they were printed: only `Saying::say` makes them fit to send. One cut
/// before that could begin or end inside a password, which nothing finds then.
#[derive(Debug, Clone)]
pub(crate) enum Stands {
    Starting {
        step: StartStep,
        why: Option<String>,
    },
    Running {
        port: u16,
    },
    #[cfg_attr(not(test), expect(dead_code, reason = "said by what starts a service again, #2094"))]
    Stopped {
        why: String,
    },
    #[cfg_attr(not(test), expect(dead_code, reason = "said by what gives a service up, #2094"))]
    Failed {
        why: String,
    },
}

/// How a backup or a restore ended, as `Stands` says it.
#[derive(Debug, Clone)]
#[cfg_attr(not(test), expect(dead_code, reason = "what backs a service up says them, and is not built yet"))]
pub(crate) enum WorkEnd {
    BackedUp { bytes: u64, sha256: String },
    Restored,
    Failed { why: String },
}

#[derive(Debug, Default)]
pub(crate) struct Saying(Mutex<Words>);

#[derive(Debug, Default)]
struct Words {
    /// The newest on each service, by its id, and whether the control plane heard it.
    newest: BTreeMap<String, (ReportedService, bool)>,
    /// When all of them were last heard.
    all_heard: Option<Instant>,
    again: Again,
}

impl Saying {
    fn held(&self) -> MutexGuard<'_, Words> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says how `service` stands, and how its last backup or restore ended, by that work's id. It waits for no call, and
    /// may be said again and again: only a change is news.
    pub(crate) fn say(&self, service: &AgentService, stands: Stands, ended: Option<(&str, WorkEnd)>) {
        let why = |text: String| fit(service, text);
        let state = match stands {
            Stands::Starting { step, why: held_up } => ServiceState::Starting { step, why: held_up.map(why) },
            Stands::Running { port } => ServiceState::Running { port },
            Stands::Stopped { why: text } => ServiceState::Stopped { why: why(text) },
            Stands::Failed { why: text } => ServiceState::Failed { why: why(text) },
        };
        let ended = ended.map(|(work, end)| {
            let end = match end {
                WorkEnd::BackedUp { bytes, sha256 } => {
                    ServiceWorkEnd::BackedUp { bytes, sha256: sha256.into() }
                }
                WorkEnd::Restored => ServiceWorkEnd::Restored,
                WorkEnd::Failed { why: text } => ServiceWorkEnd::Failed { why: why(text) },
            };
            EndedServiceWork { id: work.into(), end }
        });
        self.keep(&service.id, state, ended);
    }

    /// Says that neither the container nor the data of the service `id` is here any more.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "what removes a service calls it, and is not built yet")
    )]
    pub(crate) fn removed(&self, id: &str) {
        self.keep(id, ServiceState::Removed, None);
    }

    fn keep(&self, id: &str, state: ServiceState, ended: Option<EndedServiceWork>) {
        let word = ReportedService { id: id.into(), state, ended };
        let mut words = self.held();
        if words.newest.get(id).is_none_or(|(before, _)| *before != word) {
            words.newest.insert(id.to_owned(), (word, false));
            // News goes at once, whatever failed before.
            words.again.at = None;
        }
    }

    /// What to send at `now` from a server that was `told` this: nothing while the last call is not to go again yet, the
    /// words not heard, or all of them once a minute while there is a service to run. All but "removed" of one that is no
    /// longer named: that was heard and counted. Whether it is all of them goes with it, for `heard`.
    pub(super) fn due(&self, told: Option<&AgentServices>, now: Instant) -> (Vec<ReportedService>, bool) {
        let words = self.held();
        if !words.again.is_due(now) {
            return (Vec::new(), false);
        }
        let has_one = told.is_some_and(|told| !told.services.is_empty());
        let all = has_one && words.all_heard.is_none_or(|at| now.duration_since(at) >= AT_LEAST_EVERY);
        let is_named = |id: &String| {
            told.is_some_and(|told| told.deleted.contains(id) || told.services.iter().any(|of| of.id == *id))
        };
        let goes = |(id, (word, heard)): &(&String, &(ReportedService, bool))| {
            !heard || (all && (word.state != ServiceState::Removed || is_named(id)))
        };
        let going = words.newest.iter().filter(goes).map(|(_, (word, _))| word.clone());
        (going.collect(), all)
    }

    /// `sent` was heard: what was said since is still to go.
    pub(super) fn heard(&self, sent: &[ReportedService], all: bool, now: Instant) {
        let mut words = self.held();
        for word in sent {
            if let Some((newest, heard)) = words.newest.get_mut(word.id.as_str())
                && newest == word
            {
                *heard = true;
            }
        }
        if all {
            words.all_heard = Some(now);
        }
        words.again = Again::default();
    }

    pub(super) fn failed(&self, now: Instant) {
        self.held().again.failed(now);
    }
}

/// `text` fit to send: without the values of `service`'s variables and the key of the bucket its backup goes to, and then
/// its end, as much as the contract has room for. The NULs go first: the contract drops them, and a value with one inside
/// would be whole again after it.
pub(super) fn fit(service: &AgentService, text: String) -> ServiceWhy {
    let key = service.work.as_ref().map(|work| work.bucket.secret_access_key.as_str());
    let values = service.variables.values().map(String::as_str).chain(key);
    end_of(&redact(&without_nul(text), values))
}

fn end_of<const MOST: usize>(text: &str) -> Text<MOST> {
    let from = text.ceil_char_boundary(text.len().saturating_sub(MOST));
    text.get(from..).unwrap_or_default().into()
}

#[cfg(test)]
#[path = "saying_tests.rs"]
mod tests;

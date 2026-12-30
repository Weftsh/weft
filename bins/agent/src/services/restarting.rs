//! A service after its first start: what happened to it goes to the one rule (`weft_application::ServiceUpkeep`), which
//! says when it is started again, said to have stopped, and given up, and nothing here adds to that. Beside it, what the
//! service printed: read on for as long as it runs, so that the runtime lets go of it, and quoted when it is explained.

use std::time::Instant;

use weft_application::{ServiceBar, ServiceKnown, ServiceNews, ServiceTodo, ServiceUpkeep, ServiceWord};
use weft_contracts::{AgentService, StartStep};
use weft_domain::Timestamp;
use weft_domain::marketplace::ServiceStatus;
use weft_ports::Runtime;

use super::running::Running;
use super::saying::{Stands, clean, fit};
use crate::apps::keep_end;

/// The most kept in memory of what one service printed, in bytes, and the most of it that is quoted: beside another
/// quote as long, and the reason, there is room for it in what is said.
const KEPT: usize = 64 * 1024;
const QUOTED: usize = 1_500;
/// How often an output is read on in one look, a megabyte at a time.
const READS: usize = 64;

/// The rule's words where nothing is wrong: how far the start is says as much.
const ON_ITS_WAY: [&str; 2] = ["starting", "fetching its image"];
const WHAT_TO_DO: &str = "Delete it and provision it again.";

/// The rule for one service, on a clock nobody sets.
#[derive(Debug)]
pub(super) struct Upkeep {
    rule: ServiceUpkeep,
    began: Instant,
}

impl Upkeep {
    pub(super) fn new(known: ServiceKnown) -> Self {
        Self { rule: ServiceUpkeep::new(known, Timestamp::from_millis(0)), began: Instant::now() }
    }

    fn at(&self, now: Instant) -> Timestamp {
        Timestamp::from_millis(0).plus(now.saturating_duration_since(self.began))
    }

    pub(super) fn is_given_up(&self) -> bool {
        matches!(self.rule.known(), ServiceKnown::GivenUp(_))
    }
}

/// The end of what a service printed since it was started last.
#[derive(Debug, Default)]
pub(super) struct Printed {
    kept: String,
    next: u64,
}

impl Printed {
    /// Reads on: what was read before is the runtime's to let go of.
    pub(super) fn read(&mut self, runtime: &dyn Runtime, id: &str) {
        for _ in 0..READS {
            let (more, reached) = runtime.read_output(id, self.next);
            if more.is_empty() {
                break;
            }
            self.next = reached;
            self.kept.push_str(&more);
            keep_end(&mut self.kept, KEPT);
        }
    }

    pub(super) fn quoted(&self, service: &AgentService) -> String {
        quoted(service, self.kept.clone())
    }

    /// Why it ended, where the runtime says `code` and `tail`. A last line of that which the service did not print is
    /// the runtime's own, as that its network ended.
    pub(super) fn why_ended(&self, service: &AgentService, code: Option<i32>, tail: &str) -> String {
        let how = code.map_or_else(|| "it exited".to_owned(), |code| format!("it exited with code {code}"));
        if service.cannot_start.is_some() {
            // A line of `tail` may be the service's own, as what it printed may not have been read to its end.
            return how;
        }
        let tail = tail.trim_end();
        let last = tail.rsplit_once('\n').map(|(_, last)| last).or((self.next == 0).then_some(tail));
        let own = last.filter(|last| !last.is_empty() && !self.kept.trim_end().ends_with(last));
        let own = own.map(|own| format!(", {own}")).unwrap_or_default();
        said_with(format!("{how}{own}"), &quoted(service, self.kept.clone()))
    }
}

/// The end of what was `printed`, cut only once the values of `service`'s variables are out. Nothing of one that cannot be
/// started: its password no longer opens, so no variable here says what to take out.
pub(super) fn quoted(service: &AgentService, printed: String) -> String {
    if service.cannot_start.is_some() {
        return String::new();
    }
    let text = clean(service, printed);
    let text = text.trim_end();
    text.get(text.ceil_char_boundary(text.len().saturating_sub(QUOTED))..).unwrap_or_default().to_owned()
}

pub(super) fn said_with(why: String, printed: &str) -> String {
    if printed.is_empty() { why } else { format!("{why}. It printed:\n{printed}") }
}

impl Running {
    /// Whether it is known what the agents before this one wrote down of it, read again at each look until it is. Until
    /// then it may have been given up: nothing is done for it, and why is said.
    pub(super) fn knows(&mut self, service: &AgentService) -> bool {
        if !self.is_known {
            match self.folder.known() {
                Ok(known) => (self.upkeep, self.is_known) = (Upkeep::new(known), true),
                Err(why) => {
                    self.say(service, Stands::Starting { step: StartStep::Starting, why: Some(why) });
                }
            }
        }
        self.is_known
    }

    /// Tells the rule `news`, says what it answers, and gives the service up where that is the answer.
    pub(super) fn tell(
        &mut self,
        service: &AgentService,
        news: ServiceNews<'_>,
        now: Instant,
    ) -> ServiceTodo {
        let filled = self.filled.clone().filter(|_| self.unsettled.is_none());
        let no_room = self.unsettled.clone().or_else(|| self.floor.refusal());
        let bar = match (&service.cannot_start, &filled, &no_room) {
            (Some(why), ..) => Some(ServiceBar::CannotStart(why.as_str())),
            (None, Some(why), _) => Some(ServiceBar::Filled(why)),
            (None, None, Some(why)) => Some(ServiceBar::NoRoom(why)),
            (None, None, None) => None,
        };
        // The rule says it again later, when the variables may be others, or not known any more.
        let heard = match news {
            ServiceNews::Ended(why) | ServiceNews::NotFetched(why) => clean(service, why.to_owned()),
            _ => String::new(),
        };
        let news = match news {
            ServiceNews::Ended(_) => ServiceNews::Ended(&heard),
            ServiceNews::NotFetched(_) => ServiceNews::NotFetched(&heard),
            other => other,
        };
        let at = self.upkeep.at(now);
        let next = self.upkeep.rule.next(news, bar, at);
        match next.say {
            Some(ServiceWord { status: ServiceStatus::Failed, why }) => {
                self.give_up(service, why.unwrap_or_default());
            }
            Some(word) => self.say_word(service, word),
            None => {}
        }
        next.todo
    }

    fn say_word(&mut self, service: &AgentService, word: ServiceWord) {
        let why = word.why.unwrap_or_default();
        let stopped = word.status == ServiceStatus::Stopped;
        if !stopped {
            self.quoted = None;
        } else if let Err(why) = self.apps.service_ports().ended(&self.id) {
            self.trouble = Some(why);
        }
        let stands = match (word.status, self.apps.service_ports().of(&self.id)) {
            (ServiceStatus::Running, Some(port)) if self.trouble.is_none() => Stands::Running { port },
            (ServiceStatus::Running, _) => {
                Stands::Starting { step: StartStep::Starting, why: self.trouble.clone() }
            }
            _ if stopped => Stands::Stopped { why: self.in_full(service, why) },
            _ => {
                let has_image = self.image.kept(&service.image).is_some();
                let step = if has_image { StartStep::Starting } else { StartStep::FetchingImage };
                let held_up = !ON_ITS_WAY.contains(&why.as_str());
                Stands::Starting { step, why: held_up.then(|| self.with_trouble(why)) }
            }
        };
        self.say(service, stands);
    }

    /// Never started again, by this agent or the next: that is written down first, then its container goes, and only then
    /// is it said (`SaidAsWritten`). What fails of it is done at the next look.
    fn give_up(&mut self, service: &AgentService, why: String) {
        let written = match self.folder.given_up() {
            Ok(Some(before)) => Ok(before),
            Ok(None) => {
                let why = fit(service, format!("{}\n{WHAT_TO_DO}", self.in_full(service, why)));
                self.folder.note_given_up(why.as_str()).map(|()| why.as_str().to_owned())
            }
            // What is there may be an earlier agent's word, which is not written over.
            Err(unread) => Err(format!("cannot write down that the service was given up: {unread}")),
        };
        let gone = written.and_then(|why| {
            self.apps.runtime().stop(&self.id).map_err(|e| e.to_string())?;
            self.apps.service_ports().ended(&self.id).map(|()| why)
        });
        self.say(
            service,
            match gone {
                Ok(why) => Stands::Failed { why },
                Err(why) => Stands::Starting { step: StartStep::Starting, why: Some(why) },
            },
        );
    }

    /// `why`, after what this agent itself found of one that runs.
    fn with_trouble(&self, why: String) -> String {
        match &self.trouble {
            Some(trouble) => format!("{trouble}; {why}"),
            None => why,
        }
    }

    /// The same, and the end of what one that runs has printed: as it was when this was first said, or each line it prints
    /// would be news. Of one that ended, the rule's own words hold it.
    fn in_full(&mut self, service: &AgentService, why: String) -> String {
        let why = self.with_trouble(why);
        if self.runs != Some(true) {
            return why;
        }
        let printed = self.quoted.get_or_insert_with(|| quoted(service, self.printed.kept.clone()));
        said_with(why, printed)
    }

    pub(super) fn say(&mut self, service: &AgentService, stands: Stands) {
        if self.said.as_ref() != Some(&stands) {
            self.log(service, &stands);
            self.said = Some(stands.clone());
        }
        self.services.saying.say(service, stands, self.works.ended());
    }

    /// One line for each word that is not the one before. One that runs and does not listen yet is no trouble.
    fn log(&self, service: &AgentService, stands: &Stands) {
        let (state, why) = match stands {
            Stands::Starting { why: None, .. } => return,
            Stands::Starting { why: Some(why), .. } => ("starting", why.as_str()),
            Stands::Running { .. } => ("running", ""),
            Stands::Stopped { why } => ("stopped", why.as_str()),
            Stands::Failed { why } => ("failed", why.as_str()),
        };
        let reason = fit(service, why.to_owned());
        if self.runs == Some(true) && matches!(stands, Stands::Starting { .. } | Stands::Running { .. }) {
            tracing::info!(service = self.id, state, %reason, "a service runs");
        } else {
            tracing::warn!(service = self.id, state, %reason, "a service does not run as it should");
        }
    }
}

#[cfg(test)]
#[path = "restarting_tests.rs"]
mod tests;

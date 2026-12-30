//! When a marketplace service is started, started again, said to have stopped, and given up. The agent tells the rule what
//! happened, what holds a start back and the time, does what it answers and says what it answers, and nothing beside it.
//! One that has listened holds data somebody relies on, so it is tried for as long as it is there. One that never did
//! holds nothing yet: it is given up, for good, and is deleted and provisioned again. Every status said after another
//! is a step of `TRANSITIONS`, so the control plane passes none over.

use std::time::Duration;

use weft_domain::Timestamp;
use weft_domain::marketplace::ServiceStatus;

/// How long one that has never listened is tried, from its first start; or from the first try to fetch its image, where
/// it never came to a start.
const TRIED_FOR: Duration = Duration::from_secs(600);
/// One that has listened this long without ending is healthy: its next end counts as its first. A silence shorter than
/// `SILENT_FOR` is one look without an answer, and no break.
const HEALTHY_AFTER: Duration = Duration::from_secs(600);
/// This many ends within `OFTEN_WITHIN` are said, however soon it was started again after each.
const OFTEN: usize = 5;
const OFTEN_WITHIN: Duration = Duration::from_secs(600);
/// One that has listened may be silent this long, as for a restart, before it is said to have stopped.
const SILENT_FOR: Duration = Duration::from_secs(60);

/// What outlives the agent: it writes this down when it changes, and hands it to the rule when it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceKnown {
    NeverListened,
    Listened,
    /// It never listened and has failed, with why.
    GivenUp(String),
}

/// What happened to a service since the rule was last asked. Each end is told once; the others may be told at each look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceNews<'a> {
    /// Only time went by.
    Nothing,
    /// A try to fetch its image began.
    Fetching,
    /// That try ended, and the image is there.
    Fetched,
    /// That try ended without the image, with why.
    NotFetched(&'a str),
    /// Its process runs, and does not listen.
    Runs,
    /// Its process runs, and listens.
    Listens,
    /// Its process ended, or could not be started, with why.
    Ended(&'a str),
    /// The floor of its server's disk stopped it: no end of its own.
    Stopped,
}

/// What keeps a service from being started, for as long as the agent hands it in. One that runs is left to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceBar<'a> {
    /// Its server has no room now, with why. That passes, so nothing is given up for it.
    NoRoom(&'a str),
    /// The floor of its server's disk stopped it, with why. That passes too, and it is said at once.
    Filled(&'a str),
    /// The control plane told its server that it cannot be started, with why.
    CannotStart(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceTodo {
    /// Start it, after fetching its image where that is not there. How soon a failed fetch is tried again is the
    /// fetcher's to say.
    Start,
    /// Start it at this moment, and not before.
    Wait(Timestamp),
    Leave,
    /// Stop it if it runs, and never start it again.
    GiveUp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceWord {
    pub status: ServiceStatus,
    /// `None` when it runs and listens: there is nothing to explain.
    pub why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceNext {
    pub todo: ServiceTodo,
    /// `None` where what was said last still stands.
    pub say: Option<ServiceWord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Process {
    Gone,
    Silent,
    Listening,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Image {
    /// It is there, or no try to fetch it was told of.
    Settled,
    Fetching,
    Failed(String),
}

/// One service, as its thread in the agent follows it.
#[derive(Debug, Clone)]
pub struct ServiceUpkeep {
    known: ServiceKnown,
    process: Process,
    image: Image,
    /// From when `TRIED_FOR` runs: its first start, or its first fetch while `started` is false.
    tried_since: Option<Timestamp>,
    started: bool,
    /// When it was last seen to stop listening, or this agent began.
    silent_since: Timestamp,
    /// From when `HEALTHY_AFTER` runs: since when it has listened, with no end and no silence of `SILENT_FOR` between.
    listened_since: Option<Timestamp>,
    /// Its ends since it was last healthy, and why the last one was.
    ends: u32,
    last_end: String,
    /// When it ended, within `OFTEN_WITHIN` of the last time.
    recent: Vec<Timestamp>,
    /// Whether it ended `OFTEN` times and has not listened since.
    often: bool,
    not_before: Option<Timestamp>,
    no_room: bool,
    said: Option<ServiceStatus>,
}

impl ServiceUpkeep {
    /// A service as an agent that starts finds it: its waits and its minutes begin now, whatever the agent before had
    /// counted.
    pub fn new(known: ServiceKnown, now: Timestamp) -> Self {
        Self {
            known,
            process: Process::Gone,
            image: Image::Settled,
            tried_since: None,
            started: false,
            silent_since: now,
            listened_since: None,
            ends: 0,
            last_end: String::new(),
            recent: Vec::new(),
            often: false,
            not_before: None,
            no_room: false,
            said: None,
        }
    }

    /// What the next agent has to be handed.
    pub fn known(&self) -> &ServiceKnown {
        &self.known
    }

    /// What to do now and what to say, after `news`, while `bar` holds a start back.
    pub fn next(
        &mut self,
        news: ServiceNews<'_>,
        bar: Option<ServiceBar<'_>>,
        now: Timestamp,
    ) -> ServiceNext {
        self.hear(news, now);
        let no_room = matches!(bar, Some(ServiceBar::NoRoom(_) | ServiceBar::Filled(_)));
        if self.no_room && !no_room {
            // There is room again. What went by without it does not count against the service.
            self.tried_since = Some(now);
            self.started = self.runs();
        }
        self.no_room = no_room;
        if let Some(why) = self.lost(bar, now) {
            self.known = ServiceKnown::GivenUp(why);
        }
        let say = self.word(bar, now);
        if let Some(word) = &say {
            self.said = Some(word.status);
        }
        ServiceNext { todo: self.todo(bar, now), say }
    }

    fn hear(&mut self, news: ServiceNews<'_>, now: Timestamp) {
        let healthy = self.listened_since.is_some_and(|since| now.since(since) >= HEALTHY_AFTER);
        if healthy && self.process == Process::Listening {
            self.ends = 0;
        }
        match news {
            ServiceNews::Nothing => {}
            ServiceNews::Fetching => self.fetch(Image::Fetching, now),
            ServiceNews::Fetched => self.image = Image::Settled,
            ServiceNews::NotFetched(why) => self.fetch(Image::Failed(why.to_owned()), now),
            ServiceNews::Runs => {
                self.start(now);
                self.fall_silent(Process::Silent, now);
            }
            ServiceNews::Listens => {
                self.start(now);
                self.often = false;
                if self.process != Process::Listening {
                    let goes_on = now.since(self.silent_since) < SILENT_FOR;
                    self.listened_since = self.listened_since.filter(|_| goes_on).or(Some(now));
                    self.process = Process::Listening;
                }
                if self.known == ServiceKnown::NeverListened {
                    self.known = ServiceKnown::Listened;
                }
            }
            ServiceNews::Ended(why) => {
                self.start(now);
                self.fall_silent(Process::Gone, now);
                self.listened_since = None;
                self.ends = self.ends.saturating_add(1);
                why.clone_into(&mut self.last_end);
                self.recent.retain(|end| now.since(*end) < OFTEN_WITHIN);
                self.recent.push(now);
                self.often |= self.recent.len() >= OFTEN;
                self.not_before = Some(now.plus(service_restart_delay(self.ends)));
            }
            ServiceNews::Stopped => {
                self.fall_silent(Process::Gone, now);
                self.listened_since = None;
            }
        }
    }

    fn fetch(&mut self, image: Image, now: Timestamp) {
        self.image = image;
        self.tried_since.get_or_insert(now);
    }

    /// It was started, however that went: the first time, its ten minutes begin.
    fn start(&mut self, now: Timestamp) {
        if !self.started {
            self.started = true;
            self.tried_since = Some(now);
        }
    }

    fn fall_silent(&mut self, process: Process, now: Timestamp) {
        if self.process == Process::Listening {
            self.silent_since = now;
        }
        self.process = process;
    }

    fn runs(&self) -> bool {
        self.process != Process::Gone
    }

    /// Why it is given up now, if it is.
    fn lost(&self, bar: Option<ServiceBar<'_>>, now: Timestamp) -> Option<String> {
        if self.known != ServiceKnown::NeverListened {
            return None;
        }
        match bar {
            Some(ServiceBar::CannotStart(_)) if !self.runs() => return Some(self.standing(bar)),
            Some(_) => return None,
            None => {}
        }
        let over = self.tried_since.is_some_and(|since| now.since(since) >= TRIED_FOR);
        if !over || self.image == Image::Fetching {
            return None;
        }
        if self.started {
            let minutes = TRIED_FOR.as_secs() / 60;
            return Some(format!("it did not listen within {minutes} minutes: {}", self.standing(bar)));
        }
        matches!(self.image, Image::Failed(_)).then(|| self.standing(bar))
    }

    fn todo(&self, bar: Option<ServiceBar<'_>>, now: Timestamp) -> ServiceTodo {
        if matches!(self.known, ServiceKnown::GivenUp(_)) {
            return ServiceTodo::GiveUp;
        }
        if self.runs() || bar.is_some() || self.image == Image::Fetching {
            return ServiceTodo::Leave;
        }
        self.not_before.filter(|until| now < *until).map_or(ServiceTodo::Start, ServiceTodo::Wait)
    }

    fn word(&self, bar: Option<ServiceBar<'_>>, now: Timestamp) -> Option<ServiceWord> {
        let cannot_start = matches!(bar, Some(ServiceBar::CannotStart(_)));
        let explained = |status, why| Some(ServiceWord { status, why: Some(why) });
        if let ServiceKnown::GivenUp(why) = &self.known {
            return explained(ServiceStatus::Failed, why.clone());
        }
        if self.process == Process::Listening {
            // Said once also of one that cannot be started again: from `provisioning` there is no step to `stopped`, so
            // its end could not be said otherwise.
            let news = !cannot_start || self.said != Some(ServiceStatus::Running);
            return news.then_some(ServiceWord { status: ServiceStatus::Running, why: None });
        }
        if cannot_start && self.runs() {
            return None;
        }
        if self.known == ServiceKnown::NeverListened {
            return explained(ServiceStatus::Provisioning, self.standing(bar));
        }
        let stopped = cannot_start
            || matches!(bar, Some(ServiceBar::Filled(_)))
            || self.often
            || self.said == Some(ServiceStatus::Stopped)
            || now.since(self.silent_since) >= SILENT_FOR;
        if stopped { explained(ServiceStatus::Stopped, self.standing(bar)) } else { None }
    }

    /// Where one that does not listen stands, in words, with how often it ended.
    fn standing(&self, bar: Option<ServiceBar<'_>>) -> String {
        let stands = match (bar, &self.image) {
            _ if self.runs() => "it runs, but does not listen".to_owned(),
            (Some(ServiceBar::NoRoom(why) | ServiceBar::Filled(why) | ServiceBar::CannotStart(why)), _) => {
                why.to_owned()
            }
            (None, Image::Fetching) => "fetching its image".to_owned(),
            (None, Image::Failed(why)) => format!("its image could not be fetched: {why}"),
            (None, Image::Settled) => "starting".to_owned(),
        };
        match self.ends {
            0 => stands,
            1 => format!("{stands}; it ended once: {}", self.last_end),
            ends => format!("{stands}; it ended {ends} times, the last time: {}", self.last_end),
        }
    }
}

/// How long a service stays down after its `ends`th end in a row: 1, 2, 4 seconds and so on, five minutes at most. An
/// app's waits are others (`restart_delay`).
fn service_restart_delay(ends: u32) -> Duration {
    const MOST: u64 = 300;
    Duration::from_secs((1_u64 << ends.saturating_sub(1).min(16)).min(MOST))
}

#[cfg(test)]
#[path = "service_upkeep_tests.rs"]
mod tests;

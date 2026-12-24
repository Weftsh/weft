//! The last known verdict on each custom domain, and the looks under way at it (decision 0098,
//! `specs/tla/DomainLooks.tla`): one process's own, behind one lock. A verdict counts only for the address it was made
//! against, and one from a look begun earlier never takes the place of a later one's.

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use weft_domain::{CustomDomain, DomainStatus, Timestamp};

use crate::domain_checks::KEPT_FOR;

/// How long a verdict nobody asks for is kept.
pub(crate) const LET_GO_AFTER: Duration = Duration::from_secs(24 * 3_600);

/// What a look is made against: production's name, and where it is reached.
pub(crate) type Against = (String, BTreeSet<IpAddr>);

/// What a look found, and which look it was.
#[derive(Debug, Clone)]
struct Kept {
    look: u64,
    at: Timestamp,
    against: Against,
    status: DomainStatus,
}

/// A look under way. One on the side is waited for by whoever has no verdict: `over` closes as it ends.
#[derive(Debug)]
struct UnderWay {
    look: u64,
    against: Against,
    over: Option<watch::Receiver<()>>,
}

#[derive(Debug)]
struct OfDomain {
    asked: Timestamp,
    kept: Option<Kept>,
    under_way: Vec<UnderWay>,
}

#[derive(Debug, Default)]
struct Held {
    domains: HashMap<String, OfDomain>,
    /// The looks begun so far, which numbers them.
    begun: u64,
}

impl Held {
    fn of(&mut self, domain: &CustomDomain, now: Timestamp) -> &mut OfDomain {
        let of = self.domains.entry(domain.to_string()).or_insert_with(|| OfDomain {
            asked: now,
            kept: None,
            under_way: Vec::new(),
        });
        of.asked = now;
        of
    }
}

/// The verdicts of this process. Clones share them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Verdicts(Arc<Mutex<Held>>);

/// What there is to do for a call that asks for a verdict: a look to make on the side, and one to wait for, its own or
/// another call's, where there is no verdict to answer with.
#[derive(Debug, Default)]
pub(crate) struct Asked {
    pub(crate) look: Option<Look>,
    pub(crate) wait: Option<watch::Receiver<()>>,
}

impl Verdicts {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets go of every verdict nobody asked for in a day.
    pub(crate) fn let_go(&self, now: Timestamp) {
        self.held().domains.retain(|_, of| !of.under_way.is_empty() || now.since(of.asked) < LET_GO_AFTER);
    }

    /// Lets go of what is kept of `domain`, which was removed, and of what the looks under way at it find.
    pub(crate) fn forget(&self, domain: &str) {
        self.held().domains.remove(domain);
    }

    /// The last known verdict on `domain` against `against`, however old.
    pub(crate) fn last(&self, domain: &CustomDomain, against: &Against) -> Option<DomainStatus> {
        let held = self.held();
        let kept = held.domains.get(domain.as_str())?.kept.as_ref()?;
        (&kept.against == against).then(|| kept.status.clone())
    }

    /// The verdict on `domain` against `against` from within `KEPT_FOR`.
    pub(crate) fn recent(
        &self,
        domain: &CustomDomain,
        against: &Against,
        now: Timestamp,
    ) -> Option<DomainStatus> {
        let mut held = self.held();
        let kept = held.of(domain, now).kept.as_ref()?;
        (&kept.against == against && is_recent(kept, now)).then(|| kept.status.clone())
    }

    /// Asks for `domain`'s verdict against `against`: a look begins on the side where the last is older than
    /// `KEPT_FOR` or there is none, unless one is under way.
    pub(crate) fn ask(&self, domain: &CustomDomain, against: &Against, now: Timestamp) -> Asked {
        let mut held = self.held();
        let of = held.of(domain, now);
        let kept = of.kept.as_ref().filter(|kept| &kept.against == against);
        if kept.is_some_and(|kept| is_recent(kept, now)) {
            return Asked::default();
        }
        let known = kept.is_some();
        let on_the_side = |under: &UnderWay| under.over.clone().filter(|_| &under.against == against);
        if let Some(over) = of.under_way.iter().find_map(on_the_side) {
            return Asked { look: None, wait: (!known).then_some(over) };
        }
        let (ends, over) = watch::channel(());
        let look = self.begun(&mut held, domain, against, now, Some((ends, over.clone())));
        Asked { look: Some(look), wait: (!known).then_some(over) }
    }

    /// Begins a look somebody waits for to its end.
    pub(crate) fn begin(&self, domain: &CustomDomain, against: &Against, now: Timestamp) -> Look {
        self.begun(&mut self.held(), domain, against, now, None)
    }

    fn begun(
        &self,
        held: &mut Held,
        domain: &CustomDomain,
        against: &Against,
        now: Timestamp,
        side: Option<(watch::Sender<()>, watch::Receiver<()>)>,
    ) -> Look {
        held.begun += 1;
        let look = held.begun;
        let (ends, over) = side.unzip();
        held.of(domain, now).under_way.push(UnderWay { look, against: against.clone(), over });
        Look {
            verdicts: self.clone(),
            look,
            at: now,
            domain: domain.clone(),
            against: against.clone(),
            _ends: ends,
        }
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.held().domains.len()
    }
}

fn is_recent(kept: &Kept, now: Timestamp) -> bool {
    now >= kept.at && now.since(kept.at) < KEPT_FOR
}

/// A look under way. Dropped, it is over, kept or not: one that panicked or was given up keeps nobody from the next.
#[derive(Debug)]
pub(crate) struct Look {
    verdicts: Verdicts,
    look: u64,
    at: Timestamp,
    pub(crate) domain: CustomDomain,
    pub(crate) against: Against,
    /// Closed after `drop` has run, so whoever waits finds what was kept.
    _ends: Option<watch::Sender<()>>,
}

impl Look {
    /// Keeps what this look found, unless a look begun after it was kept first, or the domain was removed meanwhile.
    pub(crate) fn keep(self, status: DomainStatus) {
        let mut held = self.verdicts.held();
        let Some(of) = held.domains.get_mut(self.domain.as_str()) else { return };
        let let_go_of = of.under_way.iter().all(|under| under.look != self.look);
        if let_go_of || of.kept.as_ref().is_some_and(|kept| kept.look > self.look) {
            return;
        }
        of.kept = Some(Kept { look: self.look, at: self.at, against: self.against.clone(), status });
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        if let Some(of) = self.verdicts.held().domains.get_mut(self.domain.as_str()) {
            of.under_way.retain(|under| under.look != self.look);
        }
    }
}

#[cfg(test)]
#[path = "domain_verdicts_tests.rs"]
mod tests;

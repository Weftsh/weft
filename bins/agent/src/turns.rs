//! Whose turn it is (`specs/tla/AppTurns.tla`, decision 0017). What is done to one app (a launch, a wake, a freeze, a
//! restart, the disk floor's stop) takes that app's turn, so none of it acts on what another is halfway through; what is
//! done to different apps overlaps, so none waits for as long as another app takes to listen.
//!
//! The house-keeping looks at every app at once. No turn begins while it looks, which waits for nothing, and it leaves
//! the apps whose turn was taken by then as they are, for its next look.

use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Default)]
pub(crate) struct Turns {
    now: Mutex<Now>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Now {
    /// The apps whose turn is taken, by `<project>/<revision>`.
    taken: BTreeSet<String>,
    looking: bool,
}

/// One app's turn, until it is dropped.
#[derive(Debug)]
pub(crate) struct Turn<'a> {
    turns: &'a Turns,
    app: String,
}

/// A look at every app, until it is dropped: no turn begins meanwhile.
#[derive(Debug)]
pub(crate) struct Look<'a> {
    turns: &'a Turns,
    busy: BTreeSet<String>,
}

impl Turns {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn once(&self, free: impl Fn(&Now) -> bool) -> MutexGuard<'_, Now> {
        self.changed.wait_while(self.now(), |now| !free(now)).unwrap_or_else(PoisonError::into_inner)
    }

    /// `app`'s turn, once nobody has it.
    pub(crate) fn of(&self, app: &str) -> Turn<'_> {
        self.once(|now| !now.looking && !now.taken.contains(app)).taken.insert(app.to_owned());
        Turn { turns: self, app: app.to_owned() }
    }

    /// `app`'s turn, if nobody has it now.
    pub(crate) fn of_if_free(&self, app: &str) -> Option<Turn<'_>> {
        let free = self.once(|now| !now.looking).taken.insert(app.to_owned());
        free.then(|| Turn { turns: self, app: app.to_owned() })
    }

    /// The apps whose turn is taken now.
    pub(crate) fn taken(&self) -> BTreeSet<String> {
        self.now().taken.clone()
    }

    /// A look at every app, beside the turns taken now.
    pub(crate) fn look(&self) -> Look<'_> {
        let mut now = self.once(|now| !now.looking);
        now.looking = true;
        Look { turns: self, busy: now.taken.clone() }
    }

    /// A look while nobody has a turn, if nobody has one now.
    pub(crate) fn look_alone(&self) -> Option<Look<'_>> {
        let mut now = self.now();
        let alone = !now.looking && now.taken.is_empty();
        now.looking |= alone;
        drop(now);
        alone.then(|| Look { turns: self, busy: BTreeSet::new() })
    }
}

impl<'a> Look<'a> {
    /// The apps whose turn was taken when it began, which it leaves as they are.
    pub(crate) fn busy(&self) -> &BTreeSet<String> {
        &self.busy
    }

    /// Whether process `id` is of one of them.
    pub(crate) fn leaves(&self, id: &str) -> bool {
        super::app_of(id).is_some_and(|app| self.busy.contains(&app))
    }

    /// Ends the look with the turns of `apps`, none of them busy, which nobody has between the two.
    pub(crate) fn hand_on(self, apps: BTreeSet<String>) -> Vec<Turn<'a>> {
        self.turns.now().taken.extend(apps.iter().cloned());
        apps.into_iter().map(|app| Turn { turns: self.turns, app }).collect()
    }
}

impl Turn<'_> {
    pub(crate) fn app(&self) -> &str {
        &self.app
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.turns.now().taken.remove(&self.app);
        self.turns.changed.notify_all();
    }
}

impl Drop for Look<'_> {
    fn drop(&mut self) {
        self.turns.now().looking = false;
        self.turns.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod tests;

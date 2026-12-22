//! The agent moving between releases (decision 0069): taking one or going back as the control plane says, then
//! stopping for systemd to start the release `current` now names, with the apps serving throughout (decision 0034);
//! and going back by itself when a release on trial cannot reach the control plane.

use std::time::{Duration, Instant};

use weft_contracts::{Update, WentBack};

use crate::releases::NotMoved;
use crate::{Agent, Moved, Releases};

/// How long a release on trial may go without a claim answered before the agent goes back by itself.
pub(crate) const TRIAL_REACH: Duration = Duration::from_secs(5 * 60);

/// What it notes then. The release before it, started again, reads the note and says so (`WentBack::unanswered`), so
/// these words stay as they are.
pub(crate) const UNANSWERED: &str = "it could not reach the control plane for five minutes";

impl Agent {
    /// The same agent, taking releases into and from `releases` (tests use a folder and a key of their own).
    #[must_use]
    pub fn with_releases(mut self, releases: Releases) -> Self {
        self.client.updates_itself(releases.updates_itself());
        self.releases = releases;
        self
    }

    /// Why this agent does not take releases itself, if it does not: for its first line.
    pub fn why_not_updating(&self) -> Option<String> {
        self.releases.why_not()
    }

    /// What its claims say of the release it last went back from, or was told to take and could not.
    pub(crate) fn went_back(&self) -> Option<WentBack> {
        self.releases.went_back().or_else(|| self.retaking.said(Instant::now()))
    }

    /// Does what the control plane said. True when the agent should now stop, for systemd to start the release
    /// `current` names. A release that is not one to run is noted, so its next claim says so, which holds it back; one
    /// it could not get is asked for again, later each time.
    pub(crate) fn move_agent(&self, update: &Update) -> bool {
        match self.releases.apply(update) {
            Ok(Moved::Took(version)) => {
                eprintln!("took release {version}: stopping for it to start, the apps keep serving");
                true
            }
            Ok(Moved::WentBack) => {
                eprintln!(
                    "went back to the release before, as the control plane said: stopping for it to start"
                );
                true
            }
            Err(error) => {
                eprintln!("did not move: {error}");
                let Update::Take { version, .. } = update else { return false };
                match error {
                    NotMoved::ForNow(why) => {
                        let waits = self.retaking.could_not(version, &why, Instant::now());
                        eprintln!("asks for release {version} again in {} minutes", waits.as_secs() / 60);
                    }
                    NotMoved::ForGood(why) => {
                        if let Err(error) = self.releases.could_not_run(version, &why) {
                            eprintln!("{error}");
                        }
                    }
                }
                false
            }
        }
    }

    /// When the release on trial has gone `TRIAL_REACH` since `started` without a claim answered, goes back to the
    /// one before, noting why. True when the agent should now stop.
    pub(crate) fn give_up_on_trial(&self, started: Instant) -> bool {
        let Some(version) = self.releases.on_trial() else { return false };
        if started.elapsed() < TRIAL_REACH {
            return false;
        }
        let why = UNANSWERED;
        match self.releases.go_back(Some((&version, why))) {
            Ok(()) => {
                eprintln!("went back from release {version}: {why}");
                true
            }
            Err(error) => {
                eprintln!("could not go back from release {version}: {error}");
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;

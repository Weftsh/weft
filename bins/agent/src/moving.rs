//! The agent moving between releases (decision 0069): taking one or going back as the control plane says, then
//! stopping for systemd to start the release `current` now names, with the apps serving throughout (decision 0034);
//! and going back by itself when a release on trial cannot reach the control plane.

use std::time::{Duration, Instant};

use weft_contracts::Update;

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

    /// Does what the control plane said. True when the agent should now stop, for systemd to start the release
    /// `current` names. A release it could not take is noted, so its next claim says so and halts the rollout.
    /// Which apps answer is noted before anything changes, for the release to be judged by (`after_release`).
    pub(crate) fn move_agent(&self, update: &Update) -> bool {
        let replaced = match update {
            Update::Take { version, .. } if self.releases.updates_itself() => {
                Some(self.note_what_answers(version))
            }
            _ => None,
        };
        match self.releases.apply(update) {
            Ok(Moved::Took(version)) => {
                tracing::info!(version, "took a release: stopping for it to start, the apps keep serving");
                true
            }
            Ok(Moved::WentBack) => {
                self.answers.replace(None);
                tracing::info!(
                    "went back to the release before, as the control plane said: stopping for it to start"
                );
                true
            }
            Err(why) => {
                // The release running goes on being judged by its own note.
                if let Some(replaced) = replaced {
                    self.answers.replace(replaced.as_ref());
                }
                self.did_not_move(update, &why);
                false
            }
        }
    }

    fn did_not_move(&self, update: &Update, why: &str) {
        tracing::error!(error = why, "did not move");
        if let Update::Take { version, .. } = update
            && let Err(error) = self.releases.could_not_run(version, why)
        {
            tracing::error!(error, "a release that did not run could not be noted");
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
                self.answers.replace(None);
                tracing::warn!(version, error = why, "went back from a release");
                true
            }
            Err(error) => {
                tracing::error!(version, error, "could not go back from a release");
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "moving_tests.rs"]
mod tests;

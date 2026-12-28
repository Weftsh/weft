//! Deletes the builds of removed previews (decisions 0258 and 1000): every ten minutes the server asks the control plane
//! which of the builds it holds and does not use are gone, and deletes those with everything kept beside them. What is
//! gone is so for good, so one that cannot go right now goes later, with no need to ask again. Each step is one of
//! `specs/tla/PreviewRemovalServer.tla`.

use std::sync::PoisonError;
use std::time::Duration;

use weft_contracts::agent::MOST_NAMED;
use weft_contracts::{ErrorCode, Upstreams};
use weft_domain::Timestamp;

use crate::Agent;
use crate::builds_here::{held, if_free, remove_build, remove_spec};

/// How often it asks about every build here that it does not use.
const EVERY: Duration = Duration::from_secs(10 * 60);
/// How soon after a question that was not answered it asks again.
const AGAIN: Duration = Duration::from_secs(60);

/// How far the server has got with asking about its builds.
#[derive(Debug, Default)]
pub(crate) struct Asking {
    /// When it asks next; at once when it never did.
    due: Option<Timestamp>,
    /// The last one it asked about, where one question did not take them all.
    after: Option<String>,
    /// Those it was told are gone and has not deleted yet, by `<project>/<revision>`.
    told: Vec<String>,
}

impl Agent {
    /// One look, as the agent takes every second on a thread of its own: asks which builds are gone when that is due, and
    /// deletes them.
    pub fn delete_gone_builds(&self) {
        let mut asking = self.gone.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.apps.now();
        if asking.told.is_empty() && asking.due.is_none_or(|due| now >= due) {
            self.ask_what_is_gone(&mut asking, now);
        }
        asking.told.retain(|build| !self.settled(build));
    }

    /// Asks about the next hundred builds that this server does not use: the first ones every ten minutes, and the rest
    /// one question after another.
    fn ask_what_is_gone(&self, asking: &mut Asking, now: Timestamp) {
        let Some(used) = self.used_builds() else { return };
        let after = asking.after.take();
        let unused = held(&self.config.data_dir).into_iter().filter(|build| !used.contains(build));
        let mut unused = unused.filter(|build| after.as_ref().is_none_or(|after| build > after));
        let asked: Vec<String> = unused.by_ref().take(MOST_NAMED).collect();
        let more = unused.next().is_some();
        asking.due = Some(now.plus(EVERY));
        if asked.is_empty() {
            return;
        }
        match self.client.gone_builds(&asked) {
            Ok(gone) => {
                asking.told = asked.iter().filter(|build| gone.contains(*build)).cloned().collect();
                if more {
                    asking.after = asked.last().cloned();
                    asking.due = Some(now);
                }
            }
            // A control plane from before it was asked this.
            Err(error) if error.code == ErrorCode::NotFound => {}
            Err(error) => {
                asking.after = after;
                asking.due = Some(now.plus(AGAIN));
                tracing::warn!(error = %error.message, "which builds are gone was not answered, asking again within a minute");
            }
        }
    }

    /// Deletes `build`, which is gone, and says whether that is settled: not where something here is in the way for now.
    /// One in use after all is left alone, and one that could not be deleted whole is asked about again.
    fn settled(&self, build: &str) -> bool {
        let Some((project, revision)) = build.split_once('/') else { return true };
        let data = &self.config.data_dir;
        let _turn = self.deletion_turn();
        // It may be on its way to the bucket.
        let Some(_nothing_sent) = if_free(&self.keeping.one) else { return false };
        match self.begins(project, revision) {
            Begins::NotNow => return false,
            Begins::InUse => return true,
            Begins::Now => crate::keeping::forget(data, project, revision),
        }
        match remove_build(data, project, revision) {
            Ok(()) => tracing::info!(project, revision, "deleted the build of a removed preview"),
            Err(error) => {
                tracing::error!(project, revision, %error, "could not delete the build of a removed preview");
            }
        }
        true
    }

    /// Looks again whether a build is in use, and if not has it read as missing from then on. Meanwhile no table is
    /// fetched and not written down, and no app is started, frozen or woken, so what this server uses stays the same.
    fn begins(&self, project: &str, revision: &str) -> Begins {
        let Some(_no_table) = if_free(&self.table.taking) else { return Begins::NotNow };
        let Some(_no_change) = self.apps.turn_if_free() else { return Begins::NotNow };
        let Some(used) = self.used_builds() else { return Begins::NotNow };
        if used.contains(&Upstreams::key(project, revision)) {
            return Begins::InUse;
        }
        // Its log is what stays of it, at the control plane; and a command may run in a copy of it.
        if self.apps.build_logs.unsent(project, revision) {
            return Begins::NotNow;
        }
        // One that cannot be removed is said as the rest of the build is to go, which then stays too.
        let _ = remove_spec(&self.config.data_dir, project, revision);
        for problem in self.apps.forget_snapshots_of(project, revision) {
            tracing::error!(project, revision, reason = %problem, "a removed preview's snapshot is still here");
        }
        Begins::Now
    }
}

/// Whether the deletion of a build begins.
enum Begins {
    Now,
    NotNow,
    InUse,
}

#[cfg(test)]
#[path = "gone_builds_tests.rs"]
mod tests;

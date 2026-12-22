//! Production goes on being served while this server builds the deployment it was pointed at (decision 0036;
//! `specs/tla/Promotion.tla`). A promote, or a rollback, names a revision this server may have no build of: a preview
//! built on another server, or one whose build the disk floor removed. Until its build is here and its processes answer,
//! the revision production was served with before is served in its place (`unbuilt`), and this follows it: what
//! production waits for is asked for first and starts as production does, a build that fails is told to the control
//! plane and asked for again, and a job reaches what serves with the key that one knows.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use weft_contracts::{MissingBuild, ReportedApp, ReportedStandIn, Upstreams};
use weft_domain::{KEY_VARIABLE, SaidReason, StandsInFor};

use crate::Agent;
use crate::unbuilt::StandIn;

/// The productions that wait for a build here, as the last table read has it.
#[derive(Debug, Default)]
pub(crate) struct StandingIn(Mutex<Standing>);

#[derive(Debug, Default)]
struct Standing {
    waits: Vec<StandIn>,
    /// Why the last build here of each revision waited for failed, by its key.
    failed: BTreeMap<String, SaidReason>,
    /// The same of a build whose job's end the control plane has yet to be told of.
    unsaid: Option<(String, SaidReason)>,
}

impl StandingIn {
    fn now(&self) -> MutexGuard<'_, Standing> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether production waits here for `revision` of `project`.
    pub(crate) fn waits_for(&self, project: &str, revision: &str) -> bool {
        self.now().waits.iter().any(|wait| wait.project == project && wait.routed == revision)
    }

    /// Takes the productions of `standing_in` this server is to build as those that wait.
    pub(crate) fn follow(&self, standing_in: BTreeSet<StandIn>) {
        let waits: Vec<StandIn> = standing_in.into_iter().filter(|s| s.production && !s.leaving).collect();
        let mut now = self.now();
        now.failed.retain(|key, _| waits.iter().any(|w| Upstreams::key(&w.project, &w.routed) == *key));
        now.waits = waits;
    }

    /// A build of `key` ended as `end` says.
    fn ended(&self, key: &str, end: &Result<(), String>) {
        let mut now = self.now();
        now.unsaid = end.as_ref().err().map(|why| (key.to_owned(), StandsInFor::held(why)));
        if end.is_ok() {
            now.failed.remove(key);
        }
    }

    /// The control plane was told how the last build's job ended, so this server's own word may say why it failed. Said
    /// before, the control plane would take the job's end for one of a build it knew to fail, and leave it out of the
    /// team's activity log.
    pub(crate) fn told(&self) {
        let mut now = self.now();
        if let Some((key, why)) = now.unsaid.take() {
            now.failed.insert(key, why);
        }
    }

    /// The revisions waited for, which are asked for before anything else this server lacks.
    pub(crate) fn asked(&self) -> Vec<MissingBuild> {
        let wanted = |w: &StandIn| MissingBuild {
            project: w.project.as_str().into(),
            revision: w.routed.as_str().into(),
        };
        self.now().waits.iter().map(wanted).collect()
    }

    /// Says on each of `apps` that stands in for another which one, and why its last build here failed.
    pub(crate) fn say(&self, apps: &mut [ReportedApp]) {
        let now = self.now();
        for wait in &now.waits {
            let failed = now.failed.get(&Upstreams::key(&wait.project, &wait.routed)).cloned();
            let stands_in = ReportedStandIn { revision: wait.routed.as_str().into(), failed };
            let served = |app: &ReportedApp| *app.project == wait.project && *app.revision == wait.serves;
            for app in apps.iter_mut().filter(|app| served(app)) {
                app.stands_in_for = Some(stands_in.clone());
            }
        }
    }

    /// Whether `revision` of `project` stands in for another.
    fn serves(&self, project: &str, revision: &str) -> bool {
        self.now().waits.iter().any(|wait| wait.project == project && wait.serves == revision)
    }
}

impl Agent {
    /// Does `build`, a job's build of `revision`, and says how it ended where production waits for it. One that failed
    /// leaves no build behind, so it is asked for again.
    pub(crate) fn while_standing_in(
        &self,
        (project, revision): (&str, &str),
        build: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let waited = self.standing_in.waits_for(project, revision);
        let end = build();
        // The table is read while a job runs, so production may have come to wait for it, or not to, meanwhile.
        if waited || self.standing_in.waits_for(project, revision) {
            if end.is_err() {
                let _ = std::fs::remove_file(self.deploy_spec(project, revision));
            }
            self.standing_in.ended(&Upstreams::key(project, revision), &end);
        }
        end
    }

    fn deploy_spec(&self, project: &str, revision: &str) -> std::path::PathBuf {
        self.config.data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"))
    }

    /// The key a job is delivered to `revision` of `project` with, where it stands in for another: its own, which it
    /// knows a delivery by.
    pub(crate) fn own_key(&self, project: &str, revision: &str) -> Option<String> {
        if !self.standing_in.serves(project, revision) {
            return None;
        }
        self.apps.env(project, revision).remove(KEY_VARIABLE)
    }
}

#[cfg(test)]
#[path = "standing_in_tests.rs"]
mod tests;

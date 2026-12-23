//! Whose turn it is to be built ahead (decision 0094, `specs/tla/BuildServers.tla`). A deployment and its job are two
//! records, written one after the other, so each may say what the other does not: a deployment that is `building` with
//! no job, and a job whose deployment has ended. Both are asked here, once, and a deploy has one of three answers.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{Job, Prebuild, RevisionId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::placing::app_of;
use crate::prebuilds::projects_of;

/// Where a deploy stands among those of its app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// It is the one that may be built ahead.
    First,
    /// An older one comes first, and its job will end it.
    Later,
    /// Its deployment has ended and no server is at work on it: its job is to be closed, and no other waits for it.
    Over,
}

/// The turn of each deploy the queue holds, as it was asked.
#[derive(Debug, Default)]
pub(crate) struct Turns(BTreeMap<RevisionId, Turn>);

impl Turns {
    /// The turn of `revision`: one the queue let go of since is over.
    pub(crate) fn of(&self, revision: &RevisionId) -> Turn {
        self.0.get(revision).copied().unwrap_or(Turn::Over)
    }
}

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// Whose turn it is among the apps of `deploys`: for each, its oldest deploy that the queue holds and that is
    /// building or that a server is at work on, so that two deploys of one app are never built at once, nor their
    /// `release:` commands run.
    pub(crate) async fn turns(&self, deploys: &[&Job]) -> Result<Turns, BuildError> {
        if deploys.is_empty() {
            return Ok(Turns::default());
        }
        let projects = projects_of(deploys);
        let unended = self.jobs.unended(&projects).await?;
        let named: BTreeSet<RevisionId> = unended.iter().map(|job| job.kind.revision().clone()).collect();
        let building = self.deployments.building(&projects, &named).await.map_err(DeployError::from)?;
        let ended: Vec<&Job> = unended.iter().filter(|job| !building.contains(job.kind.revision())).collect();
        let prebuilds = self.prebuilds_of(&ended).await?;
        let now = self.clock.now();
        let at_work = |job: &Job| {
            job.lease.holder(now).is_some()
                || matches!(prebuilds.get(job.kind.revision()), Some(Prebuild::Held(_)))
        };
        let mut apps = BTreeSet::new();
        let turn = |job: &Job| {
            if !building.contains(job.kind.revision()) && !at_work(job) {
                Turn::Over
            } else if apps.insert(app_of(job)) {
                Turn::First
            } else {
                Turn::Later
            }
        };
        let revisions = unended.iter().map(|job| job.kind.revision().clone());
        Ok(Turns(revisions.zip(unended.iter().map(turn)).collect()))
    }
}

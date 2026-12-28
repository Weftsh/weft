//! What waits to be built of a deployment that was removed is not built (decision 0258,
//! `specs/tla/PreviewRemovalQueue.tla`). It ends as any of the team's servers asks for work, as a deploy the plan holds
//! back does, and `settle` looks once more as a job is claimed. A build that is under way runs to its end.

use std::collections::BTreeSet;

use weft_domain::{Job, ProductionAlias, Revision, RevisionId, ServerId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use super::{BuildError, Builds};
use crate::Ended;
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::prebuilds::projects_of;

/// Why a deploy whose deployment was removed is skipped, and why no other build of it is made.
pub(crate) const REMOVED: &str = "its preview was removed before it was built";

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// Those of `waiting` that go on: all but the builds of what was removed, which end here. A deploy's deployment is
    /// skipped and one of `ended`; a prebuild goes with it. One built again stays ready, and is built all the same while
    /// production serves it or can be rolled back to it. While that does not read back it neither goes on nor ends. A run
    /// is a person's command, and none of these.
    pub(crate) async fn without_removed(
        &self,
        server: &ServerId,
        waiting: Vec<Job>,
        ended: &mut Ended,
    ) -> Result<Vec<Job>, BuildError> {
        let builds: Vec<&Job> = waiting.iter().filter(|job| !job.kind.is_run()).collect();
        if builds.is_empty() {
            return Ok(waiting);
        }
        let named: BTreeSet<RevisionId> = builds.iter().map(|job| job.kind.revision().clone()).collect();
        let removed = self.deployments.removed(&projects_of(&builds), &named).await;
        let removed = removed.map_err(DeployError::from)?;
        if removed.is_empty() {
            return Ok(waiting);
        }
        let mut on = Vec::with_capacity(waiting.len());
        for job in waiting {
            if job.kind.is_run() || !removed.contains(job.kind.revision()) {
                on.push(job);
            } else if job.kind.is_deploy() {
                // As one its rules skip, the job did what it was asked. Failed, it would have its team told so.
                if let Some(closed) = self.close(server, &job, Ok(())).await? {
                    self.carry_on(&closed, ended).await;
                }
            } else {
                let kept =
                    if job.kind.only_for().is_some() { self.is_kept(&job).await? } else { Some(false) };
                match kept {
                    Some(true) => on.push(job),
                    Some(false) => {
                        self.close(server, &job, Err(REMOVED.to_owned())).await?;
                    }
                    None => {}
                }
            }
        }
        Ok(on)
    }

    /// Whether the deployment `job` is of was removed.
    pub(crate) async fn is_removed(&self, job: &Job) -> Result<bool, BuildError> {
        let named = BTreeSet::from([job.kind.revision().clone()]);
        let removed = self.deployments.removed(&projects_of(&[job]), &named).await;
        Ok(!removed.map_err(DeployError::from)?.is_empty())
    }

    /// Whether production serves the deployment `job` is of, or can be rolled back to it. Read after it was found
    /// removed: from then on production is never pointed at one that it does not keep. None where it does not read back.
    async fn is_kept(&self, job: &Job) -> Result<Option<bool>, BuildError> {
        let alias = match self.deployments.alias(job.kind.app().0).await {
            Ok(alias) => Some(alias),
            Err(_) => self.named_alone(job).await?.map(|(_, alias)| alias),
        };
        Ok(alias.map(|alias| alias.retains(job.kind.revision())))
    }

    /// The deployment `job` is of and its project's alias, once a read of one of the two failed, which does not say why:
    /// a store that does not answer fails this too, and the claim with it. None is a row that does not read back, which
    /// the store logs, and which holds up `job` alone.
    pub(crate) async fn named_alone(
        &self,
        job: &Job,
    ) -> Result<Option<(Revision, ProductionAlias)>, BuildError> {
        let its = (job.kind.app().0.clone(), job.kind.revision().clone());
        let mut named =
            self.deployments.named(&BTreeSet::from([its.clone()])).await.map_err(DeployError::from)?;
        Ok(named.remove(&its))
    }
}

//! What waits to be built of a deploy that may not go live any more, because its project was stopped, is handed to no
//! server (decision 1829, `TurnAway` in `specs/tla/ProjectStop.tla`). It ends as any of the team's servers asks for work,
//! before its app is given a place, memory or a prebuild. What a server has already is not looked at here.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{Job, PassedByStop, Project, RevisionId, RevisionStatus, ServerId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::Ended;
use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// Those of `waiting` that go on: all but the deploys that a stop of one of `ours`, their projects, passed by. Those
    /// end here as failed, as some of `ended`. A prebuild of one goes on, for the claim to close: no deploy waits for it.
    pub(crate) async fn without_passed(
        &self,
        server: &ServerId,
        ours: &[Project],
        waiting: Vec<Job>,
        ended: &mut Ended,
    ) -> Result<Vec<Job>, BuildError> {
        let passed = self.passed_by_stop(ours, &waiting).await?;
        if passed.is_empty() {
            return Ok(waiting);
        }
        let mut on = Vec::with_capacity(waiting.len());
        for job in waiting {
            match passed.get(job.kind.revision()).filter(|_| job.kind.is_deploy()) {
                Some(why) => drop(self.refuse(server, &job, why.to_string(), ended).await?),
                None => on.push(job),
            }
        }
        Ok(on)
    }

    /// The deploys among `waiting` that may not go live any more, each with why. A rebuild, a prebuild and a run are
    /// compared with nothing. Only a project that was ever stopped, and of which a deploy waits, costs a read:
    /// of those that wait, or of all it ever deployed while one is noted to start it.
    ///
    /// `ours` may have been read before `waiting` was, so only what no later read of the project can change counts: a
    /// deploy asked for before a stop that `ours` knows, or one that is older than the deploy noted to start the project,
    /// in the order the store keeps them. One that is not noted may have been since. As it ends that is asked again.
    pub async fn passed_by_stop(
        &self,
        ours: &[Project],
        waiting: &[Job],
    ) -> Result<BTreeMap<RevisionId, PassedByStop>, BuildError> {
        let mut passed = BTreeMap::new();
        for project in ours.iter().filter(|project| project.stops > 0) {
            let its = waiting.iter().filter(|job| job.kind.is_deploy() && job.kind.app().0 == &project.id);
            let wait: BTreeSet<&RevisionId> = its.map(|job| job.kind.revision()).collect();
            if wait.is_empty() {
                continue;
            }
            let starts_with = project.stopped.as_ref().and_then(|stop| stop.starts_with.as_ref());
            let made = match starts_with {
                // Newest first: which are older than it takes the order of all there are.
                Some(_) => self.deployments.revisions(&project.id).await,
                // None is older than one that is not there. This is how every project that was started again stays.
                None => {
                    let its = wait.iter().map(|id| (project.id.clone(), (*id).clone())).collect();
                    let named = self.deployments.named(&its).await;
                    named.map(|named| named.into_values().map(|(deploy, _)| deploy).collect())
                }
            };
            let made = made.map_err(DeployError::from)?;
            let older = made.iter().skip_while(|deploy| Some(&deploy.id) != starts_with).skip(1);
            let older: BTreeSet<&RevisionId> = older.map(|deploy| &deploy.id).collect();
            // One that ended or was removed is the claim's to close, with nobody told that it failed.
            let still = made.iter().filter(|deploy| {
                wait.contains(&deploy.id)
                    && deploy.status == RevisionStatus::Building
                    && deploy.removed.is_none()
            });
            for deploy in still {
                let for_good = match deploy.stops.cmp(&project.stops) {
                    Ordering::Less => true,
                    Ordering::Equal => older.contains(&deploy.id),
                    // Asked for since a stop that `ours` does not know yet.
                    Ordering::Greater => false,
                };
                if let Some(why) = project.lets_go_live(deploy).err().filter(|_| for_good) {
                    passed.insert(deploy.id.clone(), why);
                }
            }
        }
        Ok(passed)
    }
}

//! A change to a project's variables deploys again what each environment it touches runs (decision 0109): the
//! commits `weft_domain::redeploys` chooses, each deployed as a person's deploy is, so it builds with the values as
//! they are now and goes live as any deploy does.

use weft_domain::redeploys::{Kept, Production, Redeploy, Redeploys, redeploys};
use weft_domain::{EnvTarget, Project, Revision};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::free_gate::PlanGate;

/// What a change deployed again: each deploy with the revision made for it, and what it left on the old values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Redeployed {
    pub made: Vec<(Redeploy, Revision)>,
    pub kept: Vec<Kept>,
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
    /// What a change to the variables of `targets` would deploy again, deploying nothing.
    pub async fn would_redeploy(
        &self,
        project: &Project,
        targets: &[EnvTarget],
    ) -> Result<Redeploys, BuildError> {
        let list = self.deployments().list(&project.id).await?;
        let production = Production {
            serves: list.production.as_ref(),
            rolled_back: list.rolled_back,
            branch: &project.production_branch,
        };
        Ok(redeploys(&list.revisions, production, targets, self.clock.now()))
    }

    /// Deploys again what a change to the variables of `targets` touches.
    pub async fn redeploy(&self, project: &Project, targets: &[EnvTarget]) -> Result<Redeployed, BuildError> {
        let chosen = self.would_redeploy(project, targets).await?;
        let mut made = Vec::with_capacity(chosen.deploy.len());
        for redeploy in chosen.deploy {
            let (revision, _) = match &redeploy.promoted_from {
                None => self.deploy(project, &redeploy.branch, Some(redeploy.commit.clone())).await?,
                Some(preview) => {
                    self.room_for(project).await?;
                    let preview = self.deployments().find(&project.id, preview).await?;
                    self.queue(project, self.deployments().start_promoted(&preview).await?, false).await?
                }
            };
            made.push((redeploy, revision));
        }
        Ok(Redeployed { made, kept: chosen.kept })
    }
}

#[cfg(test)]
#[path = "redeploys_tests.rs"]
mod tests;

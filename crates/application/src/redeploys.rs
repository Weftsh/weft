//! A change to a project's variables deploys again what each environment it touches runs (decision 0109): the
//! commits `weft_domain::redeploys` chooses, each deployed as a person's deploy is, so it builds with the values as
//! they are now and goes live as any deploy does.

use weft_domain::redeploys::{Kept, Production, Redeploy, Redeploys, redeploys};
use weft_domain::{EnvTarget, Project, Revision};
use weft_ports::{
    Clock, DeletedBranches, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore,
};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;

/// What a change deployed again: each deploy with the revision made for it, and what it left on the old values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Redeployed {
    pub made: Vec<(Redeploy, Revision)>,
    pub kept: Vec<Kept>,
}

impl<
    Q: JobQueue,
    D: DeploymentStore + DeletedBranches,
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
        let deleted = self.deployments.waiting_removals(&project.id).await.map_err(DeployError::from)?;
        let deleted = deleted.into_keys().collect();
        Ok(redeploys(&list.revisions, production, targets, self.clock.now()).but_of(&deleted))
    }

    /// Deploys again what a change to the variables of `targets` touches.
    pub async fn redeploy(&self, project: &Project, targets: &[EnvTarget]) -> Result<Redeployed, BuildError> {
        let chosen = self.would_redeploy(project, targets).await?;
        let (mut made, mut kept) = (Vec::with_capacity(chosen.deploy.len()), chosen.kept);
        for redeploy in chosen.deploy {
            let (revision, _) = match &redeploy.promoted_from {
                None if redeploy.environment == EnvTarget::Preview => {
                    let again =
                        self.deploy_preview_again(project, &redeploy.branch, &redeploy.commit).await?;
                    let Some(revision) = again else {
                        // Its branch was deleted since they were chosen.
                        kept.push(redeploy.kept_as_its_branch_goes());
                        continue;
                    };
                    made.push((redeploy, revision));
                    continue;
                }
                None => self.deploy(project, &redeploy.branch, Some(redeploy.commit.clone())).await?,
                Some(preview) => {
                    self.room_for(project).await?;
                    let preview = self.deployments().find(&project.id, preview).await?;
                    let build = self.deployments().start_promoted(project, &preview).await?;
                    self.queue(project, build, false).await?
                }
            };
            made.push((redeploy, revision));
        }
        Ok(Redeployed { made, kept })
    }
}

#[cfg(test)]
#[path = "redeploys_tests.rs"]
mod tests;

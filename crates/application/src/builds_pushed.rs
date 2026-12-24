//! The deploys nobody asks for by hand: a push's, and a preview's as a variable changes. Each looks at the removal that
//! waits for a branch deleted on GitHub as it writes its deployment (decision 0258; `specs/tla/PreviewRemoval.tla`).

use weft_domain::{GitHubIds, Job, Project, Revision, RevisionStatus};
use weft_ports::{
    Clock, DeletedBranches, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore,
};

use crate::builds::{BuildError, Builds};
use crate::builds_kept::kept_message;
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;

impl<
    Q: JobQueue,
    D: DeploymentStore + DeletedBranches,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// A deploy of a pushed commit, unless the branch's newest deployment that was not removed is that commit already and
    /// did not fail: GitHub may deliver one push more than once, and a redelivery must not build it twice, nor deploy one
    /// the project's rules skipped. It calls off the removal that began to wait for the branch since the push arrived
    /// (`PushAdds` of `specs/tla/PreviewRemoval.tla`). `message` is the push's commit message when GitHub said one (decision 0199).
    pub async fn deploy_push(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
        said: GitHubIds,
        message: Option<&str>,
    ) -> Result<Option<(Revision, Job)>, BuildError> {
        let list = self.deployments().list(&project.id).await?;
        let is_its = |r: &&Revision| r.branch == branch && r.promoted_from.is_none() && r.removed.is_none();
        let newest = list.revisions.iter().find(is_its);
        if newest.is_some_and(|r| r.commit.as_deref() == Some(commit) && r.status != RevisionStatus::Failed) {
            return Ok(None);
        }
        let message =
            message.map(str::to_owned).or_else(|| kept_message(&list.revisions, branch, Some(commit)));
        let id = self.deployments().next_id()?;
        self.room_for(project).await?;
        let commit = Some(commit.to_owned());
        let revision = self.deployments().made(project, branch, commit, id, Some(said), message)?;
        self.deployments.add_pushed(revision.clone()).await.map_err(DeployError::from)?;
        Ok(Some(self.queue(project, revision, true).await?))
    }

    /// Deploys the preview of `branch` at `commit` again, as `deploy` does, unless its removal waits by the time this
    /// writes (`DeployAgain`): then nothing is made.
    pub(crate) async fn deploy_preview_again(
        &self,
        project: &Project,
        branch: &str,
        commit: &str,
    ) -> Result<Option<Revision>, BuildError> {
        let revisions = self.deployments().list(&project.id).await?.revisions;
        let github = GitHubIds::kept(&revisions, branch, Some(commit));
        let message = kept_message(&revisions, branch, Some(commit));
        let id = self.deployments().next_id()?;
        self.room_for(project).await?;
        let commit = Some(commit.to_owned());
        let revision = self.deployments().made(project, branch, commit, id, github, message)?;
        if !self.deployments.add_unless_waiting(revision.clone()).await.map_err(DeployError::from)? {
            return Ok(None);
        }
        Ok(Some(self.queue(project, revision, false).await?.0))
    }
}

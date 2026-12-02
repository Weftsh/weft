//! A revision built again on a server that lacks its build (decision 0036): a server whose data folder is new,
//! and in time a server an app moves to. The server says which routed revisions it has no build for; each is
//! built again there from the commit it was first built from, so it is the same code, and the deployment is
//! left as it is. Only a ready revision of an app placed on that server is rebuilt, and only that server may
//! take the job, so `specs/tla/Placement.tla`'s "built where placed" still holds.

use weft_domain::{
    EnvTarget, Job, JobId, JobKind, Lease, Project, Rebuild, RevisionId, RevisionStatus, ServerId,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, ServerStore};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;

/// The most rebuilds one server asks for at once.
pub const MOST_AT_ONCE: usize = 50;

impl<Q: JobQueue, D: DeploymentStore, S: ServerStore, I: Ids + ?Sized, C: Clock + ?Sized>
    Builds<'_, Q, D, S, I, C>
{
    /// A build of `revision` again, for `server` alone, which lacks it in the data folder `folder`. None when
    /// it is not a ready revision of an app placed on `server`, its commit is not known (a deploy from before
    /// commits were kept: deploy again), or `folder` is not a plain name. Asking again from the same folder
    /// yields the same job while it is queued or running, and in the round it gave up in; a rebuild that gave
    /// up is queued again in the next round (decision 0039).
    pub async fn rebuild(
        &self,
        project: &Project,
        revision: &RevisionId,
        server: &ServerId,
        folder: &str,
    ) -> Result<Option<Job>, BuildError> {
        if !plain(folder) {
            return Ok(None);
        }
        let found = self.deployments.revision(&project.id, revision).await.map_err(DeployError::from)?;
        let Some(found) = found.filter(|r| r.status == RevisionStatus::Ready) else { return Ok(None) };
        let Some(commit) = found.commit.clone() else { return Ok(None) };
        let environment = EnvTarget::for_branch(&found.branch, self.production_branch);
        let placed_here = self
            .servers
            .placements()
            .await?
            .iter()
            .any(|p| p.project == project.id && p.environment == environment && &p.server == server);
        if !placed_here {
            return Ok(None);
        }
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: found.id,
            repo: project.repo.clone(),
            branch: found.branch,
            commit: Some(commit),
            root: project.root.clone(),
            again: Some(Rebuild {
                server: server.clone(),
                folder: folder.to_owned(),
                round: Rebuild::round_at(self.clock.now()),
            }),
        };
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        Ok(Some(self.jobs.enqueue(Job { id, kind, lease, created_at: self.clock.now() }).await?))
    }
}

/// Whether a data folder's name can sit in a job's key: letters, digits, `_` and `-`, at most 64.
fn plain(folder: &str) -> bool {
    !folder.is_empty()
        && folder.len() <= 64
        && folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

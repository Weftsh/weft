//! A revision built again on a server that lacks its build (decision 0036): a server whose data folder is new,
//! or a server an app moves to (decision 0071), or one a production spreads to (decision 0178). The server says
//! which routed revisions it has no build for; each is built again there from the commit it was first built from,
//! so it is the same code, and the deployment is left as it is. Only a ready revision of an app placed on that
//! server, moving to it with room held there, or of a production whose spread runs there, is rebuilt, and only that
//! server may take the job, so `specs/tla/Placement.tla`'s "built where placed" still holds: the move places it
//! there once it switches, and a spread runs only what its home was built from.

use weft_domain::{
    EnvTarget, Job, JobId, JobKind, Lease, Project, Rebuild, RevisionId, RevisionStatus, ServerId,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, SpreadStore};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;

/// The most rebuilds one server asks for at once.
pub const MOST_AT_ONCE: usize = 50;

impl<
    Q: JobQueue,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
    G: PlanGate,
> Builds<'_, Q, D, S, I, C, G>
{
    /// A build of `revision` again, for `server` alone, which lacks it in the data folder `folder`. None when
    /// it is not a ready revision of an app placed on `server`, moving to it with room held there or, for production,
    /// spread to it, its commit is not known (a deploy from before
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
        let environment = found.environment;
        let placed_here = self
            .servers
            .placements()
            .await?
            .iter()
            .any(|p| p.project == project.id && p.environment == environment && &p.server == server);
        let arriving = || async {
            let moving = self.servers.moving().await?;
            Ok::<_, BuildError>(moving.iter().any(|m| {
                m.phase.holds_room()
                    && m.project == project.id
                    && m.environment == environment
                    && &m.to == server
            }))
        };
        // A production spread to `server` runs its web processes there (decision 0178): that server builds it too.
        let spread_here = || async {
            let spreads = self.servers.spreads_of(std::slice::from_ref(&project.id)).await?;
            Ok::<_, BuildError>(
                environment == EnvTarget::Production
                    && spreads.iter().any(|s| &s.server == server && s.phase.runs()),
            )
        };
        if !placed_here && !arriving().await? && !spread_here().await? {
            return Ok(None);
        }
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: found.id,
            repo: project.repo.clone(),
            branch: found.branch,
            environment,
            commit: Some(commit),
            root: project.root.clone(),
            pushed: false,
            again: Some(Rebuild {
                server: server.clone(),
                folder: folder.to_owned(),
                round: Rebuild::round_at(self.clock.now()),
            }),
            ahead: false,
        };
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        Ok(Some(
            crate::traced_jobs::Traced(self.jobs)
                .enqueue(Job { id, kind, lease, created_at: self.clock.now() })
                .await?,
        ))
    }
}

/// Whether a data folder's name can sit in a job's key: letters, digits, `_` and `-`, at most 64.
fn plain(folder: &str) -> bool {
    !folder.is_empty()
        && folder.len() <= 64
        && folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

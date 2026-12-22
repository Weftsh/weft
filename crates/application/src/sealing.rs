//! Which server may keep what in its team's bucket (decision 0227). The control plane seals an object, so that
//! another server runs it or builds from it, only for a server it has made that app's: one that serves the project's
//! production or its previews, whichever the object is of, or one that built it. Any other server of the team holds
//! the bucket's key too, a server taken or removed since among them, and is given no seal.

use weft_domain::kept::{KeptObject, Whose};
use weft_domain::{EnvTarget, JobId, JobKind, Project, ServerId};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, MoveStore, ServerStore, SpreadStore};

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
    /// Whether `server` may keep `object`, which is `project`'s: it serves the app the object is of, or `job` is its
    /// own build of it.
    pub async fn may_keep(
        &self,
        project: &Project,
        object: &KeptObject,
        server: &ServerId,
        job: Option<&JobId>,
    ) -> Result<bool, BuildError> {
        if object.project() != &project.id {
            return Ok(false);
        }
        let apps = match object.of() {
            Whose::Builds(environment) => vec![environment],
            Whose::Revision(revision) => {
                let found =
                    self.deployments.revision(&project.id, revision).await.map_err(DeployError::from)?;
                let Some(found) = found else { return Ok(false) };
                self.deployments().runs_as(&found).await?
            }
        };
        if let Some(job) = job
            && let Some(job) = self.jobs.get(job).await?
            && matches!(job.kind, JobKind::Build { .. })
            && job.kind.app().0 == &project.id
            && match object.of() {
                Whose::Revision(revision) => job.kind.revision() == revision,
                Whose::Builds(environment) => job.kind.app().1 == environment,
            }
            && job.is_by(server, self.clock.now())
        {
            return Ok(true);
        }
        self.serves(project, &apps, server).await
    }

    /// Whether `server` runs `project` as any of `apps`, its production or its previews, or is to: the app is placed
    /// there, moving there with room held (decision 0071), or, production alone, spread there (decision 0178).
    pub(crate) async fn serves(
        &self,
        project: &Project,
        apps: &[EnvTarget],
        server: &ServerId,
    ) -> Result<bool, BuildError> {
        let of = std::slice::from_ref(&project.id);
        // A production spread to `server` runs its web processes there: that server builds it too.
        let spread_here = apps.contains(&EnvTarget::Production)
            && self.servers.spreads_of(of).await?.iter().any(|s| &s.server == server && s.phase.runs());
        let placed = self.servers.placements_of(of).await?;
        if spread_here || placed.iter().any(|p| apps.contains(&p.environment) && &p.server == server) {
            return Ok(true);
        }
        let moving = self.servers.moving_in(&project.team).await?;
        Ok(moving.iter().any(|m| {
            m.phase.holds_room()
                && m.project == project.id
                && apps.contains(&m.environment)
                && &m.to == server
        }))
    }
}

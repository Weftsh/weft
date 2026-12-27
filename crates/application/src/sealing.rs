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
    /// Whether `server` may keep `object`, which is `project`'s: it serves an app the object is of, both where a promoted
    /// preview is production too, or `job` is its own build of it. Nothing is kept of a deployment that is gone (decision
    /// 0258; `ServerSends` in `specs/tla/PreviewRemoval.tla`).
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
                let alias = self.deployments.alias(&project.id).await.map_err(DeployError::from)?;
                // What it kept of one that is gone would be deleted again, or arrive after the last look for it.
                if found.gone(&alias) {
                    return Ok(false);
                }
                found.runs_as(alias.current()).collect()
            }
        };
        if let Some(job) = job
            && let Some(job) = self.jobs.get(job).await?
            && matches!(job.kind, JobKind::Build { .. })
            && apps.iter().any(|app| job.kind.app() == (&project.id, *app))
            && match object.of() {
                Whose::Revision(revision) => job.kind.revision() == revision,
                Whose::Builds(_) => true,
            }
            && job.is_by(server, self.clock.now())
        {
            return Ok(true);
        }
        for app in apps {
            if self.serves(project, app, server).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether `server` runs `project`'s production or its previews, or is to: the app is placed there, moving there
    /// with room held (decision 0071), or, production alone, spread there (decision 0178).
    pub(crate) async fn serves(
        &self,
        project: &Project,
        environment: EnvTarget,
        server: &ServerId,
    ) -> Result<bool, BuildError> {
        // Where it spreads and where it moves to are read before where it is placed: a failover or a move's switch makes
        // either its home in one step, and one that lands between the reads is then seen as the one or the other.
        // A production spread to `server` runs its web processes there: that server builds it too.
        if environment == EnvTarget::Production {
            let spreads = self.servers.spreads_of(std::slice::from_ref(&project.id)).await?;
            if spreads.iter().any(|s| &s.server == server && s.phase.runs()) {
                return Ok(true);
            }
        }
        let arriving = self.servers.moving_in(&project.team).await?.iter().any(|m| {
            m.phase.holds_room() && m.project == project.id && m.environment == environment && &m.to == server
        });
        if arriving {
            return Ok(true);
        }
        let placed = self.servers.placements_of(std::slice::from_ref(&project.id)).await?;
        Ok(placed
            .iter()
            .any(|p| p.project == project.id && p.environment == environment && &p.server == server))
    }
}

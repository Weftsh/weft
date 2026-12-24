//! A revision built again on a server that lacks its build (decision 0036): a server whose data folder is new, or a
//! server an app moves to (decision 0071), or one a production spreads to (decision 0178). The server says which
//! routed revisions it has no build for; each is built again there from the commit it was first built from, so it is
//! the same code, and the deployment is left as it is. One deployed from a folder has no commit: its build is taken
//! from the team's bucket or not at all (decision 0096, `specs/tla/Rebuild.tla`). Only a ready revision of an app
//! placed on that server, moving to it with room held there, or of a production whose spread runs there, is rebuilt,
//! and only that server may take the job, so `specs/tla/Placement.tla`'s "built where placed" still holds: the move
//! places it there once it switches, and a spread runs only what its home was built from. A revision production serves
//! is production's app whatever it was made as, so a promoted preview is built again wherever production runs
//! (`specs/tla/Promotion.tla`), with the variables it was made with (decision 0065).

use weft_domain::{
    EnvTarget, Job, JobId, JobKind, Lease, Move, Placement, Project, Rebuild, Revision, RevisionId,
    RevisionStatus, ServerId, ServerRecord,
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
    /// spread to it, it is gone (decision 0258), `folder` is not a plain name, or its commit is not known (a deploy from
    /// a folder, or from before commits were kept) and `takes_kept` is false: only a server whose team has a bucket to
    /// take the build from, and whose agent takes it from there alone, may be asked for one. Asking again from the same
    /// folder yields the same job while it is queued or running, and in the round it gave up in; a rebuild that gave
    /// up is queued again in the next round (decision 0039). `ours` are its team's projects: an agent asks every few
    /// seconds, so nothing here reads another team's rows (decision 0162).
    pub async fn rebuild(
        &self,
        ours: &[Project],
        project: &Project,
        revision: &RevisionId,
        server: &ServerId,
        folder: &str,
        takes_kept: bool,
    ) -> Result<Option<Job>, BuildError> {
        if !plain(folder) {
            return Ok(None);
        }
        let alias = self.deployments.alias(&project.id).await.map_err(DeployError::from)?;
        let found = self.deployments.revision(&project.id, revision).await.map_err(DeployError::from)?;
        let kept = found.filter(|r| r.status == RevisionStatus::Ready && !r.gone(&alias));
        let Some(found) = kept else { return Ok(None) };
        let apps: Vec<_> = found.runs_as(alias.current()).collect();
        if !self.runs_there(ours, project, &found, &apps, server).await? {
            return Ok(None);
        }
        if found.commit.is_none() && !takes_kept {
            return Ok(None);
        }
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let kind = JobKind::Build {
            project: project.id.clone(),
            revision: found.id,
            repo: project.repo.clone(),
            branch: found.branch,
            environment: found.environment,
            commit: found.commit,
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

    /// Whether one of `apps`, those `revision` of `project` runs as, is placed on `server`, moving to it with room held
    /// there, or, production's, spread to it. Production placed nowhere (one promoted before promotes placed it) is
    /// placed first: until it is, every server's table routes it.
    async fn runs_there(
        &self,
        ours: &[Project],
        project: &Project,
        revision: &Revision,
        apps: &[EnvTarget],
        server: &ServerId,
    ) -> Result<bool, BuildError> {
        let of = std::slice::from_ref(&project.id);
        let production = EnvTarget::Production;
        // A production spread to `server` runs its web processes there (decision 0178): that server builds it too.
        let spread_here =
            self.servers.spreads_of(of).await?.iter().any(|s| &s.server == server && s.phase.runs());
        let mut placed = self.servers.placements_of(of).await?;
        if apps.contains(&production) && !placed.iter().any(|p| p.environment == production) {
            self.place_production(ours, project, revision).await?;
            placed = self.servers.placements_of(of).await?;
        }
        let placed_here = placed.iter().any(|p| apps.contains(&p.environment) && &p.server == server);
        if placed_here || (spread_here && apps.contains(&production)) {
            return Ok(true);
        }
        let moving = self.servers.moving_in(&project.team).await?;
        let here = |m: &&Move| {
            m.phase.holds_room()
                && m.project == project.id
                && apps.contains(&m.environment)
                && &m.to == server
        };
        for m in moving.iter().filter(here) {
            // ast-grep-ignore: app-by-what-a-deploy-was-made-as -- where its previews are, beside every app it runs as above.
            let made_as = revision.environment;
            let previews = |p: &&Placement| p.environment == made_as;
            let shares_what_it_leaves =
                m.environment != made_as && placed.iter().filter(previews).any(|p| p.server == m.from);
            if !shares_what_it_leaves || self.can_be_parted(m).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the server `leaves` starts from lets production go while the previews of the same revision stay on it. On
    /// one of an earlier release the move waits for the build it is not given, and is called off with production
    /// answering where it is.
    async fn can_be_parted(&self, leaves: &Move) -> Result<bool, BuildError> {
        let servers = self.servers.list(&leaves.team).await?;
        Ok(servers.iter().find(|s| s.id == leaves.from).is_some_and(ServerRecord::parts_a_promoted_preview))
    }
}

/// Whether a data folder's name can sit in a job's key: letters, digits, `_` and `-`, at most 64.
fn plain(folder: &str) -> bool {
    !folder.is_empty()
        && folder.len() <= 64
        && folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

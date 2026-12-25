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

use std::collections::BTreeSet;

use weft_domain::{
    EnvTarget, Job, JobId, JobKind, Lease, Move, Placement, Project, ProjectId, Rebuild, Revision,
    RevisionId, RevisionStatus, ServerId, ServerRecord, Spread, TeamId,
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
    /// A build of `revision` again, for `server` alone, which lacks it in the data folder `folder`: `rebuild_named` for
    /// one. None where that queues nothing.
    pub async fn rebuild(
        &self,
        ours: &[Project],
        project: &Project,
        revision: &RevisionId,
        server: &ServerId,
        folder: &str,
        takes_kept: bool,
    ) -> Result<Option<Job>, BuildError> {
        let named = [(project.id.clone(), revision.clone())];
        Ok(self.rebuild_named(ours, &named, server, folder, takes_kept).await?.pop())
    }

    /// A build of each revision `named`, with its project, again, for `server` alone, which lacks them in the data
    /// folder `folder`: in the order named. Left out, each alone, is what is not a ready revision of an app placed on
    /// `server`, moving to it with room held there or, for production, spread to it, or is of no project of `ours`; what
    /// is gone (decision 0258); and one whose commit is not known (a deploy from a folder, or from before commits were
    /// kept) while `takes_kept` is false: only a server whose team has a bucket to take the build from, and whose agent
    /// takes it from there alone, may be asked for one. A `folder` that is not a plain name has none. Asking again from
    /// the same folder yields the same job while it is queued or running, and in the round it gave up in; a rebuild
    /// that gave up is queued again in the next round (decision 0039). `ours` are its team's projects: an agent asks
    /// every few seconds, so nothing here reads another team's rows (decision 0162), and what decides, and what is
    /// queued already, is read once for all of them. Only a production placed nowhere, and a build not queued yet, cost
    /// statements of their own.
    pub async fn rebuild_named(
        &self,
        ours: &[Project],
        named: &[(ProjectId, RevisionId)],
        server: &ServerId,
        folder: &str,
        takes_kept: bool,
    ) -> Result<Vec<Job>, BuildError> {
        let of = |id: &ProjectId| ours.iter().find(|project| &project.id == id);
        let asked: BTreeSet<_> = named.iter().filter(|(project, _)| of(project).is_some()).cloned().collect();
        if asked.is_empty() || !plain(folder) {
            return Ok(Vec::new());
        }
        let mut found = self.deployments.named(&asked).await.map_err(DeployError::from)?;
        let kept = named.iter().filter_map(|name| {
            let (revision, alias) = found.remove(name)?;
            let builds = revision.status == RevisionStatus::Ready && !revision.gone(&alias);
            let apps: Vec<_> = revision.runs_as(alias.current()).collect();
            builds.then_some((of(&name.0)?, revision, apps))
        });
        let kept: Vec<(&Project, Revision, Vec<EnvTarget>)> = kept.collect();
        let Some((first, ..)) = kept.first() else { return Ok(Vec::new()) };
        let ids: BTreeSet<_> = kept.iter().map(|(project, ..)| project.id.clone()).collect();
        let mut whereabouts = self.whereabouts(&first.team, &Vec::from_iter(ids)).await?;
        let mut lacking = Vec::new();
        for (project, revision, apps) in kept {
            let here = self.runs_there(ours, project, &revision, &apps, server, &mut whereabouts).await?;
            if here && (revision.commit.is_some() || takes_kept) {
                lacking.push(self.again(project, revision, server, folder));
            }
        }
        self.queue_those_new(lacking).await
    }

    /// The job that stands for each of `work`, in its order: the one there already, all of them found in one read, or a
    /// new one. The read only spares `enqueue` what it would answer with a job that is there: it alone keeps two claims
    /// at once from queueing a build twice (`specs/tla/Rebuild.tla`). A job that ends once it is read is the next
    /// claim's to ask for again.
    async fn queue_those_new(&self, work: Vec<JobKind>) -> Result<Vec<Job>, BuildError> {
        if work.is_empty() {
            return Ok(Vec::new());
        }
        let mut standing = self.jobs.there_already(&work.iter().collect::<Vec<_>>()).await?;
        let mut jobs = Vec::with_capacity(work.len());
        for kind in work {
            jobs.push(match standing.remove(&kind.idempotency_key()) {
                Some(there) => there,
                None => self.queue_new(kind).await?,
            });
        }
        Ok(jobs)
    }

    async fn queue_new(&self, kind: JobKind) -> Result<Job, BuildError> {
        let id =
            JobId::parse(&self.ids.next("job")).map_err(|e| JobQueueError::Unavailable(e.to_string()))?;
        let lease = Lease::new(self.policy.max_attempts, self.policy.max_renewals);
        Ok(crate::traced_jobs::Traced(self.jobs)
            .enqueue(Job { id, kind, lease, created_at: self.clock.now() })
            .await?)
    }

    /// The build of `found` again, for `server` alone, in this round.
    fn again(&self, project: &Project, found: Revision, server: &ServerId, folder: &str) -> JobKind {
        JobKind::Build {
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
        }
    }

    /// Where the apps of `projects`, all `team`'s, are. The moves are read after the placements: an app that switched
    /// in between is in neither, and its server says again what it lacks.
    async fn whereabouts(&self, team: &TeamId, projects: &[ProjectId]) -> Result<Whereabouts, BuildError> {
        let spreads = self.servers.spreads_of(projects).await?;
        let placed = self.servers.placements_of(projects).await?;
        let moving = self.servers.moving_in(team).await?;
        Ok(Whereabouts { spreads, placed, moving, servers: None })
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
        whereabouts: &mut Whereabouts,
    ) -> Result<bool, BuildError> {
        let Whereabouts { spreads, placed, moving, servers } = whereabouts;
        let production = EnvTarget::Production;
        // A production spread to `server` runs its web processes there (decision 0178): that server builds it too.
        let spread_here =
            spreads.iter().any(|s| s.project == project.id && &s.server == server && s.phase.runs());
        let its_production = |p: &Placement| p.project == project.id && p.environment == production;
        if apps.contains(&production) && !placed.iter().any(its_production) {
            self.place_production(ours, project, revision).await?;
            placed.retain(|p| p.project != project.id);
            placed.extend(self.servers.placements_of(std::slice::from_ref(&project.id)).await?);
        }
        let its: Vec<&Placement> = placed.iter().filter(|p| p.project == project.id).collect();
        let placed_here = its.iter().any(|p| apps.contains(&p.environment) && &p.server == server);
        if placed_here || (spread_here && apps.contains(&production)) {
            return Ok(true);
        }
        let here = |m: &&Move| {
            m.phase.holds_room()
                && m.project == project.id
                && apps.contains(&m.environment)
                && &m.to == server
        };
        for m in moving.iter().filter(here) {
            // ast-grep-ignore: app-by-what-a-deploy-was-made-as -- where its previews are, beside every app it runs as above.
            let made_as = revision.environment;
            let shares_what_it_leaves = m.environment != made_as
                && its.iter().any(|p| p.environment == made_as && p.server == m.from);
            if !shares_what_it_leaves || self.can_be_parted(m, servers).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the server `leaves` starts from lets production go while the previews of the same revision stay on it. On
    /// one of an earlier release the move waits for the build it is not given, and is called off with production
    /// answering where it is. `servers` are the team's, once a move has asked for them.
    async fn can_be_parted(
        &self,
        leaves: &Move,
        servers: &mut Option<Vec<ServerRecord>>,
    ) -> Result<bool, BuildError> {
        let servers = match servers {
            Some(read) => read,
            None => servers.insert(self.servers.list(&leaves.team).await?),
        };
        Ok(servers.iter().find(|s| s.id == leaves.from).is_some_and(ServerRecord::parts_a_promoted_preview))
    }
}

/// Where a team's apps are, read once for all the builds a server names together.
struct Whereabouts {
    spreads: Vec<Spread>,
    placed: Vec<Placement>,
    moving: Vec<Move>,
    /// Read only once a move asks for them.
    servers: Option<Vec<ServerRecord>>,
}

/// Whether a data folder's name can sit in a job's key: letters, digits, `_` and `-`, at most 64.
fn plain(folder: &str) -> bool {
    !folder.is_empty()
        && folder.len() <= 64
        && folder.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
#[path = "rebuilds_tests.rs"]
mod tests;

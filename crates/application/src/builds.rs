//! Builds on customers' servers: a deploy becomes a revision and a build job; agents claim, renew and report
//! on jobs under leases (`specs/tla/JobLease.tla`); a report moves the revision to ready, failed or skipped. A server
//! is handed only builds of apps placed on it (`placing`, `specs/tla/Placement.tla`), since an app runs where
//! it is built.

use std::collections::BTreeSet;

use weft_domain::{
    BuildEnd, EnvTarget, GitHubIds, Job, JobId, JobState, LeaseError, Move, NoPlacement, Placement, Project,
    ProjectId, Revision, RevisionId, RevisionStatus, ServerId, TeamId, built_on, routed_as,
};
use weft_ports::{
    Clock, DeploymentStore, Ids, JobQueue, JobQueueError, MoveStore, ServerStore, ServerStoreError,
    SpreadStore,
};

use crate::builds_kept::kept_message;
use crate::deployments::{DeployError, Deployments, check};
use crate::free_gate::PlanGate;
use crate::offers::Offer;
use crate::placing::{Placed, Placing, app_of};

pub use crate::build_policy::{BuildPolicy, Claim};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("{0}")]
    Queue(#[from] JobQueueError),
    #[error("{0}")]
    Deploy(#[from] DeployError),
    #[error("{0}")]
    Servers(#[from] ServerStoreError),
    /// As many of the team's deploys wait to go live as may: nothing was changed, and the server reports again.
    #[error("too many of this team's deploys end at once: report it again in a moment")]
    Busy,
}

/// What a deploy would do (`--dry-run`): nothing queued, nothing placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployPlan {
    pub environment: EnvTarget,
    /// What production serves now, which a ready build of the production branch replaces.
    pub replaces: Option<RevisionId>,
    /// The server that would build and serve it, or why it would wait for one.
    pub server: Result<ServerId, NoPlacement>,
}

#[derive(Debug)]
pub struct Builds<'a, Q, D, S, I: ?Sized, C: ?Sized, G> {
    pub jobs: &'a Q,
    pub deployments: &'a D,
    pub servers: &'a S,
    pub ids: &'a I,
    pub clock: &'a C,
    pub policy: BuildPolicy,
    /// What a team with no plan is held to once a deploy is queued (decision 0087).
    pub gate: G,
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
    pub(crate) fn deployments(&self) -> Deployments<'_, D, I, C> {
        Deployments { store: self.deployments, ids: self.ids, clock: self.clock }
    }

    /// A deploy someone asked for (decision 0068): keeps GitHub's word of its commit (0142) and that commit's
    /// message when an earlier revision of it has one (0199).
    pub async fn deploy(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let revisions = self.deployments().list(&project.id).await?.revisions;
        let github = GitHubIds::kept(&revisions, branch, commit.as_deref());
        let message = kept_message(&revisions, branch, commit.as_deref());
        self.start(project, branch, commit, false, github, message).await
    }

    /// A deploy, `pushed` when a push started it (may skip), with GitHub's word and the commit message (0199).
    async fn start(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<String>,
        pushed: bool,
        github: Option<GitHubIds>,
        commit_message: Option<String>,
    ) -> Result<(Revision, Job), BuildError> {
        let id = self.deployments().next_id()?;
        self.room_for(project).await?;
        self.start_as(project, branch, commit, pushed, id, github, commit_message).await
    }

    /// What `deploy` would do, refused for whatever `deploy` would be refused for. `ours` are its team's projects, whose
    /// jobs say which servers are at work; with none, only whether a server takes it is asked, not which.
    pub async fn plan(
        &self,
        project: &Project,
        branch: &str,
        commit: Option<&str>,
        ours: &[ProjectId],
    ) -> Result<DeployPlan, BuildError> {
        check(branch, commit).map_err(DeployError::from)?;
        let environment = project.environment_for(branch);
        let replaces = match environment {
            EnvTarget::Production => self.deployments().list(&project.id).await?.production,
            EnvTarget::Preview => None,
        };
        let placing = Placing { servers: self.servers, clock: self.clock };
        let at_work = self.at_work(ours).await?;
        let server = placing.server_for(&project.team, &project.id, environment, &at_work).await?;
        Ok(DeployPlan { environment, replaces, server })
    }

    /// A deploy of a pushed commit, unless the branch's newest deployment that was not removed is that commit already and
    /// did not fail: GitHub may deliver one push more than once, and a redelivery must not build it twice, nor deploy one
    /// the project's rules skipped. `message` is the push's commit message when GitHub said one (decision 0199).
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
        Ok(Some(self.start(project, branch, Some(commit.to_owned()), true, Some(said), message).await?))
    }

    /// The next job for `server`, one of `team`'s, among those of `projects`, for a team with no bucket of its own.
    pub async fn claim(
        &self,
        server: &ServerId,
        team: &TeamId,
        projects: &[ProjectId],
    ) -> Result<Option<Job>, BuildError> {
        Ok(self.claim_for(server, team, false, projects, true).await?.job)
    }

    /// The next job for `server`, if there is one: the oldest build of an app placed on it, or of one new app it is the
    /// first server for (decision 0247), among the jobs of `projects`, its team's (decision 0041): another team's builds
    /// are never read, placed on it or handed to it, and an agent from before `runs` is never handed one
    /// (decision 0083). With `bucket`, the team's own, a server without `build` hands its builds over to an online
    /// build server (decision 0094): its deploy's job waits while a prebuild is queued or running, and a build
    /// server is handed the prebuild while the deploy's job waits. With nothing else for it, `server` builds ahead for one
    /// that is at work (`help`). A deploy the team's plan holds back ends here, and so does the build of a preview that
    /// was removed.
    pub async fn claim_for(
        &self,
        server: &ServerId,
        team: &TeamId,
        bucket: bool,
        projects: &[ProjectId],
        runs: bool,
    ) -> Result<Claim, BuildError> {
        let mut ended = self.expire().await?;
        let now = self.clock.now();
        let mut waiting = self.jobs.waiting(projects, now).await?;
        waiting.retain(|job| runs || !job.kind.is_run());
        let waiting = self.without_removed(server, waiting, &mut ended).await?;
        let waiting = self.let_on(server, waiting, &mut ended).await?;
        if waiting.is_empty() {
            return Ok(Claim { ended, ..Claim::default() });
        }
        let placing = Placing { servers: self.servers, clock: self.clock };
        // A rebuild is for the one server that asked for it, and a prebuild for any build server: neither places.
        let deploys: Vec<&Job> = waiting.iter().filter(|job| job.kind.is_deploy()).collect();
        let mut placed = Placed::default();
        // Where every team's apps are is read for a deploy alone: another job may wait long for a server that is away.
        if !deploys.is_empty() {
            placed = placing.placed(server, &deploys).await?;
            self.hand_to_move_target(server, &deploys, &mut placed.here).await?;
        }
        let leased = if deploys.is_empty() { Vec::new() } else { self.jobs.leased(projects, now).await? };
        let records = self.servers.list(team).await?;
        let here: Vec<&Job> =
            deploys.iter().copied().filter(|job| placed.here.contains(&app_of(job))).collect();
        let ahead = self.ahead(server, &records, bucket, &waiting, &here).await?;
        let closed = BTreeSet::new();
        let mut offer =
            Offer { server, runs, waiting: &waiting, leased: &leased, placed, ahead, new: None, closed };
        let mut given = None;
        // A job closed with no work as it is claimed makes way for the next: at most every job that waited.
        for _ in 0..=waiting.len() {
            self.place_new_app(&mut offer, team, projects, &records, bucket).await?;
            let Some(claimed) = crate::traced_jobs::Traced(self.jobs)
                .claim(server, projects, now, self.policy.lease, &|job| offer.allows(job))
                .await?
            else {
                break;
            };
            offer.closed.insert(claimed.id.clone());
            given = self.settle(server, claimed, &offer.ahead, &mut ended).await?;
            if given.is_some() {
                break;
            }
        }
        if given.is_none() {
            given = self.help(&offer, projects, &records, bucket).await?;
        }
        let queued_ahead = offer.ahead.queued;
        let Some(job) = given else { return Ok(Claim { queued_ahead, ended, ..Claim::default() }) };
        let built_ahead = offer.ahead.built.contains(&job.id);
        let helped = self.has_a_helper(server, &records, bucket);
        let (new_app_waits, deploy_waits) = self.left_for_others(server, projects, &job, helped).await;
        Ok(Claim { job: Some(job), queued_ahead, new_app_waits, deploy_waits, built_ahead, ended })
    }

    pub async fn renew(&self, job: &JobId, server: &ServerId) -> Result<(), BuildError> {
        let now = self.clock.now();
        match self.jobs.renew(job, server, now, self.policy.lease).await {
            Ok(()) => Ok(()),
            Err(JobQueueError::Lease(LeaseError::TimeLimit)) => {
                // Still calling: fail as a time limit, not as "the server stopped responding".
                match crate::traced_jobs::Traced(self.jobs)
                    .finish(job, server, now, Err(weft_domain::RAN_TOO_LONG.to_owned()))
                    .await
                {
                    Ok(finished) => {
                        self.apply(&finished, None, Vec::new(), None, None).await?;
                    }
                    Err(JobQueueError::Lease(LeaseError::Finished | LeaseError::NotHolder)) => {}
                    Err(error) => return Err(error.into()),
                }
                Err(JobQueueError::Lease(LeaseError::TimeLimit).into())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// An app with nothing routed yet that is moving builds on the server it moves to, not the one it leaves, so a
    /// target that stages nothing still gets its first build and the move can go on. An app already routed keeps
    /// building where it is placed until the switch.
    async fn hand_to_move_target(
        &self,
        server: &ServerId,
        deploys: &[&Job],
        mine: &mut BTreeSet<(ProjectId, EnvTarget)>,
    ) -> Result<(), BuildError> {
        let moving = self.servers.moving().await?;
        let holding: Vec<_> = moving.iter().filter(|m| m.phase.holds_room()).collect();
        if holding.is_empty() {
            return Ok(());
        }
        let mut apps: Vec<(ProjectId, EnvTarget)> = Vec::new();
        for app in deploys.iter().map(|job| app_of(job)) {
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
        for app in apps {
            let relevant = |m: &&&Move| m.project == app.0 && m.environment == app.1;
            if !holding.iter().find(relevant).is_some_and(|m| &m.from == server || &m.to == server) {
                continue;
            }
            // Read again for each app: one switched meanwhile is where its placement says, and no move's to hand over.
            let placements = self.servers.placements().await?;
            match self.server_of(&app, &placements, &moving).await? {
                Some(on) if on == *server => mine.insert(app),
                _ => mine.remove(&app),
            };
        }
        Ok(())
    }

    /// The server `app`'s deploys are for, by `placements` and `moving`: where it is placed, or, while nothing of it is
    /// routed, where a booked move takes it. `None` while it is placed nowhere.
    pub(crate) async fn server_of(
        &self,
        app: &(ProjectId, EnvTarget),
        placements: &[Placement],
        moving: &[Move],
    ) -> Result<Option<ServerId>, BuildError> {
        let Some(placed) = placements.iter().find(|p| p.project == app.0 && p.environment == app.1) else {
            return Ok(None);
        };
        let leaving = moving.iter().find(|m| m.phase.holds_room() && m.of(placed) && m.from == placed.server);
        Ok(Some(match leaving {
            Some(leaving) if self.nothing_routed(&app.0, app.1).await? => leaving.to.clone(),
            _ => placed.server.clone(),
        }))
    }

    /// Whether nothing of `project`'s `environment` is routed: no server's routing table names it, and a move of it is
    /// seen by neither server.
    async fn nothing_routed(&self, project: &ProjectId, environment: EnvTarget) -> Result<bool, BuildError> {
        let list = self.deployments().list(project).await?;
        Ok(routed_as(environment, list.production.as_ref(), &list.revisions).is_empty())
    }

    /// Ends the job a server reported on and what it was a job of, in its team's turn where it needs one (`report`).
    /// A skipped build's job succeeded: it did what it was asked (decision 0068). A prebuild that failed says which
    /// build server it failed on (decision 0094).
    pub(crate) async fn take_report(
        &self,
        id: &JobId,
        server: &ServerId,
        end: BuildEnd,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let outcome = match &end {
            BuildEnd::Failed(reason) => {
                let ahead = self.jobs.get(id).await?.is_some_and(|job| job.kind.is_ahead());
                Err(if ahead { built_on(server, reason) } else { reason.clone() })
            }
            BuildEnd::Ready | BuildEnd::Skipped(_) => Ok(()),
        };
        let job =
            match crate::traced_jobs::Traced(self.jobs).finish(id, server, self.clock.now(), outcome).await {
                Ok(job) => job,
                Err(JobQueueError::Lease(LeaseError::Finished)) => {
                    let job =
                        self.jobs.get(id).await?.ok_or_else(|| JobQueueError::UnknownJob(id.clone()))?;
                    if end.succeeded() != (job.lease.state == JobState::Succeeded) {
                        return Err(JobQueueError::Lease(LeaseError::Finished).into());
                    }
                    if job.kind.is_deploy() && self.jobs.is_told(id).await? {
                        let stands = self.deployments().find(job.kind.app().0, job.kind.revision()).await?;
                        // Still building, it was ended by the release before this one, which marks no job.
                        if stands.status != RevisionStatus::Building {
                            return Ok(stands);
                        }
                    }
                    job
                }
                Err(error) => return Err(error.into()),
            };
        let skipped = match end {
            BuildEnd::Skipped(reason) => Some(reason),
            BuildEnd::Ready | BuildEnd::Failed(_) => None,
        };
        self.apply(&job, skipped, warnings, built, commit_message).await
    }

    /// Ends a job's revision as its job ended: ready, or `skipped` when its server said the project's rules
    /// skipped it, if it succeeded; failed if not.
    pub(crate) async fn apply(
        &self,
        job: &Job,
        skipped: Option<String>,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        if job.kind.is_ahead() {
            return self.apply_ahead(job, skipped, warnings, built, self.clock.now()).await;
        }
        let (project, revision) = (job.kind.app().0, job.kind.revision());
        if !job.kind.is_deploy() {
            // Built again on a server that lacked it, or a command run against it: the deployment is as it was.
            return Ok(self.deployments().find(project, revision).await?);
        }
        let end = match &job.lease.state {
            JobState::Succeeded => skipped.map_or(BuildEnd::Ready, BuildEnd::Skipped),
            JobState::Failed { reason } => BuildEnd::Failed(reason.clone()),
            other => BuildEnd::Failed(format!("the build ended in an unexpected state: {other:?}")),
        };
        self.end_as(job, end, warnings, built, commit_message).await
    }
}

#[path = "builds_end.rs"]
mod end;
#[cfg(test)]
#[path = "builds_tests.rs"]
mod tests;
#[path = "builds_unbuilt.rs"]
mod unbuilt;

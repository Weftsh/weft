//! The free allowance, judged again after a deploy is accepted (decision 0087, `specs/tla/FreeGate.tla`). A team with no
//! card has one app live at a time, and may have any number of deploys accepted before one is. So each is judged again as
//! a server asks for work, before it is placed or built, and as it ends ready: there the team's deploys take turns, each
//! judged and put live before the next is judged, so of two that end together one goes live. A turn is had before
//! anything of the report is written: a server told that too many wait still holds its job, and reports it again.
//! `Builds` holds its gate, so no deploy is handed out or goes live around one.

use weft_domain::billing::may_go_on;
use weft_domain::{
    Activity, BranchApp, BuildEnd, Job, JobId, JobKind, NeedsPlan, Revision, RevisionStatus, ServerId, TeamId,
};
use weft_ports::{
    ActivityStore, BillingProvider, BillingStore, Clock, CloudStore, DeploymentStore, Ids, JobQueue,
    MoveStore, ProjectStore, ServerStore, SpreadStore,
};

use crate::billing::{Billing, PlanError, unavailable};
use crate::builds::{BuildError, Builds, Claim, ClaimFailed};
use crate::deployments::DeployError;

/// Whether deploys accepted already go on.
///
/// - `held` is why a deploy of `app` may not go on, if it may not: asked before its build starts, and in its turn before
///   it goes live.
/// - `turn` waits for the turn of `app`'s team to put a deploy live, which is held until `over`.
///   None where the plan holds its deploys to nothing, and `Busy` when as many wait for it as may.
/// - `told` says in the team's activity log that a deploy of `app` was held back, for whoever waits for it.
pub trait PlanGate: Send + Sync {
    type Turn: Send;

    fn held(&self, app: &BranchApp) -> impl Future<Output = Result<Option<NeedsPlan>, PlanError>> + Send;

    fn turn(&self, app: &BranchApp) -> impl Future<Output = Result<Option<Self::Turn>, PlanError>> + Send;

    fn over(&self, turn: Self::Turn) -> impl Future<Output = ()> + Send;

    fn told(&self, app: &BranchApp, why: NeedsPlan) -> impl Future<Output = Result<(), PlanError>> + Send;
}

/// The gate of a control plane that does not bill: everything goes on.
#[derive(Debug, Clone, Copy)]
pub struct Unbilled;

impl PlanGate for Unbilled {
    type Turn = ();

    async fn held(&self, _: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        Ok(None)
    }

    async fn turn(&self, _: &BranchApp) -> Result<Option<()>, PlanError> {
        Ok(None)
    }

    async fn over(&self, (): ()) {}

    async fn told(&self, _: &BranchApp, _: NeedsPlan) -> Result<(), PlanError> {
        Ok(())
    }
}

/// The gate of a control plane that bills when its operator set it up to.
impl<G: PlanGate> PlanGate for Option<G> {
    type Turn = G::Turn;

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        match self {
            Some(gate) => gate.held(app).await,
            None => Unbilled.held(app).await,
        }
    }

    async fn turn(&self, app: &BranchApp) -> Result<Option<G::Turn>, PlanError> {
        match self {
            Some(gate) => gate.turn(app).await,
            None => Ok(None),
        }
    }

    async fn over(&self, turn: G::Turn) {
        if let Some(gate) = self {
            gate.over(turn).await;
        }
    }

    async fn told(&self, app: &BranchApp, why: NeedsPlan) -> Result<(), PlanError> {
        match self {
            Some(gate) => gate.told(app, why).await,
            None => Unbilled.told(app, why).await,
        }
    }
}

impl<B, P, S, Cl, Pr, D, A, C> Billing<'_, B, P, S, Cl, Pr, D, A, C>
where
    B: BillingStore,
    P: BillingProvider,
    S: ServerStore,
    Cl: CloudStore,
    Pr: ProjectStore,
    D: DeploymentStore,
    A: ActivityStore,
    C: Clock + ?Sized,
{
    /// Whose `app` is; none once its project is deleted, whose deploys nothing more comes of.
    async fn team_of(&self, app: &BranchApp) -> Result<Option<TeamId>, PlanError> {
        Ok(self.projects.by_id(&app.project).await.map_err(unavailable)?.map(|project| project.team))
    }
}

impl<B, P, S, Cl, Pr, D, A, C> PlanGate for Billing<'_, B, P, S, Cl, Pr, D, A, C>
where
    B: BillingStore,
    P: BillingProvider,
    S: ServerStore,
    Cl: CloudStore,
    Pr: ProjectStore,
    D: DeploymentStore,
    A: ActivityStore,
    C: Clock + ?Sized,
{
    type Turn = B::BillingLock;

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        let Some(team) = self.team_of(app).await? else { return Ok(None) };
        let standing = self.billing(&team).await?.standing;
        if standing.is_on() {
            return Ok(None);
        }
        Ok(may_go_on(standing, &self.live_apps(&team).await?, app).err())
    }

    /// The team's billing lock is its turn: a plan paid for is written under the same one, so it is on before the deploy
    /// is judged or after.
    async fn turn(&self, app: &BranchApp) -> Result<Option<B::BillingLock>, PlanError> {
        let Some(team) = self.team_of(app).await? else { return Ok(None) };
        if self.billing(&team).await?.standing.is_on() {
            return Ok(None);
        }
        Ok(Some(self.store.lock_billing(&team).await?))
    }

    async fn over(&self, turn: B::BillingLock) {
        self.store.unlock_billing(turn).await;
    }

    async fn told(&self, app: &BranchApp, why: NeedsPlan) -> Result<(), PlanError> {
        let Some(project) = self.projects.by_id(&app.project).await.map_err(unavailable)? else {
            return Ok(());
        };
        let entry = Activity {
            team: project.team,
            at: self.now(),
            by: "weft".to_owned(),
            what: format!("held back a deploy of {} of {}", app.branch, project.name),
            why: why.to_string(),
            done: false,
        };
        self.activity.record(entry).await.map_err(unavailable)
    }
}

/// The app a deploy's own build is of: none for a rebuild, a prebuild or a run, which the plan never holds.
fn deploy_of(job: &Job) -> Option<BranchApp> {
    match &job.kind {
        JobKind::Build { project, branch, .. } if job.kind.is_deploy() => {
            Some(BranchApp { project: project.clone(), branch: branch.clone() })
        }
        _ => None,
    }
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
    /// The next job for `server`, if there is one: the oldest build of an app placed on it, placing waiting apps it
    /// is the best server for on the way, among the jobs `ours` says are its team's to take (decision 0041): another
    /// team's builds are never placed on it or handed to it, and an agent from before runs is never handed one
    /// (decision 0083). With `bucket`, the team's own, a server without `build` hands its builds over to an online
    /// build server (decision 0094): its deploy's job waits while a prebuild is queued or running, and a build
    /// server is handed the prebuild while the deploy's job waits. The deploys it ended on the way are said whatever
    /// becomes of the rest of it: no later claim says them.
    pub async fn claim_for(
        &self,
        server: &ServerId,
        team: &TeamId,
        bucket: bool,
        ours: impl Fn(&Job) -> bool + Send + Sync,
    ) -> Result<Claim, ClaimFailed> {
        let mut claim = Claim::default();
        match self.claim_into(&mut claim, server, team, bucket, ours).await {
            Ok(()) => Ok(claim),
            Err(error) => Err(ClaimFailed { refused: claim.refused, error }),
        }
    }

    /// Those of `waiting` that go on. A deploy the plan holds back ends here, before its app has a place on a server or
    /// anything of it is built, and is one of `refused`.
    pub(crate) async fn let_on(
        &self,
        server: &ServerId,
        waiting: Vec<Job>,
        refused: &mut Vec<Revision>,
    ) -> Result<Vec<Job>, BuildError> {
        let mut on = Vec::with_capacity(waiting.len());
        for job in waiting {
            let Some(app) = deploy_of(&job) else {
                on.push(job);
                continue;
            };
            let Some(why) = self.gate.held(&app).await.map_err(gate_failed)? else {
                on.push(job);
                continue;
            };
            let this = |candidate: &Job| candidate.id == job.id;
            let jobs = crate::traced_jobs::Traced(self.jobs);
            // Another of the team's servers may have taken it since, judging it as this one did.
            if jobs.claim(server, self.clock.now(), self.policy.lease, &this).await?.is_some() {
                let end = BuildEnd::Failed(why.to_string());
                refused.push(self.report(&job.id, server, end, Vec::new(), None, None).await?);
                self.gate.told(&app, why).await.map_err(gate_failed)?;
            }
        }
        Ok(on)
    }

    /// An agent's report on a job it holds. Safe to retry: a repeated report of the outcome already accepted
    /// is applied again (idempotently); a report from an agent that lost the lease is refused. A deploy that was built
    /// goes live in its team's turn. Told that it is `Busy`, the agent has a whole lease to report in again; if it never
    /// does, that runs out and the deploy is handed out again (`specs/tla/JobLease.tla`).
    pub async fn report(
        &self,
        id: &JobId,
        server: &ServerId,
        end: BuildEnd,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let turn = match self.turn_for(id, &end).await {
            Err(BuildError::Busy) => {
                // Refused to one that no longer holds the job, which is told so as it reports again.
                let _ = self.jobs.renew(id, server, self.clock.now(), self.policy.lease).await;
                return Err(BuildError::Busy);
            }
            turn => turn?,
        };
        let taken = self.take_report(id, server, end, warnings, built, commit_message).await;
        if let Some(turn) = turn {
            self.gate.over(turn).await;
        }
        taken
    }

    /// The turn a report of the job `id` is taken in: that of a deploy's team, while the deploy that was built is still
    /// building. One that has ended has nothing left to judge, and takes none however often it is reported.
    async fn turn_for(&self, id: &JobId, end: &BuildEnd) -> Result<Option<G::Turn>, BuildError> {
        if *end != BuildEnd::Ready {
            return Ok(None);
        }
        let Some(job) = self.jobs.get(id).await? else { return Ok(None) };
        let Some(app) = deploy_of(&job) else { return Ok(None) };
        let found = self.deployments().get(&app.project, job.kind.revision()).await?;
        if found.is_none_or(|revision| revision.status != RevisionStatus::Building) {
            return Ok(None);
        }
        self.gate.turn(&app).await.map_err(gate_failed)
    }

    /// Ends the deployment of a deploy's own build. One that was built is judged first: `report` holds its team's turn.
    pub(crate) async fn end(
        &self,
        job: &Job,
        end: BuildEnd,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let Some(app) = deploy_of(job).filter(|_| end == BuildEnd::Ready) else {
            let (deployments, project, revision) =
                (self.deployments(), job.kind.app().0, job.kind.revision());
            return Ok(deployments.finish(project, revision, end, warnings, built, commit_message).await?);
        };
        self.goes_live(job, &app, warnings, built, commit_message).await
    }

    /// Puts a deploy that was built live where the plan lets its app be, and otherwise ends it failed for want of one. A
    /// server that reports it again is told what became of it, whatever the team has deleted or paid for since.
    async fn goes_live(
        &self,
        job: &Job,
        app: &BranchApp,
        warnings: Vec<String>,
        built: Option<String>,
        commit_message: Option<String>,
    ) -> Result<Revision, BuildError> {
        let (deployments, revision) = (self.deployments(), job.kind.revision());
        let found = deployments.find(&app.project, revision).await?;
        let held = match found.status {
            RevisionStatus::Failed => return Ok(found),
            RevisionStatus::Building => self.gate.held(app).await.map_err(gate_failed)?,
            RevisionStatus::Ready | RevisionStatus::Skipped => None,
        };
        let end = held.map_or(BuildEnd::Ready, |why| BuildEnd::Failed(why.to_string()));
        let ended = deployments.finish(&app.project, revision, end, warnings, built, commit_message).await?;
        if let Some(why) = held {
            self.gate.told(app, why).await.map_err(gate_failed)?;
        }
        Ok(ended)
    }
}

/// A gate that cannot be asked lets nothing by: the server asks, or reports, again.
fn gate_failed(error: PlanError) -> BuildError {
    match error {
        PlanError::Busy => BuildError::Busy,
        error => DeployError::Unavailable(error.to_string()).into(),
    }
}

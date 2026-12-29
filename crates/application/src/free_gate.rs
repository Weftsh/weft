//! The free allowance, judged again after a deploy is accepted (decision 0087, `specs/tla/FreeGate.tla`). A team with no
//! card has one app live at a time, and may have any number of deploys accepted before one is. So each is judged again as
//! a server asks for work, before it is placed or built, and as it ends ready: there the team's deploys take turns, each
//! judged and put live before the next is judged, so of two that end together one goes live. A turn is had before
//! anything of the report is written: a server told that too many wait still holds its job, and reports it again.
//! `Builds` holds its gate, so no deploy is handed out or goes live around one.

use std::collections::BTreeSet;
use std::slice::from_ref;

use weft_domain::{
    Activity, BranchApp, BuildEnd, Job, JobKind, NeedsPlan, Project, Revision, RevisionId, RevisionStatus,
    ServerId, TeamId,
};
use weft_ports::{
    ActivityStore, BillingProvider, BillingStore, Clock, CloudStore, DeploymentStore, Ids, JobQueue,
    MoveStore, ProjectStore, ServerStore, SpreadStore,
};

use crate::billing::{Billing, PlanError, unavailable};
use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::ended::{BuildNotes, Reported};
use crate::live_apps::{Held, LiveApps, in_doubt};

/// Whether deploys accepted already go on.
///
/// - `held` is why a deploy of `app` may not go on, if it may not: asked before its build starts, and in its turn before
///   it goes live. It fails where that hangs on what does not read back.
/// - `held_among` is that of several apps of `team` at once: those that do not go on now, in the order asked, and why they
///   may not, or None where that hangs on what does not read back: a deploy of one waits.
/// - `turn` waits for the turn of `app`'s team to put a deploy live, which is held until `over`.
///   None where the plan holds its deploys to nothing, so that it is not to be asked again, and `Busy` when as many wait
///   for it as may.
/// - `told` says in the team's activity log that a deploy of `app` was held back, for whoever waits for it.
pub trait PlanGate: Send + Sync {
    type Turn: Send;

    fn held(&self, app: &BranchApp) -> impl Future<Output = Result<Option<NeedsPlan>, PlanError>> + Send;

    fn held_among(
        &self,
        _team: &TeamId,
        apps: &[BranchApp],
    ) -> impl Future<Output = Result<Held, PlanError>> + Send {
        async move {
            let mut held = Vec::new();
            for app in apps {
                held.extend(self.held(app).await?.map(|why| (app.clone(), Some(why))));
            }
            Ok(held)
        }
    }

    fn turn(&self, app: &BranchApp) -> impl Future<Output = Result<Turned<Self::Turn>, PlanError>> + Send;

    fn over(&self, turn: Self::Turn) -> impl Future<Output = ()> + Send;

    fn told(&self, app: &BranchApp, why: NeedsPlan) -> impl Future<Output = Result<(), PlanError>> + Send;
}

/// A turn, if one is needed, and the app's project as it was read to know whose. What decides in the turn is read in it:
/// the project is for what follows.
#[derive(Debug)]
pub struct Turned<T> {
    pub turn: Option<T>,
    pub project: Option<Project>,
}

impl<T> Default for Turned<T> {
    fn default() -> Self {
        Self { turn: None, project: None }
    }
}

/// The gate of a control plane that does not bill: everything goes on.
#[derive(Debug, Clone, Copy)]
pub struct Unbilled;

impl PlanGate for Unbilled {
    type Turn = ();

    async fn held(&self, _: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        Ok(None)
    }

    async fn turn(&self, _: &BranchApp) -> Result<Turned<()>, PlanError> {
        Ok(Turned::default())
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

    async fn held_among(&self, team: &TeamId, apps: &[BranchApp]) -> Result<Held, PlanError> {
        match self {
            Some(gate) => gate.held_among(team, apps).await,
            None => Unbilled.held_among(team, apps).await,
        }
    }

    async fn turn(&self, app: &BranchApp) -> Result<Turned<G::Turn>, PlanError> {
        match self {
            Some(gate) => gate.turn(app).await,
            None => Ok(Turned::default()),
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
        match self.held_among(&team, from_ref(app)).await?.pop() {
            Some((app, None)) => Err(in_doubt(&app)),
            held => Ok(held.and_then(|(_, why)| why)),
        }
    }

    /// One read of the team's billing, and one of its live apps where no plan is on. An app of a project the team no
    /// longer has was deleted meanwhile, and nothing holds it.
    async fn held_among(&self, team: &TeamId, apps: &[BranchApp]) -> Result<Held, PlanError> {
        let standing = self.billing(team).await?.standing;
        if standing.is_on() {
            return Ok(Vec::new());
        }
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        let live = LiveApps::of(self.deployments, &projects).await?;
        let ours = apps.iter().filter(|app| projects.iter().any(|project| project.id == app.project));
        Ok(live.held(standing, ours))
    }

    /// The team's billing lock is its turn: a plan paid for is written under the same one, so it is on before the deploy
    /// is judged or after.
    async fn turn(&self, app: &BranchApp) -> Result<Turned<B::BillingLock>, PlanError> {
        let Some(project) = self.projects.by_id(&app.project).await.map_err(unavailable)? else {
            return Ok(Turned::default());
        };
        let turn = match self.billing(&project.team).await?.standing.is_on() {
            true => None,
            false => Some(self.store.lock_billing_for_a_deploy(&project.team).await?),
        };
        Ok(Turned { turn, project: Some(project) })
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
pub fn deploy_of(job: &Job) -> Option<BranchApp> {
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
    /// Those of `waiting` that go on, all of `team`, whose plan is asked for once, and only while a deploy waits. A
    /// deploy the plan holds back ends here, before its app has a place on a server or anything of it is built, and is
    /// one of `ended`. That it is held back is read again in the team's turn: a plan is written in one too, so no deploy
    /// ends for want of a plan its team has just paid for. While there is no turn to be had they wait on, for the next
    /// ask, and so does one of which it is not known whether the plan holds it back; its prebuild is left as it is too.
    pub(crate) async fn let_on(
        &self,
        server: &ServerId,
        team: &TeamId,
        waiting: Vec<Job>,
        ended: &mut crate::Ended,
    ) -> Result<Vec<Job>, BuildError> {
        let deploys: Vec<BranchApp> = waiting.iter().filter_map(deploy_of).collect();
        if deploys.is_empty() {
            return Ok(waiting);
        }
        let may_not = self.gate.held_among(team, &deploys).await.map_err(gate_failed)?;
        let (mut on, mut held, mut waits) = (Vec::with_capacity(waiting.len()), Vec::new(), BTreeSet::new());
        for job in waiting {
            let app = deploy_of(&job);
            match may_not.iter().find(|(held, _)| Some(held) == app.as_ref()) {
                Some((app, Some(_))) => held.push((job, app)),
                Some((_, None)) => drop(waits.insert(job.kind.revision().clone())),
                None => on.push(job),
            }
        }
        if let Some((_, app)) = held.first() {
            match self.gate.turn(app).await {
                Err(PlanError::Busy) => waits.extend(held.iter().map(|(job, _)| job.kind.revision().clone())),
                turned => {
                    let turn = turned.map_err(gate_failed)?.turn;
                    let judged = self.judged_again((server, team), held, (&mut on, &mut waits), ended).await;
                    if let Some(turn) = turn {
                        self.gate.over(turn).await;
                    }
                    judged?;
                }
            }
        }
        // Its prebuild waits with it: without its deploy the claim would close it as one that nobody needs.
        on.retain(|job| !job.kind.is_ahead() || !waits.contains(job.kind.revision()));
        Ok(on)
    }

    /// Ends those of `held` the plan still holds back, in their team's turn; the others go `on`, or are of those that
    /// `wait`, where that is not known now.
    async fn judged_again(
        &self,
        (server, team): (&ServerId, &TeamId),
        held: Vec<(Job, &BranchApp)>,
        (on, wait): (&mut Vec<Job>, &mut BTreeSet<RevisionId>),
        ended: &mut crate::Ended,
    ) -> Result<(), BuildError> {
        for (job, app) in held {
            match self.gate.held_among(team, from_ref(app)).await.map_err(gate_failed)?.pop() {
                None => on.push(job),
                Some((_, None)) => drop(wait.insert(job.kind.revision().clone())),
                Some((_, Some(why))) => {
                    if self.refuse(server, &job, why.to_string(), ended).await? {
                        self.gate.told(app, why).await.map_err(gate_failed)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// An agent's report on `job`, which it holds. Safe to retry: a repeated report of the outcome already accepted
    /// finishes what the first left undone, or changes nothing; one from an agent that lost the lease is refused. The
    /// queue holds a deploy's build until its team is told, which is the caller's to do, and then `let_go`. A
    /// deploy that was built goes live in its team's turn. Told that it is `Busy`, the agent has a whole lease to report
    /// in again; if it never does, that runs out and the deploy is handed out again (`specs/tla/JobLease.tla`).
    pub async fn report_of(
        &self,
        job: &Job,
        server: &ServerId,
        end: BuildEnd,
        said: BuildNotes,
    ) -> Result<Reported, BuildError> {
        let (Turned { turn, project }, found) = match self.turn_for(job, &end).await {
            Err(BuildError::Busy) => {
                // Refused to one that no longer holds the job, which is told so as it reports again.
                let _ = self.jobs.renew(&job.id, server, self.clock.now(), self.policy.lease).await;
                return Err(BuildError::Busy);
            }
            asked => asked?,
        };
        // What was found before a turn was had may have changed while it was waited for.
        let building = found.filter(|_| turn.is_none());
        let taken = self.take_report(job, server, end, said, building).await;
        if let Some(turn) = turn {
            self.gate.over(turn).await;
        }
        Ok(Reported { project, ..taken? })
    }

    /// The turn a report of `job` is taken in, and the deployment it was asked for: that of a deploy's team, while the
    /// deploy that was built is still building. One that has ended has nothing left to judge, and takes none however
    /// often it is reported.
    async fn turn_for(
        &self,
        job: &Job,
        end: &BuildEnd,
    ) -> Result<(Turned<G::Turn>, Option<Revision>), BuildError> {
        let Some(app) = deploy_of(job).filter(|_| *end == BuildEnd::Ready) else {
            return Ok(Default::default());
        };
        let found = self.deployments().get(&app.project, job.kind.revision()).await?;
        let Some(building) = found.filter(|revision| revision.status == RevisionStatus::Building) else {
            return Ok(Default::default());
        };
        Ok((self.gate.turn(&app).await.map_err(gate_failed)?, Some(building)))
    }

    /// Puts a deploy that was built live where the plan lets its app be, and otherwise ends it failed for want of one. A
    /// server that reports it again is told what became of it, whatever the team has deleted or paid for since. Once it
    /// is live, no more is set aside for its app than it was handed (`crate::figures_owed`).
    ///
    /// `building` is the deployment where this report found it building and its plan holding it to nothing: neither is
    /// asked for again. Without it both are read here, in the team's turn if it has one
    /// (`specs/tla/FreeGateMC.must-fail-unlocked.cfg`).
    pub(crate) async fn goes_live(
        &self,
        job: &Job,
        app: &BranchApp,
        said: BuildNotes,
        building: Option<Revision>,
    ) -> Result<Reported, BuildError> {
        let deployments = self.deployments();
        let (found, held) = match building {
            Some(building) => (building, None),
            None => {
                let found = deployments.find(&app.project, job.kind.revision()).await?;
                let held = match found.status {
                    RevisionStatus::Failed => return Ok(found.into()),
                    RevisionStatus::Building => self.gate.held(app).await.map_err(gate_failed)?,
                    RevisionStatus::Ready | RevisionStatus::Skipped => None,
                };
                (found, held)
            }
        };
        let end = held.map_or(BuildEnd::Ready, |why| BuildEnd::Failed(why.to_string()));
        let ended = deployments.finish_found(found, end, said).await?;
        if let Some(why) = held {
            self.gate.told(app, why).await.map_err(gate_failed)?;
        } else if ended.revision.status == RevisionStatus::Ready {
            crate::figures_owed::went_live(self.servers, self.deployments, job).await;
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

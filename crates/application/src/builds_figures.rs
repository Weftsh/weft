//! The memory figure a deploy takes as it is handed to its app's server (decision 0257): `Hand` in
//! `specs/tla/AppMemory.tla`. The store gives it in a step of its own, just before the queue's claim and only for the
//! deploy that claim is about to take. A control plane that stops between the two leaves the deploy waiting, as a lease
//! that lapses does (`Lapse`), and the next ask takes the step again, with what the project says by then.
//!
//! The step also changes the production's spreads, or ends those that would have less than the home (decision 1028,
//! `specs/tla/SpreadMemory.tla`): the claim says which, whether or not it hands the deploy out then, or fails. Those
//! that end are in the team's log by then: the step writes that itself (`specs/tla/SpreadEnded.tla`).

use weft_domain::{
    Activity, EnvTarget, Job, Project, ProjectId, RevisionStatus, SpreadStep, TeamId, Timestamp, Wants,
};
use weft_ports::{Clock, DeploymentStore, Ids, JobQueue, Mail, MoveStore, ServerStore, SpreadStore, Word};

use crate::builds::{BuildError, Builds};
use crate::deployments::DeployError;
use crate::free_gate::PlanGate;
use crate::moving::in_words;
use crate::offers::Offer;
use crate::offline::WATCHER;
use crate::placing::{Figures, app_of, ids_of};
use crate::traced_jobs::Traced;

/// What handing out a deploy of `project` changed of one of its production's spreads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpreadChanged {
    pub project: ProjectId,
    pub step: SpreadStep,
}

impl SpreadChanged {
    /// The entry for a spread of `team` that ended for want of memory, in the words of one the autoscaler ends. None for
    /// one that got its figure: the deploy itself is in the log.
    pub fn entry(&self, team: &TeamId, ours: &[Project], at: Timestamp) -> Option<Activity> {
        let SpreadStep::Ends { server, served, needs_mb, room_mb } = &self.step else { return None };
        let app = in_words(ours, &self.project, EnvTarget::Production);
        let what = if *served {
            format!("{app} leaves {server}")
        } else {
            format!("stopped spreading {app} to {server}")
        };
        let why = match room_mb {
            Some(room_mb) => {
                format!("a deploy sets {needs_mb} MB aside for it, and {server} has room for {room_mb} MB")
            }
            None => format!(
                "a deploy sets {needs_mb} MB aside for it, and {server}'s agent is from before memory settings and \
                 would give it less"
            ),
        };
        Some(Activity { team: team.clone(), at, by: WATCHER.to_owned(), what, why, done: true })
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
    /// `next`, what `offer` says the server may be handed first, claimed for it: a deploy with the figure its project,
    /// one of `ours`, which are `team`'s, says now. None when its server has no room for that, or the job was not there to
    /// take any more: `offer` passes over it from then on. What that figure changed of the app's spreads is added to
    /// `spreads`.
    pub(crate) async fn take(
        &self,
        offer: &mut Offer<'_>,
        next: &Job,
        (team, ours): (&TeamId, &[Project]),
        spreads: &mut Vec<SpreadChanged>,
    ) -> Result<Option<Job>, BuildError> {
        let mut claimed = None;
        if self.has_its_figure(offer, next, (team, ours), spreads).await? {
            // That job and no other: a deploy that came to wait since has not been given its figure.
            claimed = Traced(self.jobs)
                .claim(offer.server, &ids_of(ours), self.clock.now(), self.policy.lease, &|job| {
                    job.id == next.id
                })
                .await?;
        }
        match &claimed {
            Some(job) => offer.closed.insert(job.id.clone()),
            None => offer.passed.insert(next.id.clone()),
        };
        Ok(claimed)
    }

    /// Whether `job` may be claimed as far as memory goes. A deploy is given its figure here, unless `settle` will close
    /// it with no work: that one takes no memory, and waits for none. One whose own records do not read back waits until
    /// they do, and the server goes on to other work.
    async fn has_its_figure(
        &self,
        offer: &Offer<'_>,
        job: &Job,
        (team, ours): (&TeamId, &[Project]),
        spreads: &mut Vec<SpreadChanged>,
    ) -> Result<bool, BuildError> {
        if !job.kind.is_deploy() || offer.ahead.failed.contains_key(&job.id) {
            return Ok(true);
        }
        let (project, environment) = app_of(job);
        let deploy = match self.deployments.revision(&project, job.kind.revision()).await {
            Ok(found) => found.ok_or_else(|| DeployError::UnknownRevision(job.kind.revision().clone()))?,
            Err(_) => match self.named_alone(job).await? {
                Some((deploy, _)) => deploy,
                None => return Ok(false),
            },
        };
        if deploy.status != RevisionStatus::Building || deploy.removed.is_some() {
            return Ok(true);
        }
        let wants = Wants {
            figures: Figures::of(ours).said_by(&project),
            project,
            environment,
            server: offer.server.clone(),
            deploy: deploy.id,
            made_at: deploy.created_at,
        };
        let now = self.clock.now();
        let changed =
            |step: &SpreadStep| SpreadChanged { project: wants.project.clone(), step: step.clone() };
        let word = |step: &SpreadStep| {
            changed(step).entry(team, ours, now).map(|entry| Word { entry, mail: Mail::None })
        };
        let Ok(handed) = self.servers.hand_memory(&wants, &word).await? else { return Ok(false) };
        spreads.extend(handed.spreads.iter().map(changed));
        Ok(true)
    }
}

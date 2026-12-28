//! The move of an app whose newest deploy waits because the server it runs on has too little memory for it (decision 0257,
//! choice 6; `BookForMemory` in `specs/tla/AppMemory.tla`): booked by compare-and-set to the server the rule names
//! (`ShortOfMemory`), then staged, handed over and switched as a drain's is. One that is cancelled empties no server
//! (decision 1459), and the server that cancelled it is passed by until the app is deployed again.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::memory_moves::{MemoryMove, ShortOfMemory};
use weft_domain::{
    Job, Move, MoveCause, MoveId, MovePhase, NoPlacement, Placement, ProjectId, RevisionId, ServerId,
};
use weft_ports::{
    AbuseStore, ActivityStore, Clock, DeploymentStore, DomainStore, FigureStore, Ids, JobQueue,
    JobQueueError, MoveStore, ProjectStore, ServerStore, SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::moving::{MoveError, Moving, in_words};
use crate::only_builds::BuildsKept;
use crate::pinned::pinned_productions;
use crate::placing::{App, Placing, app_of};
use crate::waiting::Queue;

/// What says which deploys wait, and what else keeps their apps where they are.
#[derive(Debug)]
pub struct DeploysWait<'a, Q: ?Sized, R: ?Sized, B: ?Sized> {
    pub jobs: &'a Q,
    pub builds: &'a BuildsKept<'a, R>,
    pub abuse: &'a B,
}

impl From<JobQueueError> for MoveError {
    fn from(error: JobQueueError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + FigureStore + TellsOfMoves<A> + TellsOfServers<A>,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Books the move of each app of `asked`, projects of the team, whose newest deploy waits for memory and which the rule
    /// sends to another server, the oldest such deploy's first. Whether it booked any. Where none of `asked` has a deploy
    /// that waits, nothing else is read; for none, nothing is.
    pub async fn make_room<Q, R, B>(
        &self,
        asked: &[ProjectId],
        deploys: DeploysWait<'_, Q, R, B>,
    ) -> Result<bool, MoveError>
    where
        Q: JobQueue + ?Sized,
        R: DeploymentStore + ?Sized,
        B: AbuseStore + ?Sized,
    {
        let waiting = self.deploys_that_wait(asked, &deploys).await?;
        if waiting.is_empty() {
            return Ok(false);
        }
        let ours = self.projects.list(self.team).await?;
        // After the deploys: one handed out in between has what it needs set aside by now, and is no longer short.
        let to = Placing { servers: self.servers, clock: self.clock }.where_to(self.team, &ours).await?;
        let queue = Queue {
            waiting,
            leased: Vec::new(),
            prebuilds: BTreeMap::new(),
            building: BTreeSet::new(),
            unrouted: BTreeSet::new(),
            now: self.clock.now(),
        };
        let to = to.deciding(&queue, self.servers).await?;
        // The oldest first, so the newest of each app is the one that stays.
        let newest: BTreeMap<App, &Job> = queue.deploys().map(|job| (app_of(job), job)).collect();
        let room_mb = |job: &Job| match to.no_room_of(job) {
            Some(NoPlacement::NotEnoughWhereItRuns { room_mb, .. }) => Some(room_mb),
            _ => None,
        };
        let mut short: Vec<(App, &Job, u64)> =
            newest.into_iter().filter_map(|(app, job)| Some((app, job, room_mb(job)?))).collect();
        if short.is_empty() {
            return Ok(false);
        }
        short.sort_by_key(|(_, job, _)| job.created_at);
        let ids: BTreeSet<ProjectId> = short.iter().map(|(app, ..)| app.0.clone()).collect();
        let ids = Vec::from_iter(ids);
        let pinned = pinned_productions(self.domains, &ids, self.published).await?;
        let down = deploys.abuse.taken_down_of(&ids).await?;
        // With what this turn books: a server takes part in one move at a time.
        let mut moves = to.moving.clone();
        for ((project, environment), job, room_mb) in &short {
            let Some(app) = to.placed(&(project.clone(), *environment)) else { continue };
            // After the moves, so that one cancelled in between is among either.
            let cancelled = self.servers.cancelled_for_memory(project, *environment, job.created_at).await?;
            let rule = ShortOfMemory {
                app,
                team: self.team,
                figures: &to.figures.said_by(project),
                taken_down: down.iter().any(|takedown| &takedown.project == project),
                pinned_by: pinned.get(project).map_or(&[], Vec::as_slice),
                only_build_here: deploys.builds.only_here(project, *environment).await?,
                servers: &to.records,
                placements: &to.placements,
                moves: &moves,
                spreads: &to.spreads,
                cancelled: &cancelled,
                now: self.clock.now(),
            };
            let MemoryMove::To { server, memory_mb } = rule.decide() else { continue };
            let booking = self.booking(app, server, memory_mb)?;
            // Refused where the servers or the app are no longer as they were read: the next turn looks again.
            if !self.servers.book(booking.clone()).await? {
                continue;
            }
            let name = in_words(&ours, project, *environment);
            let what = format!("moving {name} from {} to {}", booking.from, booking.to);
            let why = format!(
                "its next deploy needs {memory_mb} MB, and {} has room for {room_mb} MB",
                booking.from
            );
            self.log(MoveCause::Memory.as_str(), what, why).await?;
            moves.push(booking);
        }
        Ok(moves.len() > to.moving.len())
    }

    /// The move of `app` to `to`, to book.
    fn booking(&self, app: &Placement, to: ServerId, memory_mb: u64) -> Result<Move, MoveError> {
        let now = self.clock.now();
        let id = MoveId::parse(&self.ids.next("mov")).map_err(|e| MoveError::Unavailable(e.to_string()))?;
        Ok(Move {
            id,
            team: self.team.clone(),
            project: app.project.clone(),
            environment: app.environment,
            from: app.server.clone(),
            to,
            memory_mb,
            phase: MovePhase::Booked,
            cause: MoveCause::Memory,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        })
    }

    /// The deploys of `asked` that no server has, and that have neither ended nor lost their preview, the oldest first.
    async fn deploys_that_wait<Q, R, B>(
        &self,
        asked: &[ProjectId],
        deploys: &DeploysWait<'_, Q, R, B>,
    ) -> Result<Vec<Job>, MoveError>
    where
        Q: JobQueue + ?Sized,
        R: DeploymentStore + ?Sized,
        B: ?Sized,
    {
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let mut waiting = deploys.jobs.waiting(asked, self.clock.now()).await?;
        waiting.retain(|job| job.kind.is_deploy());
        if !waiting.is_empty() {
            let named: BTreeSet<RevisionId> = waiting.iter().map(|job| job.kind.revision().clone()).collect();
            let building = deploys.builds.deployments.building(asked, &named).await?;
            // A preview that was removed is still building until its server closes the job.
            let removed = deploys.builds.deployments.removed(asked, &named).await?;
            let goes_on = |id: &RevisionId| building.contains(id) && !removed.contains(id);
            waiting.retain(|job| goes_on(job.kind.revision()));
        }
        Ok(waiting)
    }
}

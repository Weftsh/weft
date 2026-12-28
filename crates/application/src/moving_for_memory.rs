//! The move of an app whose newest deploy waits because the server it runs on has too little memory for it (decision 0257,
//! choice 6; `BookForMemory` in `specs/tla/AppMemory.tla`): booked by compare-and-set to the server the rule names
//! (`ShortOfMemory`), then staged, handed over and switched as a drain's is. One that is cancelled empties no server
//! (decision 1459), and the server that cancelled it is passed by until the app is deployed again.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::memory_moves::{MemoryMove, Stays};
use weft_domain::{
    Job, Move, MoveCause, MoveId, MovePhase, Placement, ProjectId, RevisionId, ServerId, TeamId, Timestamp,
};
use weft_ports::{
    AbuseStore, ActivityStore, Clock, DeploymentStore, DomainStore, FigureStore, Ids, JobQueue,
    JobQueueError, MoveStore, ProjectStore, ServerStore, SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::memory_answers::{Answer, MemoryAnswers};
use crate::moving::{MoveError, Moving, in_words};
use crate::only_builds::BuildsKept;
use crate::pinned::pinned_productions;
use crate::placing::Placing;
use crate::waiting::Queue;

/// What says which deploys wait, and what else keeps their apps where they are.
#[derive(Debug)]
pub struct DeploysWait<'a, Q: ?Sized, R: ?Sized, B: ?Sized> {
    pub jobs: &'a Q,
    pub builds: &'a BuildsKept<'a, R>,
    pub abuse: &'a B,
}

/// What a turn did for the apps whose deploys wait for memory.
#[derive(Debug, Default)]
pub struct RoomMade {
    /// Whether it booked a move.
    pub booked: bool,
    /// The apps that move nowhere yet and that nothing but servers holds up, the one that waits longest first: those a new
    /// server may help (`ShortOfMemory::new_server`).
    pub still_short: Vec<StillShort>,
}

/// An app that stays short of memory for its newest deploy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StillShort {
    pub placed: Placement,
    /// The moves of it for memory that were cancelled since that deploy was made.
    pub cancelled: Vec<Move>,
}

/// The move for memory of `team`'s `app` to a server, holding there what is given with it, as it is booked at `now`.
pub(crate) fn move_for_memory(
    id: MoveId,
    team: &TeamId,
    app: &Placement,
    (to, memory_mb): (ServerId, u64),
    now: Timestamp,
) -> Move {
    Move {
        id,
        team: team.clone(),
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
    }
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
    /// sends to another server, the oldest such deploy's first, and hands on those that stay for want of a server. Where none
    /// of `asked` has a deploy that waits, nothing else is read; for none, nothing is.
    pub async fn make_room<Q, R, B>(
        &self,
        asked: &[ProjectId],
        deploys: DeploysWait<'_, Q, R, B>,
    ) -> Result<RoomMade, MoveError>
    where
        Q: JobQueue + ?Sized,
        R: DeploymentStore + ?Sized,
        B: AbuseStore + ?Sized,
    {
        let waiting = self.deploys_that_wait(asked, &deploys).await?;
        if waiting.is_empty() {
            return Ok(RoomMade::default());
        }
        let ours = self.projects.list(self.team).await?;
        // After the deploys: one handed out in between has what it needs set aside by now, and is no longer short.
        let to = Placing { servers: self.servers, clock: self.clock }.where_to(self.team, &ours).await?;
        let queue = Queue {
            building: waiting.iter().map(|job| job.kind.revision().clone()).collect(),
            waiting,
            leased: Vec::new(),
            prebuilds: BTreeMap::new(),
            unrouted: BTreeSet::new(),
            now: self.clock.now(),
        };
        let to = to.deciding(&queue, self.servers).await?;
        let short = to.short_apps(&queue);
        if short.is_empty() {
            return Ok(RoomMade::default());
        }
        let ids: BTreeSet<ProjectId> = short.iter().map(|short| short.placed.project.clone()).collect();
        let ids = Vec::from_iter(ids);
        let answers = MemoryAnswers {
            team: self.team,
            to: &to,
            servers: self.servers,
            builds: deploys.builds,
            pinned: &pinned_productions(self.domains, &ids, self.published).await?,
            down: &deploys.abuse.taken_down_of(&ids).await?,
            now: self.clock.now(),
        };
        // With what this turn books: a server takes part in one move at a time.
        let mut moves = to.moving.clone();
        let mut still_short = Vec::new();
        for app in &short {
            let Answer { decided, cancelled } = answers.answer(app, &moves).await?;
            let stays = StillShort { placed: app.placed.clone(), cancelled };
            let (server, memory_mb) = match decided {
                MemoryMove::To { server, memory_mb } => (server, memory_mb),
                MemoryMove::Stays { why, .. } => {
                    // One that moves waits for that move alone. Were it cancelled before the next turn, whoever goes by
                    // this could not tell.
                    let moves = matches!(why, Stays::Moving { .. });
                    still_short.extend((!moves && !why.whatever_the_servers()).then_some(stays));
                    continue;
                }
            };
            let booking = self.booking(&app.placed, server, memory_mb)?;
            // Refused where the servers or the app are no longer as they were read: the next turn looks again.
            if !self.servers.book(booking.clone()).await? {
                still_short.push(stays);
                continue;
            }
            let name = in_words(&ours, &booking.project, booking.environment);
            let what = format!("moving {name} from {} to {}", booking.from, booking.to);
            let why = format!(
                "its next deploy needs {memory_mb} MB, and {} has room for {} MB",
                booking.from, app.short.room_mb
            );
            self.log(MoveCause::Memory.as_str(), what, why).await?;
            moves.push(booking);
        }
        Ok(RoomMade { booked: moves.len() > to.moving.len(), still_short })
    }

    /// The move of `app` to `to`, to book.
    fn booking(&self, app: &Placement, to: ServerId, memory_mb: u64) -> Result<Move, MoveError> {
        let now = self.clock.now();
        let id = MoveId::parse(&self.ids.next("mov")).map_err(|e| MoveError::Unavailable(e.to_string()))?;
        Ok(move_for_memory(id, self.team, app, (to, memory_mb), now))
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

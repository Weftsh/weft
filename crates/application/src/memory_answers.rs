//! What becomes of each app whose deploy waits for memory (`weft_domain::memory_moves::ShortOfMemory`), by what is read
//! for it here: asked by the loop that books its move (`Moving::make_room`) and by whatever says why the deploy waits, so
//! that neither goes by anything the other does not.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::abuse::Takedown;
use weft_domain::memory_moves::{MemoryMove, NewServerMemory, ShortOfMemory, ShortWhereItRuns};
use weft_domain::{Job, Move, NoPlacement, Placement, Revision, TeamId, Timestamp};
use weft_ports::{DeploymentStore, MoveStore};

use crate::moving::MoveError;
use crate::only_builds::{BuildsKept, InBucket};
use crate::pinned::Pinned;
use crate::placing::{App, WhereTo, app_of};
use crate::waiting::Queue;

/// An app whose server has too little memory for its next deploy.
#[derive(Debug, Clone)]
pub struct ShortApp {
    pub(crate) placed: Placement,
    pub(crate) short: ShortWhereItRuns,
    /// When the newest of its deploys that wait was made: a server that cancelled a move of the app since is passed by.
    /// None for a deploy that is not made yet (a dry run), which passes none by.
    pub(crate) made_at: Option<Timestamp>,
}

impl ShortApp {
    pub fn app(&self) -> App {
        (self.placed.project.clone(), self.placed.environment)
    }
}

impl WhereTo {
    /// The apps whose newest deploy that waits in `queue` waits for memory, the oldest such deploy's first.
    pub fn short_apps(&self, queue: &Queue) -> Vec<ShortApp> {
        // The oldest first, so the newest of each app is the one that stays.
        let newest: BTreeMap<App, &Job> = queue.still_wait().map(|job| (app_of(job), job)).collect();
        let short =
            |(app, job): (App, &Job)| self.short_app(&app, self.no_room_of(job)?, Some(job.created_at));
        let mut short: Vec<ShortApp> = newest.into_iter().filter_map(short).collect();
        short.sort_by_key(|short| short.made_at);
        short
    }

    /// Those of them that one of `deploys` is of which waits for memory itself.
    pub fn short_apps_of(&self, queue: &Queue, deploys: &[&Revision]) -> Vec<ShortApp> {
        let short =
            |deploy: &&Revision| self.no_room_for(queue, deploy).and_then(|_| queue.app_waited_for(deploy));
        let of: BTreeSet<App> = deploys.iter().filter_map(short).collect();
        if of.is_empty() {
            return Vec::new();
        }
        self.short_apps(queue).into_iter().filter(|short| of.contains(&short.app())).collect()
    }

    /// `app`, if `why` its deploy waits is that its server has too little memory for it.
    pub(crate) fn short_app(
        &self,
        app: &App,
        why: NoPlacement,
        made_at: Option<Timestamp>,
    ) -> Option<ShortApp> {
        let NoPlacement::NotEnoughWhereItRuns(short) = why else { return None };
        Some(ShortApp { placed: self.placed(app)?.clone(), short, made_at })
    }
}

/// What the rule goes by besides where the team's apps are, as it was read for the apps it is asked about.
#[derive(Debug)]
pub struct MemoryAnswers<'a, S: ?Sized, R: ?Sized> {
    pub team: &'a TeamId,
    pub to: &'a WhereTo,
    pub servers: &'a S,
    pub builds: &'a BuildsKept<'a, R>,
    pub pinned: &'a Pinned,
    /// The takedowns of those apps' projects.
    pub down: &'a [Takedown],
    pub now: Timestamp,
}

/// What becomes of an app, and the moves of it for memory that were cancelled since its deploy was made, which that went by.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) decided: MemoryMove,
    pub(crate) cancelled: Vec<Move>,
}

impl<S: MoveStore + ?Sized, R: DeploymentStore + ?Sized> MemoryAnswers<'_, S, R> {
    /// What becomes of the app while `moves` are those of the team's servers.
    pub(crate) async fn answer(&self, app: &ShortApp, moves: &[Move]) -> Result<Answer, MoveError> {
        let Self { to, .. } = self;
        let Placement { project, environment, .. } = &app.placed;
        // After the moves, so that one cancelled in between is among either.
        let cancelled = match app.made_at {
            Some(since) => self.servers.cancelled_for_memory(project, *environment, since).await?,
            None => Vec::new(),
        };
        let rule = ShortOfMemory {
            app: &app.placed,
            team: self.team,
            figures: &to.figures.said_by(project),
            taken_down: self.takedown(app).is_some(),
            pinned_by: self.pinned.get(project).map_or(&[], Vec::as_slice),
            only_build_here: match self.builds.elsewhere(project, *environment).await? {
                InBucket::Held => Some(false),
                InBucket::NotYet | InBucket::NoBucket => Some(true),
                InBucket::Unknown | InBucket::AppUnread => None,
            },
            servers: &to.records,
            placements: &to.placements,
            moves,
            spreads: &to.spreads,
            cancelled: &cancelled,
            now: self.now,
        };
        let decided = rule.decide();
        Ok(Answer { decided, cancelled })
    }

    /// The same, in the words its deploys show, where a server that Weft would add has what `new` says, if that is known.
    pub async fn said(&self, app: &ShortApp, new: Option<NewServerMemory>) -> Result<String, MoveError> {
        let Answer { decided, .. } = self.answer(app, &self.to.moving).await?;
        Ok(app.short.said(&decided, self.takedown(app), new))
    }

    fn takedown(&self, app: &ShortApp) -> Option<&Takedown> {
        self.down.iter().find(|takedown| takedown.project == app.placed.project)
    }
}

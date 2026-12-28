//! The deploys that wait because the server their app runs on has too little memory for what the project says now
//! (decision 0257). Whether it has is `weft_domain::AppMemory::figure_for`'s to say, which the store asks as it hands
//! a deploy out.

use std::collections::BTreeSet;

use weft_domain::memory_moves::{NewServerMemory, ShortWhereItRuns};
use weft_domain::{
    AppMemory, Job, Move, NoPlacement, NotHanded, ProjectId, Revision, RevisionId, Say, Timestamp,
};
use weft_ports::{FigureStore, ServerStoreError};

use crate::placing::{App, WhereTo, app_of};
use crate::waiting::Queue;

impl WhereTo {
    /// The same, knowing who has the say over the memory of the apps in `queue` that would else be said to wait for
    /// more. Where none would, nothing is read.
    pub async fn deciding<S: FigureStore>(
        mut self,
        queue: &Queue,
        store: &S,
    ) -> Result<Self, ServerStoreError> {
        let short = queue.deploys().filter(|job| self.no_room_of(job).is_some());
        let projects: BTreeSet<ProjectId> = short.map(|job| app_of(job).0).collect();
        if !projects.is_empty() {
            self.says = store.says_of(&Vec::from_iter(projects)).await?;
        }
        Ok(self)
    }

    /// Why `deploy`, which waits in `queue`, is not handed to the server its app runs on: that one has too little memory
    /// for it. None once a server has it, whatever its project says since.
    pub fn no_room_for(&self, queue: &Queue, deploy: &Revision) -> Option<NoPlacement> {
        queue.waiting_for(&deploy.id).and_then(|job| self.no_room_of(job))
    }

    /// Why no server can take `deploy` now (`nowhere_for`), in the words it shows (`nowhere_in_words`).
    pub fn nowhere_said(&self, deploy: &Revision, new: Option<NewServerMemory>) -> Option<String> {
        let why = self.nowhere_for(deploy)?;
        Some(self.nowhere_in_words(&(deploy.project.clone(), deploy.environment), &why, new))
    }

    /// `why` no server can take `app`, which runs nowhere, in the words its deploys show: that it is too large for the
    /// servers Weft makes as well, where it waits for memory and one of those has what `new` says.
    pub fn nowhere_in_words(&self, app: &App, why: &NoPlacement, new: Option<NewServerMemory>) -> String {
        let too_large = || {
            let need_mb = self.figures.need(app).memory_mb;
            new.filter(|_| why.for_want_of_memory())?.too_little_for(self.names.get(&app.0)?, app.1, need_mb)
        };
        too_large().unwrap_or_else(|| why.to_string())
    }

    /// The deploys of `queue` that wait for memory.
    pub(crate) fn waiting_for_memory(&self, queue: &Queue) -> BTreeSet<RevisionId> {
        let short = queue.deploys().filter(|job| self.no_room_of(job).is_some());
        short.map(|job| job.kind.revision().clone()).collect()
    }

    /// The same of a deploy by its job, which no server has.
    pub(crate) fn no_room_of(&self, deploy: &Job) -> Option<NoPlacement> {
        let app = app_of(deploy);
        // Its job's time is no earlier than its deployment's, so it is never taken for older than itself.
        let say = self.says.iter().find(|its| its.project == app.0 && its.environment == app.1);
        self.no_room(&app, deploy.created_at, say.map(|its| its.say.clone()))
    }

    /// Why the server `app` is placed on has too little for a deploy of it made at `made_at`, while the deploy of `say`
    /// has the say. None when it has enough, or the app is placed nowhere.
    pub(crate) fn no_room(&self, app: &App, made_at: Timestamp, say: Option<Say>) -> Option<NoPlacement> {
        let placed = self.placed(app)?;
        let record = self.records.iter().find(|record| record.id == placed.server)?;
        let room = self.room.iter().find(|room| room.id == placed.server)?;
        let moving = self.moving.iter().find(|moved| moved.phase.holds_room() && moved.of(placed));
        let memory = AppMemory {
            placed_on: placed.server.clone(),
            aside_mb: placed.memory_mb,
            moving_to: moving.map(|moved| moved.to.clone()),
            booked_mb: moving.and_then(Move::booked_for_memory),
            say,
            takes_memory: record.takes_memory,
            free_mb: record.memory_mb.map(|_| room.free_mb()),
        };
        let need = self.figures.need(app);
        let Err(NotHanded::NoRoom { room_mb }) = memory.figure_for(&need, made_at) else { return None };
        Some(NoPlacement::NotEnoughWhereItRuns(ShortWhereItRuns {
            app: self.names.get(&app.0)?.clone(),
            environment: app.1,
            need_mb: need.memory_on(room),
            server: placed.server.clone(),
            room_mb,
        }))
    }
}

//! Whether a server that asks for work can be handed nothing of what waits, by its team's rows alone: no store is read,
//! and nothing is written. It is said only when it is sure, for a claim that is not made is a build that waits: a new app
//! goes to a server that is not at work while there is one (`specs/tla/Placement.tla`), and an idle server builds ahead for
//! one that is (`specs/tla/BuildServers.tla`). In every other case the claim decides (`Builds::claim_for`).
//!
//! Two things a claim ends deploys for are not in these rows: that a deployment was removed (decision 0258), and that the
//! team's plan holds a deploy back (0087).

use std::collections::BTreeSet;

use weft_domain::{
    Job, Prebuild, ServerCapacity, ServerId, ServerLabel, ServerRecord, may_build_for, may_build_for_busy,
};

use crate::placing::{App, AtWork, WhereTo, app_of, room_of, taken_by};
use crate::waiting::Queue;

impl WhereTo {
    /// Whether `server`, one of the team's, can be handed nothing of what waits in the team's `queue`, nor has anything to
    /// write for it. `bucket` says whether the team has its own, and `runs` whether the server's agent takes runs.
    pub fn nothing_for(&self, queue: &Queue, bucket: bool, server: &ServerId, runs: bool) -> bool {
        let asks = Asks {
            to: self,
            queue,
            bucket,
            server,
            runs,
            record: self.records.iter().find(|record| &record.id == server),
            at_work: AtWork::of(&queue.waiting, &queue.leased, &BTreeSet::new(), queue.now).asked_by(server),
            room: room_of(
                &self.records,
                &self.placements,
                &self.moving,
                &self.spreads,
                Some(server),
                queue.now,
            ),
        };
        !queue.waiting.iter().any(|job| asks.may_get(job))
    }
}

/// A server that asks for work, and what was worked out once for every job that waits.
struct Asks<'a> {
    to: &'a WhereTo,
    queue: &'a Queue,
    bucket: bool,
    server: &'a ServerId,
    runs: bool,
    /// What is on record of the server.
    record: Option<&'a ServerRecord>,
    at_work: AtWork,
    room: Vec<ServerCapacity>,
}

impl Asks<'_> {
    /// Whether the claim may hand the server `job`, or write something for it.
    fn may_get(&self, job: &Job) -> bool {
        if let Some(only_for) = job.kind.only_for() {
            return only_for == self.server && (self.runs || !job.kind.is_run());
        }
        let app = app_of(job);
        if job.kind.is_ahead() {
            // The claim closes a prebuild whose deploy waits no more.
            return self.queue.waiting_for(job.kind.revision()).is_none() || self.may_take_ahead(&app);
        }
        let Some(placed) = self.to.placed(&app) else {
            let need = self.to.figures.need(&app);
            return taken_by(self.server, &need, &self.room, &self.to.placements, &self.at_work).is_some();
        };
        // Which of its two servers an app on the move builds on is the claim's to say.
        let is_moving = self.to.moving.iter().any(|moved| moved.phase.holds_room() && moved.of(placed));
        &placed.server == self.server || is_moving || self.may_help(job, &app)
    }

    /// Whether the server may take a prebuild of `app` that waits, before anything else (`Builds::builds_ahead`): with no
    /// bucket too, as it was queued while there was one. What it takes after all else is asked of the prebuild's deploy.
    fn may_take_ahead(&self, app: &App) -> bool {
        self.for_server_of(app).is_some_and(|(builder, on)| {
            !on.labels.contains(&ServerLabel::build()) && may_build_for(builder, on, self.queue.now)
        })
    }

    /// Whether the server may build `deploy` ahead for the one `app` is placed on, which is at work (`Builds::help`).
    /// Whose turn it is among the app's deploys is not asked: these rows do not always say.
    fn may_help(&self, deploy: &Job, app: &App) -> bool {
        let is_open =
            matches!(self.queue.prebuilds.get(deploy.kind.revision()), None | Some(Prebuild::Queued));
        let is_built = self.queue.leased.iter().any(|job| job.kind.is_deploy() && &app_of(job) == app);
        let may = |(builder, on): (&ServerRecord, &ServerRecord)| {
            may_build_for_busy(builder, on, self.bucket, self.at_work.holds(&on.id), self.queue.now)
        };
        is_open && !is_built && self.for_server_of(app).is_some_and(may)
    }

    /// The server that asks and the one `app` is placed on, when both are on record.
    fn for_server_of(&self, app: &App) -> Option<(&ServerRecord, &ServerRecord)> {
        let placed = self.to.placed(app)?;
        let on = self.to.records.iter().find(|record| record.id == placed.server)?;
        Some((self.record?, on))
    }
}

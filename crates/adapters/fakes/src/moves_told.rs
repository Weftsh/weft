//! A move's step in memory, with the word that tells of it or without: the word written in the activity log under its
//! lock while the moves are held, so that both are made or neither (`specs/tla/StepTold.tla`).

use std::sync::atomic::Ordering;

use weft_domain::{
    EnvTarget, Move, MoveCause, MoveEvent, MoveId, SpreadPhase, Standing, Timestamp, without_nul,
};
use weft_ports::{FailedApp, OnlyWhile, ServerStoreError, TellsOfMoves, Word};

use crate::room::{fits, taken};
use crate::{MemoryActivity, MemoryServers, lock};

/// The log to tell in, the word of an app that starts elsewhere, and that of the move read as ending with it.
type FailoverTold<'a> = (&'a MemoryActivity, &'a Word, Option<(&'a MoveId, &'a Word)>);

impl MemoryServers {
    /// `MoveStore::advance`, with `told` in the same step. The word is written once the step is sure to take and before
    /// anything of it is changed: one that cannot be written leaves all as it was.
    pub(super) fn step(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id) else { return Ok(false) };
        let Some(next) =
            moving.phase.after(event).filter(|_| !matches!(event, MoveEvent::Book | MoveEvent::Fail))
        else {
            return Ok(false);
        };
        let mut leaves = placements.values_mut().find(|p| moving.of(p) && p.server == moving.from);
        if event == MoveEvent::Switch && leaves.is_none() {
            return Ok(false);
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        if let Some(placement) = leaves.as_mut().filter(|_| event == MoveEvent::Switch) {
            let takes_memory = servers.get(&moving.to).is_some_and(|server| server.takes_memory);
            self.land(placement, (&moving.to, takes_memory), moving.memory_mb, now);
        }
        moving.phase = next;
        moving.changed_at = now;
        if event == MoveEvent::Cancel {
            moving.why = why.map(without_nul);
        }
        Ok(true)
    }

    /// `TellsOfMoves::cancel_telling`, its word written as `step` writes it.
    fn called_off(
        &self,
        id: &MoveId,
        now: Timestamp,
        why: Option<&str>,
        (activity, frees, stays): (&MemoryActivity, &Word, &Word),
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let mut moves = lock(&self.3);
        let mut drained_by = lock(&self.22);
        let Some(moving) = moves.get_mut(id) else { return Ok(false) };
        let Some(next) = moving.phase.after(MoveEvent::Cancel) else { return Ok(false) };
        let stops = match moving.cause {
            MoveCause::Memory => false,
            MoveCause::Autoscaler => drained_by.get(&moving.from) != Some(&MoveCause::Drain),
            MoveCause::Drain => true,
        };
        let freed = servers.get_mut(&moving.from).filter(|s| stops && s.standing == Standing::Draining);
        let word = if freed.is_some() { frees } else { stays };
        activity.say(word).map_err(ServerStoreError::Unavailable)?;
        if let Some(server) = freed {
            server.standing = Standing::Active;
            drained_by.remove(&moving.from);
        }
        moving.phase = next;
        moving.changed_at = now;
        moving.why = why.map(without_nul);
        Ok(true)
    }

    /// `MoveStore::lead`, with `told` in the same step, as `step` writes it.
    pub(super) fn led(
        &self,
        id: &MoveId,
        at: Timestamp,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        if self.14.load(Ordering::SeqCst) {
            return Err(ServerStoreError::Unavailable("it does not answer".to_owned()));
        }
        let mut moves = lock(&self.3);
        let Some(moving) = moves.get_mut(id).filter(|m| m.waits_to_be_led()) else { return Ok(false) };
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        moving.led_at = Some(at);
        Ok(true)
    }

    /// `MoveStore::fail_over`, with `told` in the same step, as `step` writes it.
    pub(super) fn failed_over(
        &self,
        FailedApp { app, to, memory_mb, cutoff, now, why }: FailedApp<'_>,
        told: Option<FailoverTold<'_>>,
    ) -> Result<bool, ServerStoreError> {
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let mut moves = lock(&self.3);
        let mut spreads = lock(&self.7);
        let failed =
            servers.get(&app.server).filter(|s| s.standing != Standing::Retired && s.last_seen <= cutoff);
        let target = servers.get(to).filter(|s| s.standing == Standing::Active && s.last_seen > cutoff);
        let (Some(failed), Some(target)) = (failed, target) else { return Ok(false) };
        let own = (app.environment == EnvTarget::Production).then(|| (app.project.clone(), to.clone()));
        let spread_there = own.as_ref().and_then(|own| spreads.get(own)).map(|s| s.phase);
        if spread_there.is_some_and(|phase| phase != SpreadPhase::Serving) {
            return Ok(false);
        }
        // The spread that becomes its home holds the app's memory there already.
        let its = own.as_ref().and_then(|own| spreads.get(own)).map_or(0, |s| s.memory_mb);
        let held = taken(to, &placements, &moves, &spreads, &lock(&self.25)).saturating_sub(its);
        let moving = moves.values().any(|m| m.phase.holds_room() && m.of(app));
        let Some(placement) = placements.values_mut().find(|p| {
            let same = p.project == app.project && p.environment == app.environment;
            same && p.server == app.server && p.memory_mb == app.memory_mb
        }) else {
            return Ok(false);
        };
        if target.team != failed.team || moving || !fits(target, held, memory_mb) {
            return Ok(false);
        }
        let caught = moves.values_mut().filter(|m| m.of(app) && m.to == app.server);
        let ended: Vec<_> =
            caught.filter_map(|m| m.phase.after(MoveEvent::Fail).map(|next| (m, next))).collect();
        if let Some((activity, word, stopped)) = told {
            let known = |id: &MoveId| stopped.filter(|(known, _)| *known == id).map(|(_, word)| word);
            let Some(mut words) = ended.iter().map(|(m, _)| known(&m.id)).collect::<Option<Vec<_>>>() else {
                return Ok(false);
            };
            words.push(word);
            let words: Vec<Word> = words.into_iter().cloned().collect();
            activity.say_all(&words).map_err(ServerStoreError::Unavailable)?;
        }
        self.land(placement, (to, target.takes_memory), memory_mb, now);
        if let Some(own) = own {
            spreads.remove(&own);
        }
        for (moving, next) in ended {
            moving.phase = next;
            moving.changed_at = now;
            moving.why = Some(without_nul(why));
        }
        Ok(true)
    }
}

impl TellsOfMoves<MemoryActivity> for MemoryServers {
    async fn book_telling(
        &self,
        activity: &MemoryActivity,
        booking: Move,
        only: OnlyWhile<'_>,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.book_if(booking, only, Some((activity, word)))
    }

    async fn advance_telling(
        &self,
        activity: &MemoryActivity,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.step(id, event, now, why, Some((activity, word)))
    }

    async fn cancel_telling(
        &self,
        activity: &MemoryActivity,
        id: &MoveId,
        now: Timestamp,
        why: Option<&str>,
        frees: &Word,
        stays: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.called_off(id, now, why, (activity, frees, stays))
    }

    async fn lead_telling(
        &self,
        activity: &MemoryActivity,
        id: &MoveId,
        at: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.led(id, at, Some((activity, word)))
    }

    async fn fail_over_telling(
        &self,
        activity: &MemoryActivity,
        failed: FailedApp<'_>,
        word: &Word,
        stopped: Option<(&MoveId, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        self.failed_over(failed, Some((activity, word, stopped)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::tells_of_moves_contract!(((MemoryServers::default(), MemoryActivity::default()), ()));
}

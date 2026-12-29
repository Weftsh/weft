//! A spread begun or ended in memory, and a failed server's dropped, with the words that tell of them or without: the
//! words written in the activity log under its lock while the spreads are held, so that all is made or nothing
//! (`specs/tla/StepTold.tla`).

use std::collections::BTreeMap;

use weft_domain::moves::busy;
use weft_domain::{
    EnvTarget, Move, Need, ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, Standing, Timestamp,
};
use weft_ports::{ServerStoreError, TellsOfSpreads, Word};

use crate::room::{fits, taken};
use crate::spreads::oldest_first;
use crate::{MemoryActivity, MemoryServers, lock};

/// The log to tell in, the word of a spread that is gone at once and that of one that leaves.
type EndTold<'a> = (&'a MemoryActivity, &'a Word, &'a Word);

impl MemoryServers {
    /// `SpreadStore::spread`, with `told` in the same step. The word is written once the spread is sure to start and
    /// before it does: one that cannot be written leaves all as it was.
    pub(crate) fn begun(
        &self,
        spread: Spread,
        cutoff: Timestamp,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        let deleted = lock(&self.12);
        if deleted.contains(&spread.project) {
            return Ok(false);
        }
        let servers = lock(&self.0);
        let placements = lock(&self.2);
        let moves = lock(&self.3);
        let mut spreads = lock(&self.7);
        let home = placements
            .values()
            .find(|p| p.project == spread.project && p.environment == EnvTarget::Production);
        let Some(home) = home.filter(|home| home.server != spread.server) else { return Ok(false) };
        let ours = |id: &ServerId| servers.get(id).filter(|s| s.team == spread.team);
        let target = ours(&spread.server).filter(|s| s.standing == Standing::Active && s.last_seen > cutoff);
        let (Some(target), Some(_)) = (target, ours(&home.server)) else { return Ok(false) };
        let moving: Vec<Move> = moves.values().cloned().collect();
        let app_moving = moving.iter().any(|m| m.phase.in_flight() && m.of(home));
        let key = (spread.project.clone(), spread.server.clone());
        if app_moving || busy(&spread.server, &moving) || spreads.contains_key(&key) {
            return Ok(false);
        }
        let need = Need::running_with(home.environment, home.memory_mb).never_less(target.takes_memory);
        let there = taken(&spread.server, &placements, &moves, &spreads, &lock(&self.25));
        let Some(memory_mb) = need.filter(|needed| fits(target, there, *needed)) else { return Ok(false) };
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        let started = Spread { memory_mb, phase: SpreadPhase::Starting, left_at: None, ..spread };
        spreads.insert(key, started);
        Ok(true)
    }

    /// `SpreadStore::advance_spread`, with the one of `told` that holds in the same step, as `begun` writes it: the phase
    /// the spread went to, or `None` where it took no step.
    pub(crate) fn advanced(
        &self,
        project: &ProjectId,
        server: &ServerId,
        event: SpreadEvent,
        told: Option<EndTold<'_>>,
    ) -> Result<Option<SpreadPhase>, ServerStoreError> {
        let mut spreads = lock(&self.7);
        let key = (project.clone(), server.clone());
        let Some(spread) = spreads.get_mut(&key) else { return Ok(None) };
        if !matches!(event, SpreadEvent::Serve | SpreadEvent::End | SpreadEvent::Gone)
            || (event == SpreadEvent::Gone && spread.left_at.is_none())
        {
            return Ok(None);
        }
        let Some(next) = spread.phase.after(event) else { return Ok(None) };
        if let Some((activity, gone, leaves)) = told {
            let word = if next == SpreadPhase::None { gone } else { leaves };
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        if next == SpreadPhase::None {
            spreads.remove(&key);
        } else {
            spread.phase = next;
            spread.left_at = None;
        }
        Ok(Some(next))
    }

    /// `SpreadStore::drop_on`; with `told`, of the projects that have a word alone and each told of in the same step. The
    /// words are written before any spread is ended: one that cannot be written leaves all as it was.
    pub(crate) fn dropped(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
        told: Option<(&MemoryActivity, &BTreeMap<ProjectId, Word>)>,
    ) -> Result<Vec<Spread>, ServerStoreError> {
        let servers = lock(&self.0);
        let mut spreads = lock(&self.7);
        if servers.get(server).is_none_or(|s| s.last_seen > cutoff) {
            return Ok(Vec::new());
        }
        let goes = |spread: &Spread| {
            &spread.server == server && told.is_none_or(|(_, words)| words.contains_key(&spread.project))
        };
        let ended = oldest_first(&spreads, goes);
        if let Some((activity, words)) = told {
            let words: Vec<Word> = ended.iter().filter_map(|s| words.get(&s.project)).cloned().collect();
            activity.say_all(&words).map_err(ServerStoreError::Unavailable)?;
        }
        spreads.retain(|_, spread| !goes(spread));
        Ok(ended)
    }
}

impl TellsOfSpreads<MemoryActivity> for MemoryServers {
    async fn drop_on_telling(
        &self,
        activity: &MemoryActivity,
        server: &ServerId,
        cutoff: Timestamp,
        words: &BTreeMap<ProjectId, Word>,
    ) -> Result<Vec<Spread>, ServerStoreError> {
        self.dropped(server, cutoff, Some((activity, words)))
    }

    async fn spread_telling(
        &self,
        activity: &MemoryActivity,
        spread: Spread,
        cutoff: Timestamp,
        word: &Word,
    ) -> Result<bool, ServerStoreError> {
        self.begun(spread, cutoff, Some((activity, word)))
    }

    async fn end_telling(
        &self,
        activity: &MemoryActivity,
        project: &ProjectId,
        server: &ServerId,
        gone: &Word,
        leaves: &Word,
    ) -> Result<Option<SpreadPhase>, ServerStoreError> {
        self.advanced(project, server, SpreadEvent::End, Some((activity, gone, leaves)))
    }
}

//! A failed server's spreads dropped in memory, with the words that tell of them or without: the words written in the
//! activity log under its lock while the spreads are held, so that all is made or nothing (`specs/tla/StepTold.tla`).

use std::collections::BTreeMap;

use weft_domain::{ProjectId, ServerId, Spread, Timestamp};
use weft_ports::{ServerStoreError, TellsOfSpreads, Word};

use crate::spreads::oldest_first;
use crate::{MemoryActivity, MemoryServers, lock};

impl MemoryServers {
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
}

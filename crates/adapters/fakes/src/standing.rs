//! How a server stands, and who drains it, in `MemoryServers`: changed under the locks a move's booking takes
//! (`crate::moves`), so none is booked in between.

use weft_domain::{MoveCause, ServerId, Standing};
use weft_ports::{ServerStoreError, Word};

use crate::servers::MemoryServers;
use crate::{MemoryActivity, lock};

impl MemoryServers {
    /// `ServerStore::stand`, with `told` in the same step: the word is written once the server is sure to stand as `to`
    /// and before anything is changed, so one that cannot be written leaves all as it was.
    pub(crate) fn stands(
        &self,
        server: &ServerId,
        from: Standing,
        to: Standing,
        autoscaler: bool,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, ServerStoreError> {
        let mut servers = lock(&self.0);
        let moves = lock(&self.3);
        let mut spreads = lock(&self.7);
        let services = lock(&self.25);
        let mut drained_by = lock(&self.22);
        let Some(team) = servers.get(server).map(|s| s.team.clone()) else { return Ok(false) };
        let autoscaler_may = if to == Standing::Draining {
            let other = |s: &weft_domain::ServerRecord| {
                &s.id != server && s.team == team && s.standing == Standing::Active
            };
            let leaves_for_memory = moves
                .values()
                .any(|m| m.cause == MoveCause::Memory && &m.from == server && m.phase.under_way());
            let served = services.values().any(|s| s.server.as_ref() == Some(server));
            servers.values().any(other) && !leaves_for_memory && !served
        } else {
            drained_by.get(server) != Some(&MoveCause::Drain)
        };
        let Some(record) = servers.get_mut(server) else { return Ok(false) };
        if record.standing != from || (autoscaler && !autoscaler_may) {
            return Ok(false);
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(ServerStoreError::Unavailable)?;
        }
        record.standing = to;
        if to == Standing::Draining {
            let by = if autoscaler { MoveCause::Autoscaler } else { MoveCause::Drain };
            drained_by.insert(server.clone(), by);
        } else {
            drained_by.remove(server);
        }
        if from == Standing::Active && to == Standing::Draining {
            crate::spreads::drain(&mut spreads, server);
        }
        Ok(true)
    }

    /// Whoever drains a server is recorded nowhere, as where an older control plane began its drain.
    pub fn forget_who_drains(&self) {
        lock(&self.22).clear();
    }
}

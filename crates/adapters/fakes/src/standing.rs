//! How a server stands, and who drains it, in `MemoryServers`: changed under the locks a move's booking takes
//! (`crate::moves`), so none is booked in between.

use weft_domain::{MoveCause, ServerId, Standing};

use crate::lock;
use crate::servers::MemoryServers;

impl MemoryServers {
    /// `ServerStore::stand`.
    pub(crate) fn stands(&self, server: &ServerId, from: Standing, to: Standing, autoscaler: bool) -> bool {
        let mut servers = lock(&self.0);
        let moves = lock(&self.3);
        let mut spreads = lock(&self.7);
        let mut drained_by = lock(&self.22);
        let Some(team) = servers.get(server).map(|s| s.team.clone()) else { return false };
        let autoscaler_may = if to == Standing::Draining {
            let other = |s: &weft_domain::ServerRecord| {
                &s.id != server && s.team == team && s.standing == Standing::Active
            };
            let leaves_for_memory = moves
                .values()
                .any(|m| m.cause == MoveCause::Memory && &m.from == server && m.phase.under_way());
            servers.values().any(other) && !leaves_for_memory
        } else {
            drained_by.get(server) != Some(&MoveCause::Drain)
        };
        let Some(record) = servers.get_mut(server) else { return false };
        if record.standing != from || (autoscaler && !autoscaler_may) {
            return false;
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
        true
    }

    /// Whoever drains a server is recorded nowhere, as where an older control plane began its drain.
    pub fn forget_who_drains(&self) {
        lock(&self.22).clear();
    }
}

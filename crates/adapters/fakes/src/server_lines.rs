//! Which servers Weft's own lines may be taken from, in memory. As on Postgres, `switch` alone writes it, and both leave
//! out retired servers themselves.

use std::collections::BTreeSet;
use std::sync::Mutex;

use weft_domain::{ServerId, Standing, TeamId};

use crate::{MemoryServers, lock};

/// The servers switched on, taken after the servers' lock.
pub(crate) type Switched = Mutex<BTreeSet<ServerId>>;

pub(crate) fn switch(store: &MemoryServers, team: &TeamId, server: &ServerId, on: bool) -> bool {
    let servers = lock(&store.0);
    if !servers.get(server).is_some_and(|s| &s.team == team && s.standing != Standing::Retired) {
        return false;
    }
    let mut switched = lock(&store.16);
    if on {
        switched.insert(server.clone());
    } else {
        switched.remove(server);
    }
    true
}

pub(crate) fn on(store: &MemoryServers, team: &TeamId) -> BTreeSet<ServerId> {
    let servers = lock(&store.0);
    let switched = lock(&store.16);
    servers
        .values()
        .filter(|s| &s.team == team && s.standing != Standing::Retired && switched.contains(&s.id))
        .map(|s| s.id.clone())
        .collect()
}

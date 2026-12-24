//! Whether a drain that a person starts would empty a server of the pool, and what is in its way if not: asked before
//! the words of `super` name `weft servers drain` (decision 0254). It places the server's apps one
//! after another, in the order and with the very `place` the drain does, each beside those that went before it.

use crate::autoscale::{Pool, PoolServer, PoolState};
use crate::autoscale_load::{AppLoad, PassedOver};
use crate::env::EnvTarget;
use crate::ids::ServerId;
use crate::placement::{Need, NoPlacement, ServerCapacity, place};

/// What a drain of a server would meet before the server is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InTheWay<'a> {
    /// No other server takes an app of this environment.
    Labels(EnvTarget),
    /// The others take its apps, and have not the room for them all.
    Room,
    /// An app would go to this server, whose processor is known to be of another kind: a person's drain takes it there
    /// all the same, and its build may not run (decision 0094).
    Processors(ServerId),
    /// No other server is known to have this app's build (decision 0096).
    Folder(&'a AppLoad),
}

/// The first thing in the way of draining `from`; `None` where the drain empties it. Its spreads end there, so they are
/// asked nothing.
pub(super) fn in_the_way<'a>(pool: &Pool, from: &'a PoolServer) -> Option<InTheWay<'a>> {
    let others = || pool.servers.iter().filter(|s| s.id != from.id);
    let mut room: Vec<ServerCapacity> = others().map(capacity).collect();
    for app in from.load.apps.iter().filter(|app| !app.spread) {
        if app.passed_over == Some(PassedOver::Folder) {
            return Some(InTheWay::Folder(app));
        }
        let need = Need::set_aside(app.environment, app.memory_mb);
        // The store refuses a move onto a server with a spread of it, in whichever phase (decision 0178).
        let spread_on = |id: &ServerId| {
            app.environment == EnvTarget::Production
                && pool.spreads.iter().any(|s| s.project == app.project && &s.server == id)
        };
        let may: Vec<ServerCapacity> =
            room.iter().filter(|c| c.online && !spread_on(&c.id)).cloned().collect();
        let to = match place(&need, &may) {
            Ok(to) => to,
            Err(NoPlacement::NotEnoughMemory { .. }) => return Some(InTheWay::Room),
            // A server that takes it but runs a spread of it is no label's fault.
            Err(_) if room.iter().any(|c| c.online && c.labels.contains(&need.label)) => {
                return Some(InTheWay::Room);
            }
            Err(_) => return Some(InTheWay::Labels(app.environment)),
        };
        if others().any(|s| s.id == to && !s.runs_builds_of(from)) {
            return Some(InTheWay::Processors(to));
        }
        for taken in room.iter_mut().filter(|c| c.id == to) {
            taken.memory_reserved_mb = taken.memory_reserved_mb.saturating_add(app.memory_mb);
        }
    }
    None
}

fn capacity(server: &PoolServer) -> ServerCapacity {
    ServerCapacity {
        id: server.id.clone(),
        labels: server.labels.clone(),
        online: server.state == PoolState::Active,
        memory_total_mb: server.memory_total_mb,
        memory_reserved_mb: server.memory_reserved_mb,
        // Decides nothing here: `Need::set_aside` asks for the same on every server.
        takes_memory: false,
    }
}

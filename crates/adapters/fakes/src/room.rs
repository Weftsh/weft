//! What is taken on a server, as a placement, a booking, a spread and a failover judge it in `MemoryServers`.

use std::collections::BTreeMap;

use weft_domain::{Move, MoveId, Placement, ServerId, ServerRecord};

use crate::spreads::Spreads;

/// The megabytes taken on `server`: by the apps placed on it, the moves that hold room on it and the spreads on it.
pub(crate) fn taken<K>(
    server: &ServerId,
    placements: &BTreeMap<K, Placement>,
    moves: &BTreeMap<MoveId, Move>,
    spreads: &Spreads,
) -> u64 {
    let placed = placements.values().filter(|p| &p.server == server).map(|p| p.memory_mb);
    let booked = moves.values().filter(|m| m.phase.holds_room() && &m.to == server).map(|m| m.memory_mb);
    let spread = spreads.values().filter(|s| &s.server == server).map(|s| s.memory_mb);
    placed.chain(booked).chain(spread).fold(0, u64::saturating_add)
}

/// Whether `server` has room for `memory_mb` beside what is `taken`: any room while its agent has not said its memory.
pub(crate) fn fits(server: &ServerRecord, taken: u64, memory_mb: u64) -> bool {
    server.memory_mb.is_none_or(|total| taken.saturating_add(memory_mb) <= total)
}

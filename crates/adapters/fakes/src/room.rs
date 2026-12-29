//! What is taken on a server, as a placement, a booking, a spread and a failover judge it in `MemoryServers`, and a new
//! marketplace service in `MemoryMarketplace`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use weft_domain::marketplace::{MarketplaceName, MarketplaceService};
use weft_domain::{Move, MoveId, Placement, ProjectId, ServerId, ServerRecord, Standing, TeamId};
use weft_ports::MarketplaceStoreError;

use crate::marketplace_gone::Gone;
use crate::spreads::Spreads;
use crate::{MemoryServers, lock};

/// Every team's marketplace services. The marketplace writes them, and the servers count what they hold: one database in
/// Postgres.
pub(crate) type Services = BTreeMap<(TeamId, MarketplaceName), MarketplaceService>;

/// The megabytes taken on `server`: by the apps placed on it, the moves that hold room on it, the spreads on it and the
/// marketplace services on it.
pub(crate) fn taken<K>(
    server: &ServerId,
    placements: &BTreeMap<K, Placement>,
    moves: &BTreeMap<MoveId, Move>,
    spreads: &Spreads,
    services: &Services,
) -> u64 {
    let placed = placements.values().filter(|p| &p.server == server).map(|p| p.memory_mb);
    let booked = moves.values().filter(|m| m.phase.holds_room() && &m.to == server).map(|m| m.memory_mb);
    let spread = spreads.values().filter(|s| &s.server == server).map(|s| s.memory_mb);
    let served = services_hold(server, services);
    placed.chain(booked).chain(spread).fold(served, u64::saturating_add)
}

/// The megabytes the marketplace services on `server` hold.
fn services_hold(server: &ServerId, services: &Services) -> u64 {
    let there = services.values().filter(|s| s.server.as_ref() == Some(server));
    there.filter_map(|s| s.memory_mb).fold(0, u64::saturating_add)
}

/// `record` as a reader gets it: with what the `services` on its server hold.
pub(crate) fn with_services(record: &ServerRecord, services: &Services) -> ServerRecord {
    ServerRecord { services_mb: services_hold(&record.id, services), ..record.clone() }
}

/// Whether `server` has room for `memory_mb` beside what is `taken`: any room while its agent has not said its memory.
pub(crate) fn fits(server: &ServerRecord, taken: u64, memory_mb: u64) -> bool {
    server.memory_mb.is_none_or(|total| taken.saturating_add(memory_mb) <= total)
}

/// What a server's room is judged by, shared with the `MemoryServers` it is of. Taken in the order of the fields, and before
/// anything of the marketplace's own.
#[derive(Debug, Clone)]
pub(crate) struct Room {
    pub(crate) servers: Arc<Mutex<BTreeMap<ServerId, ServerRecord>>>,
    placements: Arc<Mutex<BTreeMap<(ProjectId, &'static str), Placement>>>,
    moves: Arc<Mutex<BTreeMap<MoveId, Move>>>,
    spreads: Arc<Mutex<Spreads>>,
    pub(crate) services: Arc<Mutex<Services>>,
    pub(crate) gone: Arc<Mutex<Gone>>,
}

impl Room {
    pub(crate) fn of(servers: &MemoryServers) -> Self {
        Self {
            servers: Arc::clone(&servers.0),
            placements: Arc::clone(&servers.2),
            moves: Arc::clone(&servers.3),
            spreads: Arc::clone(&servers.7),
            services: Arc::clone(&servers.25),
            gone: Arc::clone(&servers.26),
        }
    }

    /// Does `write` where the server `service` is given takes it, or says why not, with all that is taken there held until it
    /// is done. Another team's server is as one there is not. `known` says first what the team has already.
    pub(crate) fn hold(
        &self,
        service: MarketplaceService,
        known: impl FnOnce(&Services) -> Result<(), MarketplaceStoreError>,
        write: impl FnOnce(&mut Services, MarketplaceService),
    ) -> Result<(), MarketplaceStoreError> {
        let servers = lock(&self.servers);
        let (placements, moves, spreads) = (lock(&self.placements), lock(&self.moves), lock(&self.spreads));
        let mut services = lock(&self.services);
        known(&services)?;
        if let Some(on) = &service.server {
            let server = servers.get(on).filter(|s| s.team == service.team);
            let server = server.ok_or(MarketplaceStoreError::NoServer)?;
            if server.standing != Standing::Active {
                return Err(MarketplaceStoreError::ServerStands(server.standing));
            }
            if !server.runs_services {
                return Err(MarketplaceStoreError::RunsNoServices);
            }
            let there = taken(on, &placements, &moves, &spreads, &services);
            if service.memory_mb.is_some_and(|mb| !fits(server, there, mb)) {
                return Err(MarketplaceStoreError::NoRoom);
            }
        }
        write(&mut services, service);
        Ok(())
    }
}

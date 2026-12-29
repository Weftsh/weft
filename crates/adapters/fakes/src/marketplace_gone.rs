//! In-memory `GoneServices` (decision 2051): what each server still has to remove of the services that were deleted.

use std::collections::BTreeMap;

use weft_domain::marketplace::MarketplaceService;
use weft_domain::{ServerId, ServerRecord, ServiceId, Standing, TeamId};
use weft_ports::{GoneServices, MarketplaceStoreError};

use crate::{MemoryMarketplace, lock};

/// The team and the server of each service that was deleted. The marketplace writes them, and a server's retirement forgets
/// its own: one database in Postgres.
pub(crate) type Gone = BTreeMap<ServiceId, (TeamId, ServerId)>;

/// Remembers `service` for its server, unless it has none, or one that is retired.
pub(crate) fn remember(
    gone: &mut Gone,
    servers: &BTreeMap<ServerId, ServerRecord>,
    service: &MarketplaceService,
) {
    let server = service.server.as_ref().and_then(|server| servers.get(server));
    if let Some(server) = server.filter(|s| s.team == service.team && s.standing != Standing::Retired) {
        gone.insert(service.id.clone(), (service.team.clone(), server.id.clone()));
    }
}

impl GoneServices for MemoryMarketplace {
    async fn to_remove(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<Vec<ServiceId>, MarketplaceStoreError> {
        let gone = lock(&self.room.gone);
        let theirs = gone.iter().filter(|(_, (of, on))| (of, on) == (team, server));
        Ok(theirs.map(|(service, _)| service.clone()).collect())
    }

    async fn removed(
        &self,
        team: &TeamId,
        server: &ServerId,
        service: &ServiceId,
    ) -> Result<bool, MarketplaceStoreError> {
        let mut gone = lock(&self.room.gone);
        let theirs = gone.get(service).is_some_and(|(of, on)| (of, on) == (team, server));
        Ok(theirs && gone.remove(service).is_some())
    }
}

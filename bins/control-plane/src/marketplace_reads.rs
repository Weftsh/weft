//! Reading all that `marketplace.list` shows of a team (decision 0265): in Postgres in one statement, in memory store by
//! store.

use weft_adapter_postgres::MarketplaceList;
use weft_domain::{TeamId, Timestamp};
use weft_ports::{MarketplaceStore, ProjectStore, ServerStore};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadMarketplace: Sized {
    /// What `team`'s list of services is made of, as they stand at `now`.
    fn marketplace_list(
        state: &AppState<Self>,
        team: &TeamId,
        now: Timestamp,
    ) -> impl Future<Output = Result<MarketplaceList, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadMarketplace for Postgres {
    async fn marketplace_list(
        state: &AppState<Self>,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<MarketplaceList, String> {
        state.marketplace.marketplace_list(team, now).await.map_err(said)
    }
}

impl ReadMarketplace for InMemory {
    async fn marketplace_list(
        state: &AppState<Self>,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<MarketplaceList, String> {
        let mut services = state.marketplace.of_team(team).await.map_err(said)?;
        for service in &mut services {
            service.settle(now);
        }
        let servers = state.servers.list(team).await.map_err(said)?;
        Ok(MarketplaceList {
            services: services.into_iter().map(Into::into).collect(),
            projects: state.projects.list(team).await.map_err(said)?,
            backed: state.marketplace.backups_to(team).await.map_err(said)?,
            bucket: state.storage(team).connection().await.map_err(said)?.map(|its| its.place),
            called: servers.into_iter().map(|server| (server.id, server.last_seen)).collect(),
        })
    }
}

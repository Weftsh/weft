//! What a server is to run of its team's services, and what it says of them (decision 2051; `specs/tla/ServiceRuns.tla`).

use std::collections::BTreeMap;
use std::fmt;

use weft_domain::marketplace::{
    MarketplaceService, RuntimeSpec, ServiceChange, VariableValue, catalog_entry,
};
use weft_domain::{ServerId, ServiceId, TeamId};
use weft_ports::{GoneServices, MarketplaceStoreError, Sealer};

use super::{Marketplace, MarketplaceError, password_context};

/// All that one server has to do with.
#[derive(Debug, Default)]
pub struct ServerServices {
    pub to_run: Vec<ServiceToRun>,
    /// Those that were deleted, which it is to remove.
    pub deleted: Vec<ServiceId>,
}

/// One service, with its password.
pub struct ServiceToRun {
    pub service: MarketplaceService,
    /// How its template runs it: `None` where the catalog says that no more.
    pub runtime: Option<&'static RuntimeSpec>,
    /// `None` where it does not open.
    password: Option<String>,
}

/// Without its password.
impl fmt::Debug for ServiceToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceToRun")
            .field("service", &self.service)
            .field("cannot_start", &self.cannot_start())
            .finish_non_exhaustive()
    }
}

impl ServiceToRun {
    /// Why no server can start it now.
    pub fn cannot_start(&self) -> Option<&'static str> {
        match (self.runtime, &self.password) {
            (None, _) => Some("Weft's catalog no longer says how it is run"),
            (_, None) => Some("its password no longer opens"),
            _ => None,
        }
    }

    /// Its container's variables, its password among them; none where it cannot start.
    pub fn variables(&self) -> BTreeMap<String, String> {
        let (Some(runtime), Some(password)) = (self.runtime, &self.password) else { return BTreeMap::new() };
        let value = |value| match value {
            VariableValue::Text(text) => text.to_owned(),
            VariableValue::Password => password.clone(),
        };
        runtime.variables.iter().map(|variable| (variable.name.to_owned(), value(variable.value))).collect()
    }
}

/// A server's word on one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaidOfService {
    Stands(ServiceChange),
    /// Neither its container nor its data is there any more.
    Removed,
}

impl<M, P, E, X, C, I, T> Marketplace<'_, M, P, E, X, C, I, T>
where
    M: GoneServices,
    X: Sealer + ?Sized,
    C: ?Sized,
    I: ?Sized,
    T: ?Sized,
{
    /// The services `server` is to run, and those it is to remove. What was deleted is read first: one deleted between the
    /// two reads is then in neither list, and the next answer has it. In both, it would be made again once it was removed
    /// (`must-fail-order`).
    pub async fn on_server(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<ServerServices, MarketplaceError> {
        let deleted = self.services.to_remove(team, server).await?;
        let theirs = self.services.of_team(team).await?;
        let its_own = theirs.into_iter().filter(|service| service.server.as_ref() == Some(server));
        Ok(ServerServices { to_run: its_own.map(|service| self.to_run(service)).collect(), deleted })
    }

    fn to_run(&self, service: MarketplaceService) -> ServiceToRun {
        let runtime = catalog_entry(&service.template).and_then(|entry| entry.runtime.as_ref());
        let password = self.sealer.open(&service.sealed_password, &password_context(&service.id)).ok();
        ServiceToRun { service, runtime, password }
    }

    /// Keeps what `server` says of its own services, and answers how many of `words` are on one it has or has to remove. The
    /// rest change nothing, nor does a step that `TRANSITIONS` does not let happen now. The store decides, one word at a
    /// time; what is read first only spares it the words that change nothing, which are most: a server says all of them
    /// again each minute.
    pub async fn heard(
        &self,
        team: &TeamId,
        server: &ServerId,
        words: BTreeMap<ServiceId, SaidOfService>,
    ) -> Result<usize, MarketplaceError> {
        let mut services = self.services.of_team(team).await?;
        services.retain(|service| service.server.as_ref() == Some(server));
        let removed = words.values().any(|word| *word == SaidOfService::Removed);
        let deleted = if removed { self.services.to_remove(team, server).await? } else { Vec::new() };
        let mut its_own = 0;
        for (id, word) in words {
            match word {
                SaidOfService::Removed if deleted.contains(&id) => {
                    self.services.removed(team, server, &id).await?;
                }
                SaidOfService::Stands(change) => {
                    let Some(service) = services.iter().find(|service| service.id == id) else { continue };
                    if is_news(service, server, &change) {
                        match self.services.change(team, &id, server, change).await {
                            Ok(_) | Err(MarketplaceStoreError::NotNow(_)) => {}
                            Err(error) => return Err(error.into()),
                        }
                    }
                }
                SaidOfService::Removed => continue,
            }
            its_own += 1;
        }
        Ok(its_own)
    }
}

fn is_news(service: &MarketplaceService, server: &ServerId, change: &ServiceChange) -> bool {
    let mut after = service.clone();
    after.apply(server, change.clone()).is_ok() && after != *service
}

#[cfg(test)]
#[path = "marketplace_running_tests.rs"]
mod tests;

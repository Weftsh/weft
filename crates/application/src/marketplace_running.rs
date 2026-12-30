//! What a server is to run of its team's services, and what it says of them (decision 2051; `specs/tla/ServiceRuns.tla`).

use std::collections::BTreeMap;
use std::fmt;

use weft_domain::marketplace::{
    MarketplaceService, RuntimeSpec, ServiceChange, VariableValue, WorkEnd, catalog_entry,
};
use weft_domain::{ServerId, ServiceId, ServiceWorkId, TeamId};
use weft_ports::{Clock, Finished, GoneServices, MarketplaceStoreError, ProjectStore, Sealer, StorageStore};

use super::marketplace_deleting::let_go;
use super::{GoneByItsLast, Marketplace, MarketplaceError, WorkToRun, password_context, unavailable};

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
    /// The backup or restore in hand.
    pub work: Option<WorkToRun>,
    /// `None` where it does not open.
    password: Option<String>,
}

/// Without its password and its bucket's key.
impl fmt::Debug for ServiceToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceToRun")
            .field("service", &self.service)
            .field("work", &self.work)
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

/// All that a server says of one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordOnService {
    pub stands: Option<SaidOfService>,
    /// The last backup or restore that ended there, said again with every word.
    pub ended: Option<(ServiceWorkId, WorkEnd)>,
}

/// How a server says that one service stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaidOfService {
    Stands(ServiceChange),
    /// Neither its container nor its data is there any more.
    Removed,
}

impl<M, P, E, S, B, X, C, I, T> Marketplace<'_, M, P, E, S, B, X, C, I, T>
where
    M: GoneServices,
    P: ProjectStore,
    B: StorageStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: ?Sized,
    T: ?Sized,
{
    /// The services `server` is to run, and those it is to remove. What was deleted is read first: one deleted between the
    /// two reads is then in neither list, and the next answer has it. In both, it would be made again once it was removed
    /// (`must-fail-order`). Work in hand that cannot be handed out ends here (`work_to_run`).
    pub async fn on_server(
        &self,
        team: &TeamId,
        server: &ServerId,
    ) -> Result<ServerServices, MarketplaceError> {
        let deleted = self.services.to_remove(team, server).await?;
        let theirs = self.services.of_team(team).await?;
        let mut to_run = Vec::new();
        for service in theirs.into_iter().filter(|service| service.server.as_ref() == Some(server)) {
            let work = self.work_to_run(&service).await?;
            to_run.push(self.to_run(service, work));
        }
        Ok(ServerServices { to_run, deleted })
    }

    fn to_run(&self, service: MarketplaceService, work: Option<WorkToRun>) -> ServiceToRun {
        let runtime = catalog_entry(&service.template).and_then(|entry| entry.runtime.as_ref());
        let password = self.sealer.open(&service.sealed_password, &password_context(&service.id)).ok();
        ServiceToRun { service, runtime, work, password }
    }

    /// Keeps what `server` says of its own services, and answers how many of `words` are on one it has or has to remove, and whether
    /// they changed where one stands. The rest change nothing, nor does a step that `TRANSITIONS` does not let happen now. The store decides, one word at a
    /// time; what is read first only spares it the words that change nothing, which are most: a server says all of them
    /// again each minute. How work ended comes before how the service stands, which counts once nothing is in hand.
    ///
    /// The word that a last backup is complete deletes its service. `gone` is then given it at once, if its projects are to be
    /// deployed again: nobody hears that word twice, so it must not be lost where a later word fails.
    pub async fn heard(
        &self,
        team: &TeamId,
        server: &ServerId,
        words: BTreeMap<ServiceId, WordOnService>,
        gone: &(dyn Fn(GoneByItsLast) + Send + Sync),
    ) -> Result<HeardOfServices, MarketplaceError> {
        let mut services = self.services.of_team(team).await?;
        services.retain(|service| service.server.as_ref() == Some(server));
        let removed = words.values().any(|word| word.stands == Some(SaidOfService::Removed));
        let deleted = if removed { self.services.to_remove(team, server).await? } else { Vec::new() };
        let mut said = HeardOfServices::default();
        for (id, word) in words {
            if word.stands == Some(SaidOfService::Removed) {
                if deleted.contains(&id) {
                    said.changed |= self.services.removed(team, server, &id).await?;
                    said.its_own += 1;
                }
                continue;
            }
            let Some(service) = services.iter_mut().find(|service| service.id == id) else { continue };
            said.its_own += 1;
            let in_hand = service.work.as_ref();
            if let Some((work, end)) = word.ended
                && let Some(in_hand) = in_hand.filter(|in_hand| in_hand.id == work)
            {
                // Before its end is kept: were they not read after it, nobody would deploy them again.
                let projects = match in_hand.last {
                    Some(_) => self.projects.list(team).await.map_err(unavailable)?,
                    None => Vec::new(),
                };
                let ended = self.work_ended(team, service.name.as_str(), &work, end).await?;
                said.changed |= ended.is_some();
                match ended {
                    Some(Finished::There(after)) => *service = *after,
                    // What its server says of it besides is on nothing any more.
                    Some(Finished::Deleted { taken, deletion }) => {
                        if deletion.redeploy {
                            let service = service.name.to_string();
                            gone(GoneByItsLast { service, projects: let_go(projects, taken) });
                        }
                        continue;
                    }
                    None => {}
                }
            }
            if let Some(SaidOfService::Stands(change)) = word.stands
                && is_news(service, server, &change)
            {
                match self.services.change(team, &id, server, change).await {
                    Ok(after) => said.changed |= after.is_some_and(|after| after.status != service.status),
                    Err(MarketplaceStoreError::NotNow(_)) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(said)
    }
}

/// What a server's words came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeardOfServices {
    /// How many of them are on a service it has or has to remove.
    pub its_own: usize,
    /// Whether one stands otherwise now, or is gone: servers' routing tables say something else then.
    pub changed: bool,
}

fn is_news(service: &MarketplaceService, server: &ServerId, change: &ServiceChange) -> bool {
    let mut after = service.clone();
    after.apply(server, change.clone()).is_ok() && after != *service
}

#[cfg(test)]
#[path = "marketplace_running_tests.rs"]
mod tests;

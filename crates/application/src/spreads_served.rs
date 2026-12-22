//! A spread starts serving on its server's word (decision 0178): once the agent there says the production's current
//! revision runs (decision 0097), the store makes the spread serving by a compare-and-set, and from then Weft's names
//! and the app's other routers send visitors to it. Until then only its own server's routing table names it.

use std::collections::BTreeSet;

use weft_domain::{Awake, ProjectId, ServerApps, SpreadEvent, SpreadPhase};
use weft_ports::{DeploymentStore, DeploymentStoreError, ServerStoreError, SpreadStore};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServedError {
    #[error("where apps run cannot be read right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for ServedError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<DeploymentStoreError> for ServedError {
    fn from(error: DeploymentStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

#[derive(Debug)]
pub struct SpreadsServed<'a, S: ?Sized, D: ?Sized> {
    pub servers: &'a S,
    pub deployments: &'a D,
}

impl<S, D> SpreadsServed<'_, S, D>
where
    S: SpreadStore + ?Sized,
    D: DeploymentStore + ?Sized,
{
    /// Takes `said`, what a server has just said of the apps it serves: each spread starting there whose production's
    /// current revision it says runs is made serving. The projects it made serving; a word of another revision, or of
    /// one waking or frozen, makes none.
    pub async fn said(&self, said: &ServerApps) -> Result<Vec<ProjectId>, ServedError> {
        let mut served = Vec::new();
        let named: BTreeSet<ProjectId> = said.apps.iter().map(|app| app.project.clone()).collect();
        let spreads = self.servers.spreads_of(&Vec::from_iter(named)).await?;
        for spread in spreads.iter().filter(|s| s.server == said.server && s.phase == SpreadPhase::Starting) {
            let alias = self.deployments.alias(&spread.project).await?;
            let Some(current) = alias.current() else { continue };
            let runs = said.apps.iter().any(|app| {
                app.project == spread.project
                    && app.revision == current.as_str()
                    && app.awake == Awake::Running
            });
            if runs
                && self.servers.advance_spread(&spread.project, &spread.server, SpreadEvent::Serve).await?
            {
                served.push(spread.project.clone());
            }
        }
        Ok(served)
    }
}

#[cfg(test)]
#[path = "spreads_served_tests.rs"]
mod tests;

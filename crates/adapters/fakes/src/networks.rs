use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::TeamId;
use weft_domain::network::{MAX_NETWORKS, Network, NetworkChange, NetworkName};
use weft_ports::{NetworkStore, NetworkStoreError};

use crate::lock;

/// Every team's networks, by team and name; each change made under the one lock.
#[derive(Debug, Default)]
pub struct MemoryNetworks {
    networks: Mutex<BTreeMap<(TeamId, NetworkName), Network>>,
}

impl NetworkStore for MemoryNetworks {
    async fn of_team(&self, team: &TeamId) -> Result<Vec<Network>, NetworkStoreError> {
        Ok(lock(&self.networks).values().filter(|n| &n.team == team).cloned().collect())
    }

    async fn find(&self, team: &TeamId, name: &NetworkName) -> Result<Option<Network>, NetworkStoreError> {
        Ok(lock(&self.networks).get(&(team.clone(), name.clone())).cloned())
    }

    async fn create(&self, network: Network) -> Result<(), NetworkStoreError> {
        let mut networks = lock(&self.networks);
        let key = (network.team.clone(), network.name.clone());
        if networks.contains_key(&key) {
            return Err(NetworkStoreError::NameTaken(network.name));
        }
        if networks.keys().filter(|(team, _)| team == &network.team).count() >= MAX_NETWORKS {
            return Err(NetworkStoreError::TooMany);
        }
        networks.insert(key, network);
        Ok(())
    }

    async fn change(
        &self,
        team: &TeamId,
        name: &NetworkName,
        change: NetworkChange,
    ) -> Result<Option<Network>, NetworkStoreError> {
        let mut networks = lock(&self.networks);
        let Some(network) = networks.get_mut(&(team.clone(), name.clone())) else {
            return Ok(None);
        };
        let mut changed = network.clone();
        changed.apply(change)?;
        *network = changed.clone();
        Ok(Some(changed))
    }

    async fn delete(&self, team: &TeamId, name: &NetworkName) -> Result<bool, NetworkStoreError> {
        Ok(lock(&self.networks).remove(&(team.clone(), name.clone())).is_some())
    }
}

impl MemoryNetworks {
    /// Takes the project out of every network, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &weft_domain::ProjectId) {
        for network in lock(&self.networks).values_mut() {
            network.projects.remove(project);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MemoryNetworks;

    weft_testkit::network_store_contract!((MemoryNetworks::default(), ()));
}

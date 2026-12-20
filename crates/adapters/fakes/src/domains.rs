use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{CustomDomain, ProjectId};
use weft_ports::{DomainStore, DomainStoreError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryDomains {
    owners: Mutex<BTreeMap<CustomDomain, ProjectId>>,
}

impl DomainStore for MemoryDomains {
    async fn add(&self, project: &ProjectId, domain: &CustomDomain) -> Result<(), DomainStoreError> {
        let mut owners = lock(&self.owners);
        if let Some(owner) = owners.get(domain) {
            return Err(DomainStoreError::Taken { domain: domain.clone(), project: owner.clone() });
        }
        owners.insert(domain.clone(), project.clone());
        Ok(())
    }

    async fn remove(&self, project: &ProjectId, domain: &CustomDomain) -> Result<bool, DomainStoreError> {
        let mut owners = lock(&self.owners);
        if owners.get(domain) != Some(project) {
            return Ok(false);
        }
        owners.remove(domain);
        Ok(true)
    }

    async fn move_to(
        &self,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
    ) -> Result<bool, DomainStoreError> {
        let mut owners = lock(&self.owners);
        if owners.get(domain) != Some(from) {
            return Ok(false);
        }
        owners.insert(domain.clone(), to.clone());
        Ok(true)
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<CustomDomain>, DomainStoreError> {
        Ok(lock(&self.owners).iter().filter(|(_, p)| *p == project).map(|(d, _)| d.clone()).collect())
    }

    async fn all(&self) -> Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError> {
        Ok(lock(&self.owners).iter().map(|(d, p)| (d.clone(), p.clone())).collect())
    }
}

impl MemoryDomains {
    /// Forgets the custom domains that pointed at the project, for deleting it (decision 0193), and returns them.
    pub fn forget_project(&self, project: &ProjectId) -> Vec<String> {
        let mut owners = lock(&self.owners);
        let mut gone: Vec<String> =
            owners.iter().filter(|(_, of)| *of == project).map(|(domain, _)| domain.to_string()).collect();
        gone.sort();
        owners.retain(|_, of| of != project);
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::domain_store_contract!((MemoryDomains::default(), ()));
}

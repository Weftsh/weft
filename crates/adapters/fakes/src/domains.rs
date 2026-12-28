use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{CustomDomain, MOST_DOMAINS, ProjectId};
use weft_ports::{DomainStore, DomainStoreError, TellsOfDomains, Word};

use crate::{MemoryActivity, lock};

/// Custom domains in memory. `fail` makes adding one and every read of them fail, as a database out of reach.
#[derive(Debug, Default)]
pub struct MemoryDomains {
    owners: Mutex<BTreeMap<CustomDomain, ProjectId>>,
    whole_reads: crate::reads::Reads,
    failing: Mutex<Option<String>>,
}

/// How many of the domains are `project`'s.
fn has(owners: &BTreeMap<CustomDomain, ProjectId>, project: &ProjectId) -> usize {
    owners.values().filter(|owner| *owner == project).count()
}

impl DomainStore for MemoryDomains {
    async fn add(&self, project: &ProjectId, domain: &CustomDomain) -> Result<(), DomainStoreError> {
        self.reached()?;
        let mut owners = lock(&self.owners);
        if let Some(owner) = owners.get(domain) {
            return Err(DomainStoreError::Taken { domain: domain.clone(), project: owner.clone() });
        }
        if has(&owners, project) >= MOST_DOMAINS {
            return Err(DomainStoreError::TooMany);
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
        self.moved(domain, from, to, None)
    }

    async fn holder(&self, domain: &CustomDomain) -> Result<Option<ProjectId>, DomainStoreError> {
        self.reached()?;
        Ok(lock(&self.owners).get(domain).cloned())
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<CustomDomain>, DomainStoreError> {
        self.reached()?;
        Ok(lock(&self.owners).iter().filter(|(_, p)| *p == project).map(|(d, _)| d.clone()).collect())
    }

    async fn all(&self) -> Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError> {
        self.whole_reads.one_more();
        self.reached()?;
        Ok(lock(&self.owners).iter().map(|(d, p)| (d.clone(), p.clone())).collect())
    }

    async fn of_projects(
        &self,
        projects: &[ProjectId],
    ) -> Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError> {
        self.reached()?;
        let owners = lock(&self.owners);
        let theirs = owners.iter().filter(|(_, project)| projects.contains(project));
        Ok(theirs.map(|(d, p)| (d.clone(), p.clone())).collect())
    }
}

impl TellsOfDomains<MemoryActivity> for MemoryDomains {
    async fn move_to_telling(
        &self,
        activity: &MemoryActivity,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
        word: Option<&Word>,
    ) -> Result<bool, DomainStoreError> {
        self.moved(domain, from, to, word.map(|word| (activity, word)))
    }
}

impl MemoryDomains {
    /// `move_to`, with the word written under the domains' lock, so that both are made or neither.
    fn moved(
        &self,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
        told: Option<(&MemoryActivity, &Word)>,
    ) -> Result<bool, DomainStoreError> {
        let mut owners = lock(&self.owners);
        if owners.get(domain) != Some(from) {
            return Ok(false);
        }
        if has(&owners, to) >= MOST_DOMAINS {
            return Err(DomainStoreError::TooMany);
        }
        if let Some((activity, word)) = told {
            activity.say(word).map_err(DomainStoreError::Unavailable)?;
        }
        owners.insert(domain.clone(), to.clone());
        Ok(true)
    }

    /// How often every team's domains were read at once, which no call a server makes every few seconds may do
    /// (decision 0162).
    pub fn whole_reads(&self) -> usize {
        self.whole_reads.so_far()
    }

    /// Makes adding a domain, and every later read, fail (`true`), or work again (`false`).
    pub fn fail(&self, failing: bool) {
        *lock(&self.failing) = failing.then(|| "the fake domains were told to fail".to_owned());
    }

    /// Makes the same fail, saying `words`: a database's own can quote what it was asked.
    pub fn fail_saying(&self, words: &str) {
        *lock(&self.failing) = Some(words.to_owned());
    }

    fn reached(&self) -> Result<(), DomainStoreError> {
        lock(&self.failing).clone().map_or(Ok(()), |words| Err(DomainStoreError::Unavailable(words)))
    }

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
    weft_testkit::tells_of_domains_contract!(((MemoryDomains::default(), MemoryActivity::default()), ()));
}

use std::sync::Mutex;

use weft_domain::{ProjectId, ShareLinkRecord, Timestamp};
use weft_ports::{ShareLinkStore, ShareLinkStoreError};

use crate::lock;

/// Every project's share links, in memory.
#[derive(Debug, Default)]
pub struct MemoryShareLinks {
    links: Mutex<Vec<(ProjectId, ShareLinkRecord)>>,
}

impl ShareLinkStore for MemoryShareLinks {
    async fn add(
        &self,
        project: &ProjectId,
        link: ShareLinkRecord,
        (most, ends_after): (usize, Timestamp),
    ) -> Result<(), ShareLinkStoreError> {
        let mut links = lock(&self.links);
        let theirs = links.iter().filter(|(of, link)| of == project && link.expires_at > ends_after);
        let mut ends: Vec<Timestamp> = theirs.map(|(_, link)| link.expires_at).collect();
        ends.sort();
        if let Some(over) = ends.len().checked_sub(most) {
            let last = ends.get(over).copied().unwrap_or(ends_after);
            return Err(ShareLinkStoreError::Full { kept: ends.len(), ends: last });
        }
        links.push((project.clone(), link));
        Ok(())
    }

    async fn list(
        &self,
        project: &ProjectId,
        ends_after: Timestamp,
    ) -> Result<Vec<ShareLinkRecord>, ShareLinkStoreError> {
        let links = lock(&self.links);
        let mut theirs: Vec<ShareLinkRecord> = links
            .iter()
            .filter(|(of, link)| of == project && link.expires_at > ends_after)
            .map(|(_, link)| link.clone())
            .collect();
        theirs.sort_by(|a, b| (b.made_at, &b.id).cmp(&(a.made_at, &a.id)));
        Ok(theirs)
    }

    async fn revoke(
        &self,
        project: &ProjectId,
        id: &str,
        by: &str,
        at: Timestamp,
    ) -> Result<Option<ShareLinkRecord>, ShareLinkStoreError> {
        let mut links = lock(&self.links);
        let Some((_, link)) = links.iter_mut().find(|(of, link)| of == project && link.id == id) else {
            return Ok(None);
        };
        link.revoke(by, at);
        Ok(Some(link.clone()))
    }

    async fn revoked(
        &self,
        projects: &[ProjectId],
        ends_after: Timestamp,
    ) -> Result<Vec<(ProjectId, String)>, ShareLinkStoreError> {
        let mut named: Vec<(ProjectId, String)> = lock(&self.links)
            .iter()
            .filter(|(of, link)| {
                projects.contains(of) && link.revoked.is_some() && link.expires_at > ends_after
            })
            .map(|(of, link)| (of.clone(), link.id.clone()))
            .collect();
        named.sort();
        Ok(named)
    }
}

impl MemoryShareLinks {
    /// Forgets the project's share links, for deleting it (decision 0193).
    pub fn forget_project(&self, project: &ProjectId) {
        lock(&self.links).retain(|(of, _)| of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::share_link_store_contract!((MemoryShareLinks::default(), ()));
}

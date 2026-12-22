//! A project's share links (decisions 0020 and 0186): each one made is kept as a record before its link is handed out,
//! listed until it runs out, and revoked alone; the routing table names the revoked ones until a day after each runs
//! out, so every router refuses them.

use std::time::Duration;

use weft_domain::{MAX_SHARE_LINKS, ProjectId, REVOKED_NAMED_FOR, ShareLinkRecord};
use weft_ports::{Clock, Ids, ShareLinkStore, ShareLinkStoreError};

/// The ports the share-link use cases need.
#[derive(Debug)]
pub struct ShareLinks<'a, S, I: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub ids: &'a I,
    pub clock: &'a C,
}

/// A link as one revocation left it, and whether that revocation was the one that stopped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRevoked {
    pub link: ShareLinkRecord,
    pub now: bool,
}

impl<S: ShareLinkStore, I: Ids + ?Sized, C: Clock + ?Sized> ShareLinks<'_, S, I, C> {
    /// Keeps the record of a new link to `branch`'s preview, made now by `by` (as the activity log names them) and
    /// lasting `lasts`: kept before the link is signed, so no link is ever out that the team cannot see or revoke.
    pub async fn make(
        &self,
        project: &ProjectId,
        branch: &str,
        by: &str,
        lasts: Duration,
    ) -> Result<ShareLinkRecord, ShareLinkStoreError> {
        let now = self.clock.now();
        let link = ShareLinkRecord {
            id: self.ids.next("shl"),
            branch: branch.to_owned(),
            made_by: by.to_owned(),
            made_at: now,
            expires_at: now.plus(lasts),
            revoked: None,
        };
        self.store.add(project, link.clone(), (MAX_SHARE_LINKS, now.minus(REVOKED_NAMED_FOR))).await?;
        Ok(link)
    }

    /// The project's links that have not run out, revoked or not, newest first.
    pub async fn list(&self, project: &ProjectId) -> Result<Vec<ShareLinkRecord>, ShareLinkStoreError> {
        self.store.list(project, self.clock.now()).await
    }

    /// Revokes the project's link `id`, by `by`, unless it already was; `None` when the project made no such link.
    pub async fn revoke(
        &self,
        project: &ProjectId,
        id: &str,
        by: &str,
    ) -> Result<Option<LinkRevoked>, ShareLinkStoreError> {
        let at = self.clock.now();
        let link = self.store.revoke(project, id, by, at).await?;
        Ok(link.map(|link| {
            let now = link.revoked.as_ref().is_some_and(|kept| kept.by == by && kept.at == at);
            LinkRevoked { link, now }
        }))
    }

    /// The revoked links of `projects` that routing tables built now name: until a day after each runs out.
    pub async fn named_revoked(
        &self,
        projects: &[ProjectId],
    ) -> Result<Vec<(ProjectId, String)>, ShareLinkStoreError> {
        self.store.revoked(projects, self.clock.now().minus(REVOKED_NAMED_FOR)).await
    }
}

#[cfg(test)]
#[path = "share_links_tests.rs"]
mod tests;

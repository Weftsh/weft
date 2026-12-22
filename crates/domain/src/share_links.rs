//! The share links a project's team made, as the control plane keeps them, so one can be stopped alone (decision
//! 0186). The link itself is never kept: it is the signature that opens a preview, and a record cannot be turned
//! back into one.

use std::time::Duration;

use crate::time::Timestamp;

/// How long after a revoked link runs out routing tables still name it: longer than any two servers' clocks differ,
/// so a router whose clock is behind never reads it as still good and no longer revoked (`specs/tla/ShareLinks.tla`).
pub const REVOKED_NAMED_FOR: Duration = Duration::from_secs(24 * 3600);

/// The most share links of a project's that have not been out of date for `REVOKED_NAMED_FOR`: the most of them that its
/// team's routing tables can have to name as revoked. A link lasts 30 days at most, so this is one an hour, day and
/// night.
pub const MAX_SHARE_LINKS: usize = 750;

/// Who revoked a link, as the activity log names them, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revocation {
    pub by: String,
    pub at: Timestamp,
}

/// One share link as kept: `shl_…`, the branch whose preview it opens, who made it (as the activity log names
/// them), when, until when, and its revocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareLinkRecord {
    pub id: String,
    pub branch: String,
    pub made_by: String,
    pub made_at: Timestamp,
    pub expires_at: Timestamp,
    pub revoked: Option<Revocation>,
}

impl ShareLinkRecord {
    /// Whether people still see it among the project's links at `now`: until it runs out, revoked or not.
    pub fn listed_at(&self, now: Timestamp) -> bool {
        now < self.expires_at
    }

    /// Whether routing tables built at `now` name it as revoked: once revoked, until `REVOKED_NAMED_FOR` after it runs
    /// out.
    pub fn refused_at(&self, now: Timestamp) -> bool {
        self.revoked.is_some() && now < self.expires_at.plus(REVOKED_NAMED_FOR)
    }

    /// Revokes it, by `by` at `at`, unless it already was: the first revocation stands. Says whether it changed.
    pub fn revoke(&mut self, by: &str, at: Timestamp) -> bool {
        if self.revoked.is_some() {
            return false;
        }
        self.revoked = Some(Revocation { by: by.to_owned(), at });
        true
    }
}

#[cfg(test)]
#[path = "share_links_tests.rs"]
mod tests;

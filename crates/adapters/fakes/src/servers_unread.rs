//! Teams whose servers, or whose connections, `MemoryServers` cannot read, for tests of what a failed read leaves undone.

use weft_domain::TeamId;
use weft_ports::ServerStoreError;

use crate::{MemoryServers, lock};

impl MemoryServers {
    /// Makes every later `list` of `team`'s servers fail (`true`), or work again (`false`), and every
    /// `placements_of`, which may hold what is on them.
    pub fn fail_list(&self, team: &TeamId, failing: bool) {
        let mut unread = lock(&self.17);
        if failing {
            unread.insert(team.clone())
        } else {
            unread.remove(team)
        };
    }

    /// Makes reading `team`'s connections fail (`true`), or work again (`false`), with its servers read as before.
    pub fn fail_connections(&self, team: &TeamId, failing: bool) {
        let mut unread = lock(&self.27);
        if failing {
            unread.insert(team.clone())
        } else {
            unread.remove(team)
        };
    }

    /// Fails where the connections of `team` were told to.
    pub(crate) fn connections_of(&self, team: &TeamId) -> Result<(), ServerStoreError> {
        if lock(&self.27).contains(team) {
            return Err(ServerStoreError::Unavailable("the fake connections were told to fail".to_owned()));
        }
        Ok(())
    }

    /// Fails where the servers of `team`, or of any team for `None`, were told to.
    pub(crate) fn read_of(&self, team: Option<&TeamId>) -> Result<(), ServerStoreError> {
        let unread = lock(&self.17);
        if team.map_or(!unread.is_empty(), |team| unread.contains(team)) {
            return Err(ServerStoreError::Unavailable("the fake servers were told to fail".to_owned()));
        }
        Ok(())
    }
}

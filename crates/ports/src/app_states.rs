//! Where the control plane keeps what each server last said of the apps it serves (decision 0097): running, idle,
//! frozen or waking, each one's last visit and how long it may go unvisited, with when the server said it.

use std::future::Future;

use weft_domain::{ServerApps, TeamId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppStateStoreError {
    #[error("what servers say of their apps is unavailable: {0}")]
    Unavailable(String),
}

/// Each server's last word on its apps.
///
/// - `record` keeps `said` as everything its server serves, for `team`, in place of what that server said before,
///   unless what is kept was said later (`said.at`): an older word, from a retried request or another control plane,
///   never comes back. A server is the team's it first spoke for: a word that names it for another team is not kept, so
///   none takes its row away.
/// - `read` returns the last word of each of `team`'s servers said at or after `since`, in order of server id, each
///   server's apps in order of project then revision, an app named twice kept once; a server that said nothing since
///   is absent, and so is every server of another team.
pub trait AppStateStore: Send + Sync {
    fn record(
        &self,
        team: &TeamId,
        said: ServerApps,
    ) -> impl Future<Output = Result<(), AppStateStoreError>> + Send;

    fn read(
        &self,
        team: &TeamId,
        since: Timestamp,
    ) -> impl Future<Output = Result<Vec<ServerApps>, AppStateStoreError>> + Send;
}

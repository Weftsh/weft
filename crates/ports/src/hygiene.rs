//! Where the control plane keeps each server's last Server Hygiene & Patch Status report (decision 0212).

use std::future::Future;

use weft_domain::{ServerHygiene, TeamId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HygieneStoreError {
    #[error("server hygiene is unavailable: {0}")]
    Unavailable(String),
}

/// Each server's last hygiene report.
///
/// - `record` keeps `said` for `team` in place of what that server said before, unless what is kept was said later, or
///   for another team, whose server it then is. It answers since when the server has needed attention
///   ([`ServerHygiene::attention_since`]), judged with what was kept as one step; `None` when `said` was not kept.
/// - `read` returns each of `team`'s servers' reports said at or after `since`, in server id order.
pub trait HygieneStore: Send + Sync {
    fn record(
        &self,
        team: &TeamId,
        said: ServerHygiene,
    ) -> impl Future<Output = Result<Option<Timestamp>, HygieneStoreError>> + Send;

    fn read(
        &self,
        team: &TeamId,
        since: Timestamp,
    ) -> impl Future<Output = Result<Vec<ServerHygiene>, HygieneStoreError>> + Send;
}

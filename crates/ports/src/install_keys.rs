//! How far each server's install keys have gone (decision 0180; `specs/tla/InstallKey.tla`).

use std::future::Future;

use weft_domain::{ServerId, TeamId};

use crate::ServerStoreError;

/// What a store answers an install key with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallAdmission {
    /// Accepted: the agent behind it is handed the server's own key.
    Accepted,
    /// Refused: the server's own key has been used since an install key this new or newer was accepted.
    Spent,
    /// Refused: the server was removed, destroyed or buried, whatever the key.
    Retired,
}

/// The stamps each server's install keys have reached, by server and team: `used`, the newest accepted, and
/// `sealed`, the newest the server's own key has been used since (`weft_domain::InstallStamps`).
///
/// - `admit` accepts an install key `team`'s `server` was installed with, stamped `stamp`, while `stamp` is newer
///   than `sealed`, and raises `used` to it, in one step no other call comes between: `Spent` otherwise, and
///   `Retired` for a retired server, whatever the stamp. A server with no stamps yet starts at none accepted.
/// - `own_key_used` seals every install key of `team`'s `server` accepted so far (`sealed` up to `used`, never
///   further) and says whether the server is retired: the one read a call with the server's own key makes, in place of
///   `ServerStore::retired`.
pub trait InstallKeyStore: Send + Sync {
    fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
    ) -> impl Future<Output = Result<InstallAdmission, ServerStoreError>> + Send;

    fn own_key_used(
        &self,
        server: &ServerId,
        team: &TeamId,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}

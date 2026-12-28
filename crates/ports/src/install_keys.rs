//! How far each server's install keys have gone (decision 0180; `specs/tla/InstallKey.tla`), and the key each server's
//! agent signs its calls with (decision 0181; `specs/tla/CallKey.tla`).

use std::future::Future;

use weft_domain::{ServerId, TeamId, Timestamp};

use crate::ServerStoreError;

/// What a store answers an install key with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallAdmission {
    /// Accepted: the agent behind it is handed the server's own key.
    Accepted,
    /// Refused: an install older than the one bound, or one the server's own key has been used since with no call key
    /// bound for it.
    Spent,
    /// Refused: its install bound another call key first. Someone else may hold a copy of the install.
    Taken,
    /// Refused: the server was removed, destroyed or buried, whatever the key.
    Retired,
}

/// What a store answers the server's own key with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnAdmission {
    /// Admitted: no call key bound and none presented, or the one bound.
    Admitted,
    /// Refused: unsigned, on a server whose call key is bound.
    Unsigned,
    /// Refused: signed with a key that is not the one bound.
    OtherKey,
    /// Refused: the server was removed, destroyed or buried.
    Retired,
}

/// What each server's install keys have reached and the call key bound to it, by server and team
/// (`weft_domain::call_key::Binding`): `used`, the newest install key accepted, `sealed`, the newest the server's own
/// key has been used since, and the call key, with the install it was bound for.
///
/// - `admit` takes an install key `team`'s `server` was installed with, stamped `stamp`, from a call signed with
///   `key`, as `Binding::admit_install` says, in one step no other call comes between: `Retired` for a retired server,
///   whatever the stamp. A server with nothing kept starts with no install accepted and no key bound.
/// - `own_key_used` takes a call with the server's own key, signed with `presented` (`None`: unsigned), as
///   `Binding::own_key` says, and the server's being retired before anything: the one read a call with the server's own
///   key makes, in place of `ServerStore::retired`. Of calls presenting different keys to a server with none bound, one
///   binds its key and the others are refused.
/// - `there`, where the call shows its server is there at that time (decision 1416): a call either admits is then the
///   last one that server made, in the same step, as `ServerStore::called` would write it. It is no first call, it takes
///   no later one back, and one that is refused, or names a server that is another team's, writes nothing. The call that
///   binds a server's key may leave it to the next.
pub trait InstallKeyStore: Send + Sync {
    fn admit(
        &self,
        server: &ServerId,
        team: &TeamId,
        stamp: u64,
        key: &str,
        there: Option<Timestamp>,
    ) -> impl Future<Output = Result<InstallAdmission, ServerStoreError>> + Send;

    fn own_key_used(
        &self,
        server: &ServerId,
        team: &TeamId,
        presented: Option<&str>,
        there: Option<Timestamp>,
    ) -> impl Future<Output = Result<OwnAdmission, ServerStoreError>> + Send;
}

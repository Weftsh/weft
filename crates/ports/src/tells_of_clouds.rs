//! What a team is told of the servers Weft makes and destroys in its cloud account, written with the step it tells of
//! (`specs/tla/StepTold.tla`). Written after it, a store that failed in between, or a control plane that stopped, left a
//! server kept or forgotten and a team that was never told: the next look finds nothing left to do.

use std::future::Future;

use weft_domain::{MachineId, ServerId, TeamId};

use crate::{CloudStore, CloudStoreError, Word};

/// The steps of a server made in a cloud account, each with the word that tells of it, by the store that keeps those
/// servers. `A` is the activity log, which it keeps too.
///
/// - `created_telling` fills in `machine` in the row `team` reserved for `server`, and only while that has none. Unlike `CloudStore::created` it makes no row: one that is gone was forgotten, and told of as it was.
/// - `freed_telling` drops a server of `team` whose row has no machine: a place that is given back.
/// - `forget_telling` drops a server of `team` as `CloudStore::forget` does, whatever its row holds: one that was
///   destroyed.
///
/// Each writes `word`, which is of the server's team, in the same step, both or neither, and says whether it did. A step
/// that changes nothing, as with another team's server, tells nobody: so of control planes at one server at once one alone
/// tells, and none that comes late tells of it again (`specs/tla/ServerTold.tla`).
pub trait TellsOfClouds<A: ?Sized>: CloudStore {
    fn freed_telling(
        &self,
        activity: &A,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn forget_telling(
        &self,
        activity: &A,
        team: &TeamId,
        server: &ServerId,
        word: &Word,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;

    fn created_telling(
        &self,
        activity: &A,
        team: &TeamId,
        server: &ServerId,
        machine: &MachineId,
        word: &Word,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;
}

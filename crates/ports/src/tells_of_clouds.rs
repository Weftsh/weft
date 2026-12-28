//! What a team is told of the servers Weft makes and destroys in its cloud account, written with the step it tells of
//! (`specs/tla/StepTold.tla`). Written after it, a store that failed in between, or a control plane that stopped, left a
//! server kept or forgotten and a team that was never told: the next look finds nothing left to do.

use std::future::Future;

use weft_domain::{CloudServer, ServerId, TeamId};

use crate::{CloudStore, CloudStoreError, Word};

/// The steps of a server made in a cloud account, each with the word that tells of it, by the store that keeps those
/// servers. `A` is the activity log, which it keeps too.
///
/// `forget_telling` drops a server of `team` as `CloudStore::forget` does. `created_telling` keeps `server`, which has
/// its machine, as `CloudStore::created` does, but only where its row has no machine yet or there is no row: one that has
/// its machine was told of already. Each writes `word`, which is of the server's team, in the same step, both or neither,
/// and says whether it did: a step that changes nothing, as another team's server does, tells nobody, so of control planes
/// at one server at once one alone tells.
pub trait TellsOfClouds<A: ?Sized>: CloudStore {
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
        server: CloudServer,
        word: &Word,
    ) -> impl Future<Output = Result<bool, CloudStoreError>> + Send;
}

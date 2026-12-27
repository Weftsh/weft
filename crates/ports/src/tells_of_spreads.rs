//! What a team is told of its productions' spreads, written with the step it tells of (`specs/tla/StepTold.tla`).
//! Written after it, a store that failed in between, or a control plane that stopped, left a spread that was gone and a
//! team that was never told: the next look finds nothing left to do.

use std::collections::BTreeMap;
use std::future::Future;

use weft_domain::{ProjectId, ServerId, Spread, Timestamp};

use crate::{ServerStoreError, SpreadStore, Word};

/// The steps of a spread, each with the word that tells of it, by the store that keeps the spreads. `A` is the activity
/// log, which it keeps too.
///
/// `drop_on_telling` ends the spreads on `server` as `SpreadStore::drop_on` does, only while its agent last called at
/// `cutoff` or before, but of the projects in `words` alone, and writes the word of each one it ended, which is of that
/// spread's team, in the same step, all or nothing. It says which it ended, oldest first, their words written in that
/// order. A spread that has no word stays, for the next look to find and tell of; the word of one that is gone already
/// is not written, so of control planes dropping at once each spread is told of by one alone.
pub trait TellsOfSpreads<A: ?Sized>: SpreadStore {
    fn drop_on_telling(
        &self,
        activity: &A,
        server: &ServerId,
        cutoff: Timestamp,
        words: &BTreeMap<ProjectId, Word>,
    ) -> impl Future<Output = Result<Vec<Spread>, ServerStoreError>> + Send;
}

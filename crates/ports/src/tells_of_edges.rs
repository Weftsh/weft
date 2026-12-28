//! What a team is told as its edge changes, written with the step it tells of (`specs/tla/StepTold.tla`). Written after
//! it, a store that failed in between, or a control plane that stopped, left the team's address with another server and a
//! team that was never told: the next look finds it where it should be.

use std::future::Future;

use weft_domain::{EdgeRecord, ServerId, TeamId, Timestamp};

use crate::{EdgeStore, EdgeWritten, ServerStoreError, Word};

/// The steps of a team's edge, each with the word that tells of it, by the store that keeps the edges. `A` is the activity
/// log, which it keeps too.
///
/// `choose_edge_telling` writes a new holder and standby as `EdgeStore::choose_edge` does, and `end_edge_telling` turns
/// the edge off as `EdgeStore::end_edge` does, each by the same rules. Each writes `word`, which is of `team`, in the same
/// step, both or neither: any answer but `EdgeWritten::Done` tells nobody, so of control planes writing at one revision
/// one alone tells, and a word that cannot be written leaves the edge and its revision as they were.
///
/// `edge_kept_telling` marks, once, that the team was told at `at` that the address of an edge it turned off is kept, and
/// writes `word`, which is of `edge`'s team, in the same step, both or neither. It does so only while the team's edge
/// stands as `edge` was read, at its address and its revision, is turned off, has no `names_left` and was not marked
/// before, and says whether it did. It leaves the revision, and the mark goes with the edge as that is forgotten.
pub trait TellsOfEdges<A: ?Sized>: EdgeStore {
    fn choose_edge_telling(
        &self,
        activity: &A,
        team: &TeamId,
        revision: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
        word: &Word,
    ) -> impl Future<Output = Result<EdgeWritten, ServerStoreError>> + Send;

    fn end_edge_telling(
        &self,
        activity: &A,
        team: &TeamId,
        revision: u64,
        at: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<EdgeWritten, ServerStoreError>> + Send;

    fn edge_kept_telling(
        &self,
        activity: &A,
        edge: &EdgeRecord,
        at: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}

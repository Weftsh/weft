//! Where the control plane keeps each team's edge (decision 0086, `specs/tla/EdgeAddress.tla`), beside the servers
//! whose standings a change of it is judged against: whatever keeps servers keeps edges, under the same lock.

use std::future::Future;

use weft_domain::{EdgeAsked, EdgeRecord, ServerId, TeamId, Timestamp};

use crate::ServerStoreError;

/// What a write of a team's edge came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeWritten {
    /// Written: the record as it now stands.
    Done(EdgeRecord),
    /// Not written: the record is not as the writer read it (another control plane wrote first), or, for a start,
    /// the team has an edge already.
    Stale,
    /// Not written: a server it would name does not stand active as the team's (it started draining since it was
    /// read, say).
    NotActive(ServerId),
}

/// Each team's edge, by team. What a team is told of, its edge turned on, handed to another server and turned off, is
/// written with the word that tells it (`TellsOfEdges`); what is here is told by nothing, or by what came before it.
///
/// - `edge` reads a team's; `edges` every team's, by team.
/// - `edge_names_left` records, once, and only of the address `address_id` once its edge was turned off, that no name Weft
///   publishes is at it since `at` (`specs/tla/EdgeGivenBack.tla`), leaving the revision; `forget_edge` removes the edge,
///   only at `revision`. Both say whether they did.
/// - `lock_edge` takes the team's edge lock, waiting while another holds it, until `unlock_edge` gives it back: a
///   provider call for the edge, and the destroy of a server, each read and act under it (the model's `Reconcile`
///   and `Destroy`). A lock that is dropped is given back too, soon after; one whose holder is gone is not kept.
/// - `ask_address` keeps what a provider is asked, or was, by its team and label, in place of what was kept of it
///   (`specs/tla/EdgeAsked.tla`); `addresses_asked` reads every team's, by team and label; `address_settled` forgets one.
pub trait EdgeStore: Send + Sync {
    /// The team's edge lock while it is held.
    type EdgeLock: Send;

    fn edge(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Option<EdgeRecord>, ServerStoreError>> + Send;

    fn edges(&self) -> impl Future<Output = Result<Vec<EdgeRecord>, ServerStoreError>> + Send;

    fn edge_names_left(
        &self,
        team: &TeamId,
        address_id: &str,
        at: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn forget_edge(
        &self,
        team: &TeamId,
        revision: u64,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn ask_address(&self, asked: &EdgeAsked) -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn addresses_asked(&self) -> impl Future<Output = Result<Vec<EdgeAsked>, ServerStoreError>> + Send;

    fn address_settled(&self, asked: &EdgeAsked)
    -> impl Future<Output = Result<(), ServerStoreError>> + Send;

    fn lock_edge(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Self::EdgeLock, ServerStoreError>> + Send;

    fn unlock_edge(&self, lock: Self::EdgeLock) -> impl Future<Output = ()> + Send;
}

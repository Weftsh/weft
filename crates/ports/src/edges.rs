//! Where the control plane keeps each team's edge (decision 0086, `specs/tla/EdgeAddress.tla`), beside the servers
//! whose standings a change of it is judged against: whatever keeps servers keeps edges, under the same lock.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use weft_domain::{EdgeAsked, EdgeRecord, ServerId, TeamId, Timestamp};

use crate::ServerStoreError;

/// What a write of a team's edge came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeWritten {
    /// Written: the record as it now stands.
    Done(Box<EdgeRecord>),
    /// Not written: the record is not as the writer read it (another control plane wrote first), or, for a start,
    /// the team has an edge already.
    Stale,
    /// Not written: a server it would name does not stand active as the team's (it started draining since it was
    /// read, say).
    NotActive(ServerId),
}

/// What each of some teams has: its edge, none, or why it could not be read.
pub type EdgeOfEach = BTreeMap<TeamId, Result<Option<EdgeRecord>, ServerStoreError>>;

/// Each team's edge, by team.
///
/// - `edge` reads a team's; `edges` every team's, by team, without one that does not read back.
/// - `edges_of` answers for each of many teams what `edge` does, and for no other team. One that does not read back is that
///   team's own failure, never "none", which would leave its servers free to remove, and costs no other team its answer.
/// - `start_edge` records `record` at revision 1, only if its team has none and each server it names stands active
///   as the team's. No pass has read its address yet, whatever `record` says (`EdgeRecord::read_at`).
/// - `choose_edge` writes a new holder and standby, only if the team's edge is at `revision`, is not ending, and
///   each server named stands active as the team's at that moment (the model's `Decide`, judged against the
///   servers as they stand): a compare-and-set, moving the revision on. The holder and the standby are two
///   servers, or none.
/// - `end_edge` marks it turned off at `at`, only at `revision`, moving the revision on; `forget_edge` removes it, only
///   at `revision`, and says whether it did.
/// - `edge_names_left` records, once, that no name Weft publishes is at the address since `at`, as a pass that left none
///   there says (one the DNS provider refused to take away is there still), only while the team's edge stands as `edge`
///   was read, at its revision, and no name belongs there (`EdgeRecord::has_names`): one that took names again meanwhile
///   has them (`specs/tla/EdgeGivenBack.tla`). It leaves the revision, and each write that moves that on forgets it.
///   `edge_made_in` records, once, the region that `edge`'s address was made in, where the
///   record keeps none. `edge_routes` records the servers the provider may route the address to
///   (`EdgeRecord::routes`), and with them the one a pass read it at (`EdgeRecord::read_at`), or none, only while the edge
///   stands as `edge` was read: its address, its revision and what it said of both, so that a write that comes late never
///   replaces a newer one. It leaves the revision, which leaves them. Each says whether it did.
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

    /// This reads each team's `edge`; a store that can answer in one read does so instead, and fails as a whole where that
    /// read does.
    fn edges_of(
        &self,
        teams: &[TeamId],
    ) -> impl Future<Output = Result<EdgeOfEach, ServerStoreError>> + Send {
        async move {
            let mut each = EdgeOfEach::new();
            for team in teams {
                each.insert(team.clone(), self.edge(team).await);
            }
            Ok(each)
        }
    }

    fn start_edge(
        &self,
        record: &EdgeRecord,
    ) -> impl Future<Output = Result<EdgeWritten, ServerStoreError>> + Send;

    fn choose_edge(
        &self,
        team: &TeamId,
        revision: u64,
        holder: Option<&ServerId>,
        standby: Option<&ServerId>,
    ) -> impl Future<Output = Result<EdgeWritten, ServerStoreError>> + Send;

    fn end_edge(
        &self,
        team: &TeamId,
        revision: u64,
        at: Timestamp,
    ) -> impl Future<Output = Result<EdgeWritten, ServerStoreError>> + Send;

    fn edge_names_left(
        &self,
        edge: &EdgeRecord,
        at: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn edge_made_in(
        &self,
        edge: &EdgeRecord,
        region: &str,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn edge_routes(
        &self,
        edge: &EdgeRecord,
        routes: &BTreeSet<ServerId>,
        read_at: Option<&ServerId>,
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

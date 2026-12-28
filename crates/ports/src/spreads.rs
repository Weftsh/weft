//! Where the control plane keeps a production's spreads across its team's servers (decision 0178,
//! `specs/tla/Spreads.tla`), beside the placements and moves they must agree with: whatever keeps placements keeps
//! spreads, under the same lock.

use std::future::Future;

use weft_domain::{ProjectId, ServerId, Spread, SpreadEvent, TeamId, Timestamp};

use crate::ServerStoreError;

/// A production's spreads, one per server it runs on besides its home.
///
/// - `spread` records `spread` starting, judged as the store holds things then (`weft_domain::spreads::spreadable`):
///   the project's production is placed (its home) and not on the spread's server; that server stands active, is the
///   spread's team's, and its agent called after `cutoff`; no spread of the app runs there; its room holds the app
///   beside what is placed and spread on it and what booked moves hold there (room for anything while its agent has
///   not said its memory, as placement takes it); and no move of the app is in flight. The store sets aside what the
///   app needs there, whatever `spread` says (`weft_domain::Need::never_less`, decision 0257): what its home has set
///   aside then where the server's agent takes figures, and the default elsewhere, refused where that is less. It says
///   whether it did, so of control planes spreading at once each app lands once on a server and no server takes more
///   than it holds.
/// - `advance` takes one step of the spread's table (`weft_domain::spreads::TRANSITIONS`) from the phase it is in now
///   and says whether it could: a compare-and-set. `Serve` makes a starting spread serving; `End` ends a starting
///   one at once and makes a serving one leave; `Gone` ends a leaving one. Making a spread is `spread`'s alone, and
///   dropping or promoting one the failover's (`drop_on`, `MoveStore::fail_over`).
/// - `names_left` records, once and only while it leaves, when a names pass first left none of the app's names at the
///   spread's server, and says whether it did. While the DNS provider refuses to take one away from there, no pass asks
///   for it.
/// - `drop_on` ends every spread on `server` at once, only while its agent last called at `cutoff` or before (it has
///   failed: it answers nothing, so it leaves nothing), and says how many it ended.
/// - `spreads` lists every spread, oldest first, `spreads_of` those of `projects`, and `spreads_in` those of `team`.
///
/// Elsewhere in the same store: a deploy handed its memory changes or ends spreads in the same step, and one that is
/// live changes them (`FigureStore`, decision 1028); a drain (`ServerStore::stand` from active to draining) ends the server's spreads in
/// the same step, a starting one at once and a serving one by leaving; `MoveStore::book` books no move of an app
/// onto a server that runs a spread of it; `MoveStore::fail_over` counts spreads in the target's room, refuses a
/// target whose spread of the app starts or leaves, and makes a serving one the home, ending it in the same step;
/// and no server that runs a spread is retired (`ServerStore::retire`).
pub trait SpreadStore: Send + Sync {
    fn spread(
        &self,
        spread: Spread,
        cutoff: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn advance_spread(
        &self,
        project: &ProjectId,
        server: &ServerId,
        event: SpreadEvent,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn names_left(
        &self,
        project: &ProjectId,
        server: &ServerId,
        at: Timestamp,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn drop_on(
        &self,
        server: &ServerId,
        cutoff: Timestamp,
    ) -> impl Future<Output = Result<u32, ServerStoreError>> + Send;

    fn spreads(&self) -> impl Future<Output = Result<Vec<Spread>, ServerStoreError>> + Send;

    /// The spreads of a team's projects, for its servers' routing tables (decision 0162). This reads `spreads`; a
    /// store that can read only those does so instead.
    fn spreads_of(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<Spread>, ServerStoreError>> + Send {
        async move {
            let mut all = self.spreads().await?;
            all.retain(|spread| projects.contains(&spread.project));
            Ok(all)
        }
    }

    /// The spreads of `team`, as `MoveStore::moving_in` answers its moves: for what is done about one server, whose
    /// team is at hand and whose apps are not. This reads `spreads`; a store that can read only those does so instead.
    fn spreads_in(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<Spread>, ServerStoreError>> + Send {
        async move {
            let mut all = self.spreads().await?;
            all.retain(|spread| &spread.team == team);
            Ok(all)
        }
    }
}

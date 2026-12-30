//! For the tests of placing: a store whose placements are read before another server placed an app.

use weft_adapter_fakes::MemoryServers;
use weft_domain::marketplace::MarketplaceName;
use weft_domain::{
    AgentReport, AppSay, ConnectionKey, Handed, Move, MoveEvent, MoveId, NeedsPlan, NotHanded, Placement,
    ProjectId, ServerCap, ServerConnection, ServerId, ServerRecord, Spread, SpreadEvent, Standing, TeamId,
    Timestamp, Wants,
};
use weft_ports::{FigureStore, Heartbeat, KeySeen, MoveStore, ServerStore, ServerStoreError, SpreadStore};

/// A server whose read of the placements is stale: another server placed the app after it read them
/// (`Placement.tla`'s race). Everything else is the memory store's.
pub(super) struct ReadBeforeAnotherPlaced(pub(super) MemoryServers);

type Connected = Result<Result<(), NeedsPlan>, ServerStoreError>;

impl ServerStore for ReadBeforeAnotherPlaced {
    async fn called(
        &self,
        s: &ServerId,
        team: &TeamId,
        report: &AgentReport,
        t: Timestamp,
    ) -> Result<Heartbeat, ServerStoreError> {
        self.0.called(s, team, report, t).await
    }
    async fn list(&self, team: &TeamId) -> Result<Vec<ServerRecord>, ServerStoreError> {
        self.0.list(team).await
    }
    async fn fleet(&self, since: Timestamp) -> Result<Vec<ServerRecord>, ServerStoreError> {
        self.0.fleet(since).await
    }
    async fn connect(&self, c: ServerConnection, cap: Option<ServerCap>) -> Connected {
        self.0.connect(c, cap).await
    }
    async fn connections(&self, team: &TeamId) -> Result<Vec<ServerConnection>, ServerStoreError> {
        self.0.connections(team).await
    }
    async fn connection(
        &self,
        team: &TeamId,
        s: &ServerId,
    ) -> Result<Option<ServerConnection>, ServerStoreError> {
        self.0.connection(team, s).await
    }
    async fn disconnect(&self, team: &TeamId, s: &ServerId) -> Result<bool, ServerStoreError> {
        self.0.disconnect(team, s).await
    }
    async fn swap_key(
        &self,
        team: &TeamId,
        s: &ServerId,
        from: KeySeen<'_>,
        to: Option<ConnectionKey>,
    ) -> Result<bool, ServerStoreError> {
        self.0.swap_key(team, s, from, to).await
    }
    async fn pin_host_key(&self, s: &ServerId, k: &str) -> Result<(), ServerStoreError> {
        self.0.pin_host_key(s, k).await
    }
    async fn place(&self, p: Placement) -> Result<Option<Placement>, ServerStoreError> {
        self.0.place(p).await
    }
    async fn place_regardless(&self, p: Placement) -> Result<Option<Placement>, ServerStoreError> {
        self.0.place_regardless(p).await
    }
    async fn stand(&self, s: &ServerId, f: Standing, t: Standing, k: bool) -> Result<bool, ServerStoreError> {
        self.0.stand(s, f, t, k).await
    }
    async fn retire(&self, s: &ServerId) -> Result<bool, ServerStoreError> {
        self.0.retire(s).await
    }
    async fn services_on(
        &self,
        team: &TeamId,
        s: &ServerId,
    ) -> Result<Vec<MarketplaceName>, ServerStoreError> {
        self.0.services_on(team, s).await
    }
    async fn retired(&self, s: &ServerId) -> Result<bool, ServerStoreError> {
        self.0.retired(s).await
    }
    async fn team_of(&self, s: &ServerId) -> Result<Option<TeamId>, ServerStoreError> {
        self.0.team_of(s).await
    }
    async fn bury(&self, s: &ServerId, team: &TeamId, now: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.bury(s, team, now).await
    }
    async fn label(
        &self,
        team: &TeamId,
        s: &ServerId,
        l: std::collections::BTreeSet<weft_domain::ServerLabel>,
    ) -> Result<bool, ServerStoreError> {
        self.0.label(team, s, l).await
    }
    async fn send_lines(&self, team: &TeamId, s: &ServerId, on: bool) -> Result<bool, ServerStoreError> {
        self.0.send_lines(team, s, on).await
    }
    async fn sending_lines(
        &self,
        team: &TeamId,
    ) -> Result<std::collections::BTreeSet<ServerId>, ServerStoreError> {
        self.0.sending_lines(team).await
    }
    async fn placements(&self) -> Result<Vec<Placement>, ServerStoreError> {
        Ok(Vec::new())
    }
}

impl FigureStore for ReadBeforeAnotherPlaced {
    async fn hand_memory(
        &self,
        wants: &Wants,
        word: weft_ports::WordOfSpread<'_>,
    ) -> Result<Result<Handed, NotHanded>, ServerStoreError> {
        self.0.hand_memory(wants, word).await
    }
    async fn settle_memory(
        &self,
        p: &ProjectId,
        e: weft_domain::EnvTarget,
        live: &weft_domain::RevisionId,
    ) -> Result<bool, ServerStoreError> {
        self.0.settle_memory(p, e, live).await
    }
    async fn figures_owed(&self) -> Result<Vec<AppSay>, ServerStoreError> {
        self.0.figures_owed().await
    }
    async fn says_of(&self, projects: &[ProjectId]) -> Result<Vec<AppSay>, ServerStoreError> {
        self.0.says_of(projects).await
    }
}

impl MoveStore for ReadBeforeAnotherPlaced {
    async fn book(&self, booking: Move) -> Result<bool, ServerStoreError> {
        self.0.book(booking).await
    }
    async fn book_drain(&self, booking: Move) -> Result<bool, ServerStoreError> {
        self.0.book_drain(booking).await
    }
    async fn book_even(
        &self,
        booking: Move,
        seen: &weft_domain::autoscale_even::EvenSeen,
    ) -> Result<bool, ServerStoreError> {
        self.0.book_even(booking, seen).await
    }
    async fn last_move(
        &self,
        p: &ProjectId,
        e: weft_domain::EnvTarget,
    ) -> Result<Option<Move>, ServerStoreError> {
        self.0.last_move(p, e).await
    }
    async fn cancelled_for_memory(
        &self,
        p: &ProjectId,
        e: weft_domain::EnvTarget,
        since: Timestamp,
    ) -> Result<Vec<Move>, ServerStoreError> {
        self.0.cancelled_for_memory(p, e, since).await
    }
    async fn advance(
        &self,
        id: &MoveId,
        event: MoveEvent,
        now: Timestamp,
        why: Option<&str>,
    ) -> Result<bool, ServerStoreError> {
        self.0.advance(id, event, now, why).await
    }
    async fn names_moved(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.names_moved(id, at).await
    }
    async fn lead(&self, id: &MoveId, at: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.lead(id, at).await
    }
    async fn moving(&self) -> Result<Vec<Move>, ServerStoreError> {
        self.0.moving().await
    }
    async fn find_move(&self, id: &MoveId) -> Result<Option<Move>, ServerStoreError> {
        self.0.find_move(id).await
    }
    async fn moves_off(&self, s: &ServerId) -> Result<Vec<Move>, ServerStoreError> {
        self.0.moves_off(s).await
    }
    async fn drained_by(&self, s: &ServerId) -> Result<Option<weft_domain::MoveCause>, ServerStoreError> {
        self.0.drained_by(s).await
    }
    async fn unread_on(&self, servers: &[ServerId]) -> Result<Vec<ServerId>, ServerStoreError> {
        self.0.unread_on(servers).await
    }
    async fn end_unread(
        &self,
        s: &ServerId,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<u32, ServerStoreError> {
        self.0.end_unread(s, cutoff, now, why).await
    }
    async fn fail_over(
        &self,
        app: &Placement,
        to: &ServerId,
        memory_mb: u64,
        cutoff: Timestamp,
        now: Timestamp,
        why: &str,
    ) -> Result<bool, ServerStoreError> {
        self.0.fail_over(app, to, memory_mb, cutoff, now, why).await
    }
}

impl SpreadStore for ReadBeforeAnotherPlaced {
    async fn spread(&self, spread: Spread, cutoff: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.spread(spread, cutoff).await
    }
    async fn advance_spread(
        &self,
        p: &ProjectId,
        s: &ServerId,
        e: SpreadEvent,
    ) -> Result<bool, ServerStoreError> {
        self.0.advance_spread(p, s, e).await
    }
    async fn names_left(&self, p: &ProjectId, s: &ServerId, at: Timestamp) -> Result<bool, ServerStoreError> {
        self.0.names_left(p, s, at).await
    }
    async fn drop_on(&self, s: &ServerId, cutoff: Timestamp) -> Result<u32, ServerStoreError> {
        self.0.drop_on(s, cutoff).await
    }
    async fn spreads(&self) -> Result<Vec<Spread>, ServerStoreError> {
        self.0.spreads().await
    }
}

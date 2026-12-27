//! Which app a draining server gives up next, and the server it moves to (decision 0071).

use weft_domain::moves::{busy, with_bookings};
use weft_domain::spreads::with_spreads;
use weft_domain::{EnvTarget, MoveCause, Need, Placement, ServerId, capacities, known_to_differ, place};
use weft_ports::{
    ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore, TellsOfMoves,
    TellsOfServers,
};

use crate::moving::{MoveError, Moving};
use crate::pinned::pinned_productions;

/// The next app a draining server gives up, the server it moves to, and what it needs there.
#[derive(Debug)]
pub(crate) struct Next {
    pub(crate) app: Placement,
    pub(crate) to: ServerId,
    pub(crate) memory_mb: u64,
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// The next app placed on `from` that is not moving, and the server it would move to; `None` while `from` leaves
    /// or takes another app, or runs none. The autoscaler's drain passes by a server known to have another kind of
    /// processor than `from`, where the app's build may not run (decision 0094), and one that would give the app less
    /// memory than it has (decision 0257); a person's chooses among them all.
    pub(crate) async fn target_for_next(
        &self,
        from: &ServerId,
        cause: MoveCause,
    ) -> Result<Option<Next>, MoveError> {
        let moving = self.servers.moving_in(self.team).await?;
        if busy(from, &moving) {
            return Ok(None);
        }
        let spreads = self.servers.spreads_in(self.team).await?;
        let placements = self.servers.placements_in(self.team).await?;
        let in_flight = |p: &&Placement| moving.iter().any(|m| m.phase.in_flight() && m.of(p));
        let Some(next) = placements.iter().filter(|p| &p.server == from).find(|p| !in_flight(p)).cloned()
        else {
            return Ok(None);
        };
        if cause == MoveCause::Autoscaler && next.environment == EnvTarget::Production {
            let its = std::slice::from_ref(&next.project);
            let pinned = pinned_productions(self.domains, its, self.published).await?;
            if let Some(domain) = pinned.get(&next.project).and_then(|domains| domains.first()) {
                let app = self.app(&next.project, next.environment).await?;
                return Err(MoveError::Pinned { server: from.to_string(), app, domain: domain.to_string() });
            }
        }
        let records = self.servers.list(self.team).await?;
        let room = with_bookings(capacities(&records, &placements, None, self.clock.now()), &moving);
        // No move takes an app onto a server that runs a spread of it, which the store refuses (decision 0178).
        let spread_on = |id: &ServerId| {
            next.environment == EnvTarget::Production
                && spreads.iter().any(|s| s.project == next.project && &s.server == id)
        };
        let room: Vec<_> = with_spreads(room, &spreads)
            .into_iter()
            .filter(|c| &c.id != from && !busy(&c.id, &moving) && !spread_on(&c.id))
            .collect();
        let need = Need::running_with(next.environment, next.memory_mb);
        let kind = |id: &ServerId| records.iter().find(|r| &r.id == id).and_then(|r| r.arch);
        let runs_its_build =
            |id: &ServerId| cause != MoveCause::Autoscaler || !known_to_differ(kind(from), kind(id));
        let there = |id: &ServerId| room.iter().find(|c| &c.id == id).map_or(0, |c| need.memory_on(c));
        let keeps_its_memory = |id: &ServerId| cause != MoveCause::Autoscaler || there(id) >= next.memory_mb;
        let may = |id: &ServerId| runs_its_build(id) && keeps_its_memory(id);
        let fitting: Vec<_> = room.iter().filter(|c| may(&c.id)).cloned().collect();
        if let Ok(to) = place(&need, &fitting) {
            return Ok(Some(Next { memory_mb: there(&to), app: next, to }));
        }
        let why = match place(&need, &room) {
            Ok(other) if !runs_its_build(&other) => {
                format!("{other} has room, but another kind of processor than {from}")
            }
            Ok(other) => format!(
                "{other} has room, but only for {} MB and not {} MB: its agent is from before memory settings",
                there(&other),
                next.memory_mb
            ),
            Err(why) => why.to_string(),
        };
        let app = self.app(&next.project, next.environment).await?;
        Err(MoveError::FitsNowhere { server: from.to_string(), app, why })
    }
}

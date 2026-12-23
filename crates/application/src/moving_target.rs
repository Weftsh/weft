//! Which app a draining server gives up next, and the server it moves to (decision 0071).

use weft_domain::moves::{busy, with_bookings};
use weft_domain::spreads::with_spreads;
use weft_domain::{EnvTarget, MoveCause, Need, Placement, ServerId, capacities, known_to_differ, place};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::moving::{MoveError, Moving};
use crate::pinned::pinned_productions;

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// The next app placed on `from` that is not moving, and the server it would move to; `None` while `from` leaves
    /// or takes another app, or runs none. The autoscaler's drain passes by a server known to have another kind of
    /// processor than `from`, where the app's build may not run (decision 0094); a person's chooses among them all.
    pub(crate) async fn target_for_next(
        &self,
        from: &ServerId,
        cause: MoveCause,
    ) -> Result<Option<(Placement, ServerId)>, MoveError> {
        let moving = self.servers.moving().await?;
        if busy(from, &moving) {
            return Ok(None);
        }
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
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
        let need = Need { memory_mb: next.memory_mb, ..Need::for_environment(next.environment) };
        let kind = |id: &ServerId| records.iter().find(|r| &r.id == id).and_then(|r| r.arch);
        let runs_its_build =
            |id: &ServerId| cause != MoveCause::Autoscaler || !known_to_differ(kind(from), kind(id));
        let fitting: Vec<_> = room.iter().filter(|c| runs_its_build(&c.id)).cloned().collect();
        if let Ok(to) = place(&need, &fitting) {
            return Ok(Some((next, to)));
        }
        let why = match place(&need, &room) {
            Ok(other) => format!("{other} has room, but another kind of processor than {from}"),
            Err(why) => why.to_string(),
        };
        let app = self.app(&next.project, next.environment).await?;
        Err(MoveError::FitsNowhere { server: from.to_string(), app, why })
    }
}

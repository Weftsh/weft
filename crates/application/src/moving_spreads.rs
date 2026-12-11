//! Leaving spreads taken a step on by the moves loop (decision 0178, `specs/tla/Spreads.tla`): where Weft publishes
//! no names, the first look at a leaving spread records that its names have left it, as a move's `names_at` is; and
//! a spread whose names left it a leaving window ago, every other server running the app having called in since, is
//! gone, so its server's next routing table drops the app and its agent stops it.

use weft_domain::{EnvTarget, ServerRecord, SpreadEvent, SpreadPhase, Timestamp};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::moving::{MoveError, Moving};

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// One turn over the team's leaving spreads, judged against `records` (the team's servers) at `now`. Whether
    /// one went: that changes its server's routing table.
    pub(crate) async fn step_spreads(
        &self,
        names_published: bool,
        records: &[ServerRecord],
        now: Timestamp,
    ) -> Result<bool, MoveError> {
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
        let mut gone = false;
        for spread in spreads.iter().filter(|s| &s.team == self.team && s.phase == SpreadPhase::Leaving) {
            if spread.left_at.is_none() {
                if !names_published {
                    self.servers.names_left(&spread.project, &spread.server, now).await?;
                }
                continue;
            }
            let home = placements
                .iter()
                .find(|p| p.project == spread.project && p.environment == EnvTarget::Production)
                .map(|p| &p.server);
            let runs = |record: &ServerRecord| {
                Some(&record.id) == home
                    || spreads
                        .iter()
                        .any(|o| o.project == spread.project && o.server == record.id && o.phase.runs())
            };
            let others: Vec<Timestamp> =
                records.iter().filter(|r| r.id != spread.server && runs(r)).map(|r| r.last_seen).collect();
            if spread.may_go(now, &others)
                && self.servers.advance_spread(&spread.project, &spread.server, SpreadEvent::Gone).await?
            {
                gone = true;
            }
        }
        Ok(gone)
    }
}

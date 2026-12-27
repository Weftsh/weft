//! Leaving spreads taken a step on by the moves loop (decision 0178, `specs/tla/Spreads.tla`): where Weft publishes
//! no names, the first look at a leaving spread records that its names have left it, as a move's `names_at` is; and
//! a spread whose names left it a leaving window ago, every other server running the app having called in since, is
//! gone, so its server's next routing table drops the app and its agent stops it. The spreads of a project that
//! spreads no more, private or taken down, are ended first.

use weft_domain::{EnvTarget, ProjectId, ServerRecord, SpreadEvent, SpreadPhase, Timestamp};
use weft_ports::{
    AbuseStore, ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore,
};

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
    /// Ends the team's spreads, starting or serving, of projects whose productions spread no more: a private one runs on
    /// its home alone (decision 0167), and nothing of one taken down runs (decision 0089). No routing table names such a
    /// spread, so its app is stopped there already, while the row held the server's memory and passed for a copy that
    /// serves. Whether it ended any.
    pub async fn end_unrouted_spreads(&self, abuse: &(impl AbuseStore + ?Sized)) -> Result<bool, MoveError> {
        let mut spreads = self.servers.spreads_in(self.team).await?;
        spreads.retain(|s| matches!(s.phase, SpreadPhase::Starting | SpreadPhase::Serving));
        if spreads.is_empty() {
            return Ok(false);
        }
        let mut open = self.projects.list(self.team).await?;
        open.retain(|project| !project.access.private);
        let ids: Vec<ProjectId> = open.into_iter().map(|project| project.id).collect();
        let down = abuse.taken_down_of(&ids).await?;
        let may_spread =
            |id: &ProjectId| ids.contains(id) && !down.iter().any(|takedown| &takedown.project == id);
        let mut ended = false;
        for spread in spreads.iter().filter(|s| !may_spread(&s.project)) {
            ended |= self.servers.advance_spread(&spread.project, &spread.server, SpreadEvent::End).await?;
        }
        Ok(ended)
    }

    /// One turn over the team's leaving spreads, judged against `records` (the team's servers) at `now`. Whether
    /// one went: that changes its server's routing table.
    pub(crate) async fn step_spreads(
        &self,
        names_published: bool,
        records: &[ServerRecord],
        now: Timestamp,
    ) -> Result<bool, MoveError> {
        let spreads = self.servers.spreads_in(self.team).await?;
        let placements = self.servers.placements_in(self.team).await?;
        let mut gone = false;
        for spread in spreads.iter().filter(|s| s.phase == SpreadPhase::Leaving) {
            if spread.left_at.is_none() {
                if !names_published {
                    let stamped = self.servers.names_left(&spread.project, &spread.server, now).await?;
                    if !stamped {
                        // Already stamped, or the spread moved on: a later turn reads again.
                    }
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

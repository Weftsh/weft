//! Services backed up by themselves, each at the times its schedule names (decision 0214; `specs/tla/ServiceOps.tla`). Any
//! number of control planes look: the store lets one of them begin what is due, and moves it on in the same step.

use weft_domain::marketplace::{BackupRecord, MarketplaceName};
use weft_domain::{BackupId, ServiceWorkId, TeamId};
use weft_ports::{Clock, Ids, ScheduledBackups};

use super::{Marketplace, MarketplaceError, unavailable};

/// The turn one service was given by a look.
#[derive(Debug, PartialEq, Eq)]
pub struct BackupTurn {
    pub team: TeamId,
    pub service: MarketplaceName,
    /// The backup it began, if any: none where the service does not run or has a backup or a restore in hand, whose time is
    /// passed over, and none where only work past its end was ended.
    pub began: Result<Option<BackupRecord>, MarketplaceError>,
}

impl<M, P, E, S, B, X, C, I, T> Marketplace<'_, M, P, E, S, B, X, C, I, T>
where
    M: ScheduledBackups,
    X: ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: ?Sized,
{
    /// Gives every service that is due now its turn, of every team. One whose turn fails keeps no other from its own, and
    /// is due still.
    pub async fn back_up_what_is_due(&self) -> Result<Vec<BackupTurn>, MarketplaceError> {
        let mut turns = Vec::new();
        for (team, service) in self.services.due(self.clock.now()).await? {
            let began = self.turn(&team, &service).await;
            turns.push(BackupTurn { team, service, began });
        }
        Ok(turns)
    }

    async fn turn(
        &self,
        team: &TeamId,
        service: &MarketplaceName,
    ) -> Result<Option<BackupRecord>, MarketplaceError> {
        let work = ServiceWorkId::parse(&self.ids.next("wrk")).map_err(unavailable)?;
        let backup = BackupId::parse(&self.ids.next("bak")).map_err(unavailable)?;
        Ok(self.services.take_turn(team, service, (work, backup), self.clock.now()).await?)
    }
}

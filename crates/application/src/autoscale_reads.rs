//! What a pass of the autoscaler reads once for every team it looks at (decision 1240), and hands each team's look as
//! that team's part. A look may begin long after its pass read, or wait for a slow cloud, so it never goes by rows that
//! have grown old: it reads its own team's again.

use std::slice::from_ref;
use std::time::Duration;

use weft_domain::{CloudServer, ServerRecord, TeamId, Timestamp};
use weft_ports::{Clock, CloudStore, ServerStore};

use crate::autoscaling::AutoscaleError;
use crate::clouds::CloudError;

/// The age at which rows are read again before a look goes by them.
pub const OLD_AFTER: Duration = Duration::from_secs(5);

/// The servers of some teams as a pass read them, and when.
#[derive(Debug, Clone)]
pub struct PoolRows {
    /// Before the first read, so that no row is older than it says.
    read_at: Timestamp,
    /// The servers made in a cloud.
    pub(crate) made: Vec<CloudServer>,
    /// Every server's record, the retired among them: without its record, a server made in a cloud reads as one that
    /// never called in.
    pub(crate) records: Vec<ServerRecord>,
}

impl PoolRows {
    /// Those of `teams`. What a cloud has made is read before the servers' records: one that calls in between the two
    /// then has its record, and is not taken for one that never did.
    pub async fn read(
        clouds: &impl CloudStore,
        servers: &impl ServerStore,
        clock: &(impl Clock + ?Sized),
        teams: &[TeamId],
    ) -> Result<Self, AutoscaleError> {
        let read_at = clock.now();
        let made = clouds.servers_of(teams).await.map_err(CloudError::from)?;
        let records = servers.list_of(teams).await?;
        Ok(Self { read_at, made, records })
    }

    /// `team`'s part, as old as the whole.
    pub fn of(&self, team: &TeamId) -> Self {
        Self {
            read_at: self.read_at,
            made: self.made.iter().filter(|server| &server.team == team).cloned().collect(),
            records: self.records.iter().filter(|record| &record.team == team).cloned().collect(),
        }
    }

    /// These, or `team`'s read again if they are old at `clock`'s now, or from after it: a clock that was set back says
    /// nothing of their age.
    pub(crate) async fn fresh(
        self,
        clouds: &impl CloudStore,
        servers: &impl ServerStore,
        clock: &(impl Clock + ?Sized),
        team: &TeamId,
    ) -> Result<Self, AutoscaleError> {
        if (self.read_at..self.read_at.plus(OLD_AFTER)).contains(&clock.now()) {
            return Ok(self);
        }
        Self::read(clouds, servers, clock, from_ref(team)).await
    }
}

//! What the autoscaler settles before it looks at the pool (`specs/tla/ServerLifecycle.tla`, decision 0038):
//! reservations whose provider answer was lost, found or freed by listing the provider; and servers whose agent
//! never called in by their boot deadline, given up on with a tombstone (`ServerStore::bury`) so that the next
//! pass destroys them, and so that they stop holding the autoscaler in "a server is booting".

use weft_domain::{Activity, CloudKind, CloudServer, ServerRecord, lost};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, Ids, JobQueue, ProjectStore, Sealer,
    ServerStore,
};

use crate::autoscaling::{AutoscaleError, Autoscaling};
use crate::clouds::CloudError;

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + weft_ports::MoveStore + weft_ports::SpreadStore + weft_ports::EdgeStore,
    Cl: CloudStore,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: weft_ports::DomainStore,
    Me: weft_ports::MetricStore,
    Dp: weft_ports::DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// The upkeep one pass does before deciding anything: what it did, in the activity log's words, if anything.
    pub(crate) async fn upkeep(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        made: &[CloudServer],
        records: &[ServerRecord],
    ) -> Result<Option<(String, String, bool)>, AutoscaleError> {
        let settled = self.cloud().settle(provider, kind, made, records).await?;
        if !settled.is_empty() {
            return Ok(Some(said(&settled)));
        }
        let now = self.clock.now();
        let record = |row: &CloudServer| records.iter().find(|r| r.id == row.id);
        for row in made.iter().filter(|row| lost(row, record(row), now)) {
            if self.servers.bury(&row.id, self.team, now).await? {
                let minutes = weft_domain::BOOT_DEADLINE.as_secs() / 60;
                return Ok(Some((
                    format!("gave up on {}", row.id),
                    format!(
                        "its agent never called in within {minutes} minutes of its creation; it will be destroyed"
                    ),
                    true,
                )));
            }
        }
        Ok(None)
    }

    /// Settles the reservations in `kinds`, the accounts Weft makes no server in by itself: a server a person asked for
    /// there is as real, and as billed, as one the autoscaler made. Nothing else is done in them.
    pub(crate) async fn settle_rest<'p, P: ComputeProvider + 'p>(
        &self,
        kinds: impl Iterator<Item = CloudKind>,
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        let records = self.servers.list(self.team).await?;
        let (mut settled, mut failed) = (Vec::new(), None);
        for kind in kinds {
            let Some(provider) = provider_for(kind) else { continue };
            match self.cloud().settle(provider, kind, &made, &records).await {
                Ok(done) => settled.extend(done),
                Err(error) => failed = Some(error),
            }
        }
        match (settled.is_empty(), failed) {
            (false, _) => self.write(&[], said(&settled), false).await,
            (true, Some(error)) => Err(error.into()),
            (true, None) => Ok(None),
        }
    }
}

/// What settling came to, in the activity log's words, and why it was asked.
fn said(settled: &[String]) -> (String, String, bool) {
    let why = "the cloud's answer to creating it never came, so the cloud was asked what it holds";
    (settled.join("; "), why.to_owned(), true)
}

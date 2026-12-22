//! What the autoscaler settles before it looks at the pool (`specs/tla/ServerLifecycle.tla`, decision 0038):
//! reservations whose provider answer was lost, found or freed by listing the provider; and servers whose agent
//! never called in by their boot deadline, given up on with a tombstone (`ServerStore::bury`) so that the next
//! pass destroys them, and so that they stop holding the autoscaler in "a server is booting".

use weft_domain::{CloudKind, CloudServer, ServerRecord, lost};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, Ids, JobQueue, ProjectStore, Sealer,
    ServerStore,
};

use crate::autoscaling::{AutoscaleError, Autoscaling};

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
            let why = "the cloud's answer to creating it never came, so the cloud was asked what it holds";
            return Ok(Some((settled.join("; "), why.to_owned(), true)));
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
}

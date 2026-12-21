//! A person removing a server Weft made in a cloud (decision 0063), as `specs/tla/ServerLifecycle.tla` has it: whatever
//! phase it is in, the machine is destroyed only once the server's record says it is retired, so an app is never left
//! on one that is gone, and a machine that may exist is never forgotten.

use weft_domain::{CloudServer, Connection, ServerRecord};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, DeploymentStore, DomainStore, EdgeStore,
    Ids, JobQueue, MetricStore, MoveStore, ProjectStore, Sealer, ServerStore, SpreadStore,
};

use crate::autoscaling::{AutoscaleError, Autoscaling};
use crate::clouds::CloudError;
use crate::server_removal::{Kept, retire_empty};

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + SpreadStore + EdgeStore,
    Cl: CloudStore,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: DomainStore,
    Me: MetricStore,
    Dp: DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Removes `server`, which Weft made: only one on which no app is placed, through the same compare-and-sets as the
    /// autoscaler (drained, then retired). One whose agent never called in is buried (`ServerStore::bury`), so that an
    /// agent calling in at that moment either keeps its server, which is then drained as any is, or finds it retired
    /// and is never placed on. And one whose provider never said whether it made it is settled first: it is asked what
    /// it holds, once no answer can still be on its way.
    pub async fn remove<P: ComputeProvider>(
        &self,
        provider: &P,
        server: &CloudServer,
    ) -> Result<(), AutoscaleError> {
        let Some(made) = self.settled(provider, server).await? else { return Ok(()) };
        if made.machine.is_none() {
            return Err(self.cloud().not_said_yet(&made).into());
        }
        let mut record = self.record_of(&made).await?;
        if record.is_none() && !self.servers.bury(&made.id, self.team, self.clock.now()).await? {
            // It called in just now.
            record = self.record_of(&made).await?;
        }
        if let Some(record) = record {
            retire_empty(self.servers, &record).await.map_err(|kept| match kept {
                Kept::RunsApps(apps) => AutoscaleError::RunsApps { server: made.id.to_string(), apps },
                Kept::Store(error) => AutoscaleError::Servers(error),
            })?;
        }
        self.destroy_server(provider, &made).await?;
        Ok(())
    }

    /// `server` with its machine's id, asked of the provider when its answer never came; nothing when the provider
    /// never made it, and it is forgotten. Its row is as it was while an answer may still be on its way, and a row with
    /// no machine is never destroyed (`Clouds::destroy_server`).
    async fn settled<P: ComputeProvider>(
        &self,
        provider: &P,
        server: &CloudServer,
    ) -> Result<Option<CloudServer>, AutoscaleError> {
        if server.machine.is_some() {
            return Ok(Some(server.clone()));
        }
        // An agent that calls in is on a machine, whatever the lists say. One that has gone quiet proves nothing: its
        // machine may have been deleted at the provider, and a person removing it then would be refused for good.
        let now = self.clock.now();
        let mut calling = self.servers.list(self.team).await?;
        calling.retain(|record| record.connection(now) == Connection::Online);
        self.cloud().settle(provider, server.kind, std::slice::from_ref(server), &calling).await?;
        let kept = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        Ok(kept.into_iter().find(|row| row.id == server.id))
    }

    async fn record_of(&self, server: &CloudServer) -> Result<Option<ServerRecord>, AutoscaleError> {
        Ok(self.servers.list(self.team).await?.into_iter().find(|record| record.id == server.id))
    }
}

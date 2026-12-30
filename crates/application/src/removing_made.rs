//! A person removing a server Weft made in a cloud (decision 0063), as `specs/tla/ServerLifecycle.tla` has it: whatever
//! phase it is in, the machine is destroyed only once the server's record says it is retired, so an app is never left
//! on one that is gone, and a machine that may exist is never forgotten.

use weft_domain::{CloudServer, Connection, ServerRecord, Standing, unsettled};
use weft_ports::{
    ActivityStore, AlertStore, Clock, ComputeProvider, DeploymentStore, DomainStore, EdgeStore, Ids,
    JobQueue, MetricStore, MoveStore, ProjectStore, Sealer, ServerStore, TellsOfClouds, TellsOfMoves,
    TellsOfServers, TellsOfSpreads,
};

use crate::autoscaling::{AutoscaleError, Autoscaling};
use crate::clouds::CloudError;
use crate::server_removal::{Kept, drain_empty, retire_drained, retire_empty};

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + MoveStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A> + TellsOfSpreads<A>,
    Cl: TellsOfClouds<A>,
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
    /// Removes `server`, which Weft made: only one on which no app is placed and no marketplace service is, through the same compare-and-sets as the
    /// autoscaler (drained, then retired). One whose agent never called in is buried (`ServerStore::bury`), so that an
    /// agent calling in at that moment either keeps its server, which is then drained as any is, or finds it retired
    /// and is never placed on. And one whose provider never said whether it made it is settled first: it is asked what
    /// it holds, once no answer can still be on its way.
    ///
    /// One the team's edge keeps is left draining, so that the edge hands its part on, and is retired by whoever asks
    /// once the address has left it: until then its agent goes on being told where the apps run (decision 0086).
    pub async fn remove<P: ComputeProvider>(
        &self,
        provider: &P,
        server: &CloudServer,
    ) -> Result<(), AutoscaleError> {
        let Some(mut made) = self.settled(provider, server).await? else { return Ok(()) };
        if made.machine.is_none() {
            self.retire_unlisted(&made).await?;
            let Some(found) = self.settled(provider, &made).await? else { return Ok(()) };
            made = found;
        }
        let mut record = self.record_of(&made).await?;
        if record.is_none() && !self.servers.bury(&made.id, self.team, self.clock.now()).await? {
            // It called in just now.
            record = self.record_of(&made).await?;
        }
        let Some(record) = record.filter(|r| r.standing != Standing::Retired) else {
            return Ok(self.destroy_server(provider, &made).await?);
        };
        let now = self.clock.now();
        drain_empty(self.servers, &record, now).await.map_err(|kept| still_on(&record, kept))?;
        let cloud = self.cloud();
        let leave = async {
            retire_drained(self.servers, &record, now).await.map_err(|kept| still_on(&record, kept))?;
            Ok(cloud.destroy_server(provider, &made).await?)
        };
        self.leaving(provider, &made, leave).await
    }

    /// Retires `made`, a reservation settling kept, so that settling frees it. Its agent called in, so its machine was
    /// made; no list shows it, and its agent has gone quiet, so it was deleted at the provider, say, and asking a person
    /// to try again would never end. An app may be placed on it all the same, and then it is kept as any server is.
    /// Refused while its agent calls in, or while the provider's answer may still be on its way.
    async fn retire_unlisted(&self, made: &CloudServer) -> Result<(), AutoscaleError> {
        let now = self.clock.now();
        match self.record_of(made).await? {
            Some(record) if unsettled(made, now) && record.connection(now) == Connection::Offline => {
                self.retire(&record).await
            }
            Some(_) if unsettled(made, now) => {
                let (kind, server) = (made.kind.as_str(), made.id.to_string());
                Err(CloudError::CallsInUnlisted { kind, server }.into())
            }
            _ => Err(self.cloud().not_said_yet(made).into()),
        }
    }

    async fn retire(&self, record: &ServerRecord) -> Result<(), AutoscaleError> {
        retire_empty(self.servers, record, self.clock.now()).await.map_err(|kept| still_on(record, kept))
    }

    /// `server` with its machine's id, asked of the provider when its answer never came; nothing when it has no such
    /// machine, and the reservation is freed (`Clouds::settle`, given every record of the team's, as an app may be
    /// placed on a server that has gone quiet). Its row is as it was while an answer may still be on its way, and a row
    /// with no machine is never destroyed (`Clouds::destroy_server`).
    async fn settled<P: ComputeProvider>(
        &self,
        provider: &P,
        server: &CloudServer,
    ) -> Result<Option<CloudServer>, AutoscaleError> {
        if server.machine.is_some() {
            return Ok(Some(server.clone()));
        }
        let records = self.servers.list(self.team).await?;
        self.cloud().settle(provider, server.kind, std::slice::from_ref(server), &records).await?;
        let kept = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        Ok(kept.into_iter().find(|row| row.id == server.id))
    }

    async fn record_of(&self, server: &CloudServer) -> Result<Option<ServerRecord>, AutoscaleError> {
        Ok(self.servers.list(self.team).await?.into_iter().find(|record| record.id == server.id))
    }
}

/// Why the server of `record` was kept, as the answer to who asked for its removal.
fn still_on(record: &ServerRecord, kept: Kept) -> AutoscaleError {
    match kept {
        Kept::RunsApps(apps) => AutoscaleError::RunsApps { server: record.id.to_string(), apps },
        Kept::HoldsServices(holds) => holds.into(),
        Kept::Store(error) => AutoscaleError::Servers(error),
    }
}

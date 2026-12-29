//! A server Weft made leaving the pool while its team's edge is on (decision 0086): retired, its agent is given no
//! routing table any more, and destroyed, nothing answers there. Neither happens while visitors may arrive at it.

use std::future::Future;

use weft_domain::{CloudServer, Timestamp};
use weft_ports::{
    ActivityStore, AlertStore, Clock, ComputeProvider, DeploymentStore, DomainStore, EdgeStore, Ids,
    JobQueue, MetricStore, ProjectStore, ProviderError, Sealer, ServerStore, TellsOfClouds, TellsOfMoves,
    TellsOfServers, TellsOfSpreads,
};

use crate::autoscaling::Autoscaling;
use crate::cloud_errors::lets_go;
use crate::clouds::CloudError;

/// Does `leave`, which retires `server` or destroys it, at `now`: not while the team's edge names it, nor while its
/// address is routed to it, or may come to be, and anybody is led there. With no holder there is none to wait for: the
/// names point at the servers themselves, and once resolvers know it the provider takes the address off the machine it
/// deletes, and the next holder is given it by the next pass. Read and acted on under the team's edge lock, as the
/// models' `Retire` and `Destroy` (`specs/tla/EdgeAddress.tla`, `specs/tla/EdgeGivenBack.tla`). `account`, the
/// token that opens the server's and what Weft made there, is asked for only where there is an edge to read.
pub(crate) async fn guarded<S, P, T, E>(
    servers: &S,
    provider: &P,
    account: impl Future<Output = Result<(String, Vec<CloudServer>), CloudError>>,
    server: &CloudServer,
    now: Timestamp,
    leave: impl Future<Output = Result<T, E>>,
) -> Result<T, E>
where
    S: EdgeStore,
    P: ComputeProvider,
    E: From<CloudError>,
{
    let unread = |error: weft_ports::ServerStoreError| CloudError::Unavailable(error.to_string());
    let held = servers.lock_edge(&server.team).await.map_err(unread)?;
    let outcome = async {
        let edge = servers.edge(&server.team).await.map_err(unread)?;
        if let Some(edge) = edge.filter(|e| e.cloud == server.kind) {
            let (token, made) = account.await?;
            let arrives = match provider.address(&token, &edge.address_id).await {
                // As the next pass will write it down (`crate::edge_moves`).
                Ok(address) => {
                    let to = address.routed_to.as_deref();
                    let there = |m: &&CloudServer| {
                        m.kind == edge.cloud && to.is_some() && m.machine.as_ref().map(|id| id.as_str()) == to
                    };
                    edge.routes_read(made.iter().find(there).map(|m| &m.id)).contains(&server.id)
                }
                // Deleted at the provider: it leads nowhere, whatever the record says of it.
                Err(ProviderError::NotFound(_)) => false,
                Err(error) => return Err(CloudError::from(error).into()),
            };
            if edge.names(&server.id) || (arrives && edge.leads_somebody(now)) {
                let (server, address) = (server.id.to_string(), edge.address);
                return Err(CloudError::InEdge { server, address, when: lets_go(&edge) }.into());
            }
        }
        leave.await
    }
    .await;
    servers.unlock_edge(held).await;
    outcome
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A> + TellsOfSpreads<A>,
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
    /// Destroys `server`, retired already, but not while the team's edge keeps it (`leaving`).
    pub(crate) async fn destroy_server(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
    ) -> Result<(), CloudError> {
        self.leaving(provider, server, self.cloud().destroy_server(provider, server)).await
    }

    /// Does `leave`, which retires `server` or destroys it, but not while the team's edge names it or its address leads
    /// visitors to it (`guarded`).
    pub(crate) async fn leaving<T, E: From<CloudError>>(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        leave: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let cloud = self.cloud();
        let account = async {
            let (_, token) = cloud.account(server.kind).await?;
            Ok((token, self.clouds.servers(self.team).await?))
        };
        guarded(self.servers, provider, account, server, self.clock.now(), leave).await
    }
}

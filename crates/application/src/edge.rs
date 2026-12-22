//! A team's edge (decision 0086, `specs/tla/EdgeAddress.tla`): one address its provider moves between its servers in
//! a connected cloud account, the holder (to which it is routed) and, once a second eligible server is online, the
//! standby. Turning it on asks the provider for the address and records it with the server (or two servers) chosen
//! as placement chooses; turning it off points
//! every name back at its server, and the address is given back once resolvers have let it go. Every half minute
//! each team's edge is looked at: a holder or standby that can no longer hold it is replaced by compare-and-set,
//! judged against the servers as they stand (`Edge::choose_servers`), and the provider is brought to the record under
//! the team's edge lock (`Edge::bring_provider`), as a server's destroy reads and acts under it (`guarded`).

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;
use std::collections::BTreeMap;
use std::future::Future;

use weft_domain::edge::{changed, choose, sort_out, turned_off, turned_on};
use weft_domain::{Activity, CloudKind, CloudServer, EdgeRecord, ServerId, TeamId, Unfit};
use weft_ports::{
    ActivityStore, ActivityStoreError, Clock, CloudStore, ComputeProvider, EdgeStore, EdgeWritten, Ids,
    ProviderError, Sealer, ServerStore, ServerStoreError,
};

use crate::clouds::{CloudError, Clouds};

/// Who an edge's entries in the activity log are from.
pub const EDGE: &str = "edge";

/// What a provider is told an address is for, where it names them.
fn label(team: &TeamId) -> String {
    format!("weft-edge-{team}")
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EdgeError {
    #[error(transparent)]
    Clouds(#[from] CloudError),
    #[error(
        "edge mode needs at least one of your servers in {kind} that is online and takes production: none are"
    )]
    TooFew { kind: &'static str },
    #[error("edge mode is on already: every app answers at {0}")]
    AlreadyOn(IpAddr),
    #[error("edge mode is turning off: {address} is given back at {at}, and it can be turned on again then")]
    TurningOff { address: IpAddr, at: String },
    #[error("edge mode is off: turn it on with `weft edge enable --cloud <provider>`")]
    Off,
    #[error("{server} stopped standing active as edge mode was turned on: try again")]
    Changed { server: ServerId },
    #[error("edge mode changed just now: try again")]
    Busy,
    #[error("{kind} refused the edge address: {error}")]
    Provider { kind: &'static str, error: ProviderError },
    #[error("the edge cannot be read right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for EdgeError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<ActivityStoreError> for EdgeError {
    fn from(error: ActivityStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// One team's edge, read and changed with that team's account and log.
#[derive(Debug)]
pub struct Edge<'a, S, Cl, A, X: ?Sized, I: ?Sized, C: ?Sized> {
    pub team: &'a TeamId,
    pub servers: &'a S,
    pub clouds: &'a Cl,
    pub activity: &'a A,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
}

/// The team's servers in one account as edge mode sees them: those that may hold the address in placement's order,
/// why each other may not, and the servers Weft made there.
pub(crate) struct Sorted {
    pub fit: Vec<ServerId>,
    pub unfit: BTreeMap<ServerId, Unfit>,
    pub made: Vec<CloudServer>,
}

impl<S, Cl, A, X, I, C> Edge<'_, S, Cl, A, X, I, C>
where
    S: ServerStore + EdgeStore,
    Cl: CloudStore,
    A: ActivityStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    fn cloud(&self) -> Clouds<'_, Cl, X, I, C> {
        Clouds { team: self.team, store: self.clouds, sealer: self.sealer, ids: self.ids, clock: self.clock }
    }

    /// The team's edge, if it has one.
    pub async fn get(&self) -> Result<Option<EdgeRecord>, EdgeError> {
        Ok(self.servers.edge(self.team).await?)
    }

    pub(crate) async fn sorted(&self, kind: CloudKind) -> Result<Sorted, EdgeError> {
        let made: Vec<CloudServer> = self
            .clouds
            .servers(self.team)
            .await
            .map_err(CloudError::from)?
            .into_iter()
            .filter(|s| s.kind == kind)
            .collect();
        let records = self.servers.list(self.team).await?;
        let placements = self.servers.placements().await?;
        let ids: Vec<ServerId> = made.iter().map(|m| m.id.clone()).collect();
        let (fit, unfit) = sort_out(&records, &placements, &ids, kind, self.clock.now());
        Ok(Sorted { fit, unfit, made })
    }

    /// Turns edge mode on in `kind`'s account: an address from the provider, on the server there with the most room
    /// that may hold it (and a standby from the next fit server, when one exists), routed to the holder. Refused
    /// when no server in the account can hold it, and while the team has an edge already.
    pub async fn enable(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
    ) -> Result<EdgeRecord, EdgeError> {
        if let Some(edge) = self.servers.edge(self.team).await? {
            return Err(on_already(&edge));
        }
        let (account, token) = self.cloud().account(kind).await?;
        let sorted = self.sorted(kind).await?;
        let (Some(holder), standby) = choose(None, None, &sorted.fit) else {
            return Err(EdgeError::TooFew { kind: kind.as_str() });
        };
        let refused = |error| EdgeError::Provider { kind: kind.as_str(), error };
        let address =
            provider.create_address(&token, &account.region, &label(self.team)).await.map_err(refused)?;
        let record = EdgeRecord {
            team: self.team.clone(),
            cloud: kind,
            address_id: address.id.clone(),
            address: address.address,
            holder: Some(holder.clone()),
            standby: standby.clone(),
            revision: 0,
            since: self.clock.now(),
            ending: None,
        };
        let started = match self.servers.start_edge(&record).await {
            Ok(EdgeWritten::Done(started)) => started,
            outcome => {
                // Not kept, so given back: the provider bills an address while it is held.
                let _ = provider.delete_address(&token, &address.id).await;
                return Err(match outcome? {
                    EdgeWritten::NotActive(server) => EdgeError::Changed { server },
                    _ => {
                        self.servers.edge(self.team).await?.map_or(EdgeError::Busy, |edge| on_already(&edge))
                    }
                });
            }
        };
        let (what, why) = turned_on(started.address, &holder, standby.as_ref());
        self.log(what, why).await?;
        // A route that fails now is made by the next look.
        let _ = self.reconcile(provider, &token, &sorted.made).await;
        Ok(started)
    }

    /// Turns edge mode off: every name points at its server again from now, and the address is given back two TTLs
    /// later. The edge as it now stands.
    pub async fn disable(&self) -> Result<EdgeRecord, EdgeError> {
        for _ in 0..3 {
            let Some(edge) = self.servers.edge(self.team).await? else { return Err(EdgeError::Off) };
            if !edge.on() {
                return Ok(edge);
            }
            if let EdgeWritten::Done(ended) =
                self.servers.end_edge(self.team, edge.revision, self.clock.now()).await?
            {
                let (what, why) = turned_off(ended.address);
                self.log(what, why).await?;
                return Ok(ended);
            }
        }
        Err(EdgeError::Busy)
    }

    /// Disconnects `kind`'s account, unless the team's edge address is there, on or not yet given back: only the
    /// account's token gives it back, and an address never given back is billed for ever and keeps edge mode from
    /// being turned on again. Read and acted on under the team's edge lock, as a destroy is (`guarded`).
    pub async fn disconnect(&self, kind: CloudKind) -> Result<(), CloudError> {
        let unavailable = |error: ServerStoreError| CloudError::Unavailable(error.to_string());
        let held = self.servers.lock_edge(self.team).await.map_err(unavailable)?;
        let outcome = async {
            let edge = self.servers.edge(self.team).await.map_err(unavailable)?;
            if let Some(edge) = edge.filter(|edge| edge.cloud == kind) {
                let until = edge.given_back_at().map(|at| at.iso8601());
                return Err(CloudError::HoldsEdge { kind: kind.as_str(), address: edge.address, until });
            }
            self.cloud().disconnect(kind).await
        }
        .await;
        self.servers.unlock_edge(held).await;
        outcome
    }

    /// The first half of a look at the team's edge, while it is on: a holder or standby that can no longer hold the
    /// address is replaced. What it wrote in the activity log. It reads and writes the store alone, so it waits on no
    /// provider, and on no other team's.
    pub async fn choose_servers(&self) -> Result<Vec<Activity>, EdgeError> {
        let edge = self.servers.edge(self.team).await?;
        let Some(edge) = edge.filter(EdgeRecord::on) else { return Ok(Vec::new()) };
        let sorted = self.sorted(edge.cloud).await?;
        let (holder, standby) = choose(edge.holder.as_ref(), edge.standby.as_ref(), &sorted.fit);
        let mut told = Vec::new();
        if (holder.as_ref(), standby.as_ref()) != (edge.holder.as_ref(), edge.standby.as_ref()) {
            let written =
                self.servers.choose_edge(self.team, edge.revision, holder.as_ref(), standby.as_ref()).await?;
            let unfit = |server: &ServerId| sorted.unfit.get(server).copied();
            if let (EdgeWritten::Done(_), Some((what, why))) =
                (written, changed(&edge, holder.as_ref(), standby.as_ref(), &unfit))
            {
                told.push(self.log(what, why).await?);
            }
        }
        Ok(told)
    }

    /// The other half: the provider is brought to the record, and the address of an edge turned off is given back once
    /// its time comes. It holds the team's edge lock for as long as the provider takes to answer.
    pub async fn bring_provider(&self, provider: &impl ComputeProvider) -> Result<(), EdgeError> {
        let Some(edge) = self.servers.edge(self.team).await? else { return Ok(()) };
        let (_, token) = self.cloud().account(edge.cloud).await?;
        if let Some(at) = edge.given_back_at() {
            return if self.clock.now() >= at {
                self.give_back(provider, &token, &edge).await
            } else {
                Ok(())
            };
        }
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        self.reconcile(provider, &token, &made)
            .await
            .map_err(|error| EdgeError::Provider { kind: edge.cloud.as_str(), error })
    }

    /// Under the team's edge lock, reads the holder and routes the address to it where the provider routes it
    /// elsewhere (the model's `Reconcile`). Nothing while the edge is off or no server holds it.
    async fn reconcile(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        made: &[CloudServer],
    ) -> Result<(), ProviderError> {
        let Ok(held) = self.servers.lock_edge(self.team).await else {
            return Err(ProviderError::Unavailable("the edge lock cannot be taken right now".to_owned()));
        };
        let routed = async {
            let Ok(Some(edge)) = self.servers.edge(self.team).await else { return Ok(()) };
            let holder = edge.holder.as_ref().and_then(|h| made.iter().find(|m| &m.id == h));
            let Some(machine) = holder.and_then(|h| h.machine.as_ref()).filter(|_| edge.on()) else {
                return Ok(());
            };
            let now = provider.address(token, &edge.address_id).await?;
            if now.routed_to.as_deref() == Some(machine.as_str()) {
                return Ok(());
            }
            provider.route_address(token, &edge.address_id, machine.as_str()).await
        }
        .await;
        self.servers.unlock_edge(held).await;
        routed
    }

    /// Under the team's edge lock, gives the address back to the provider (one it no longer has counts as given back)
    /// and forgets the edge.
    async fn give_back(
        &self,
        provider: &impl ComputeProvider,
        token: &str,
        edge: &EdgeRecord,
    ) -> Result<(), EdgeError> {
        let held = self.servers.lock_edge(self.team).await?;
        let given = match provider.delete_address(token, &edge.address_id).await {
            Ok(()) | Err(ProviderError::NotFound(_)) => {
                self.servers.forget_edge(self.team, edge.revision).await.map(|_| ()).map_err(EdgeError::from)
            }
            Err(error) => Err(EdgeError::Provider { kind: edge.cloud.as_str(), error }),
        };
        self.servers.unlock_edge(held).await;
        given
    }

    async fn log(&self, what: String, why: String) -> Result<Activity, EdgeError> {
        let entry = Activity {
            team: self.team.clone(),
            at: self.clock.now(),
            by: EDGE.to_owned(),
            what,
            why,
            done: true,
        };
        self.activity.record(entry.clone()).await?;
        Ok(entry)
    }
}

/// Why a team with an edge cannot turn another on.
fn on_already(edge: &EdgeRecord) -> EdgeError {
    match edge.given_back_at() {
        Some(at) => EdgeError::TurningOff { address: edge.address, at: at.iso8601() },
        None => EdgeError::AlreadyOn(edge.address),
    }
}

/// Whether `server`, about to be destroyed, may go: not while the team's edge names it, nor while its address is
/// routed to it. Read and acted on under the team's edge lock, with `destroy`, as the model's `Destroy`.
pub(crate) async fn guarded<S, P, T>(
    servers: &S,
    provider: &P,
    token: &str,
    server: &CloudServer,
    destroy: impl Future<Output = Result<T, CloudError>>,
) -> Result<T, CloudError>
where
    S: EdgeStore,
    P: ComputeProvider,
{
    let held = servers.lock_edge(&server.team).await.map_err(|e| CloudError::Unavailable(e.to_string()))?;
    let outcome = async {
        let edge = servers.edge(&server.team).await.map_err(|e| CloudError::Unavailable(e.to_string()))?;
        if let Some(edge) = edge.filter(|e| e.cloud == server.kind) {
            let routed_here = match provider.address(token, &edge.address_id).await {
                Ok(address) => address
                    .routed_to
                    .is_some_and(|to| server.machine.as_ref().is_some_and(|m| m.as_str() == to)),
                Err(ProviderError::NotFound(_)) => false,
                Err(error) => return Err(error.into()),
            };
            if edge.names(&server.id) || routed_here {
                return Err(CloudError::InEdge { server: server.id.to_string(), address: edge.address });
            }
        }
        destroy.await
    }
    .await;
    servers.unlock_edge(held).await;
    outcome
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;

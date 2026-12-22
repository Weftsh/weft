//! A team's edge (decision 0086, `specs/tla/EdgeAddress.tla`): one address its provider moves between its servers in
//! a connected cloud account, the holder (to which it is routed) and, once a second eligible server is online, the
//! standby. Turning it on (`crate::edge_on`) asks the provider for the address and records it with the server (or two
//! servers) chosen as placement chooses; turning it off points every name back at its server, and the address is given
//! back once resolvers have let it go. Every half minute each team's edge is looked at: a holder or standby that can no
//! longer hold it is replaced by compare-and-set, judged against the servers as they stand (`Edge::choose_servers`), and
//! the provider is brought to the record under the team's edge lock (`Edge::bring_provider`), as a server's destroy
//! reads and acts under it (`guarded`).

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;
use std::collections::BTreeMap;
use std::future::Future;

use weft_domain::edge::{changed, choose, not_routed, sort_out, turned_off};
use weft_domain::{Activity, CloudKind, CloudServer, EdgeRecord, ServerId, TeamId, Timestamp, Unfit};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore,
    EdgeWritten, Ids, ProviderError, Sealer, ServerStore, ServerStoreError,
};

use crate::cloud_errors::lets_go;
use crate::clouds::{CloudError, Clouds};

/// Who an edge's entries in the activity log are from.
pub const EDGE: &str = "edge";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EdgeError {
    #[error(transparent)]
    Clouds(#[from] CloudError),
    #[error(
        "edge mode needs at least one of your servers in {kind} that is online and takes production: none are{why}"
    )]
    TooFew {
        kind: &'static str,
        /// Why each server in the account cannot, after `: `; empty with no server there.
        why: String,
    },
    #[error("edge mode is on already: every app answers at {0}")]
    AlreadyOn(IpAddr),
    #[error("edge mode is turning off: {address} is given back {when}, and it can be turned on again then")]
    TurningOff { address: IpAddr, when: String },
    #[error("edge mode is off: turn it on with `weft edge enable --cloud <provider>`")]
    Off,
    #[error("{server} stopped standing active as edge mode was turned on: try again")]
    Changed { server: ServerId },
    #[error("edge mode changed just now: try again")]
    Busy,
    #[error("{kind} refused the edge address: {error}")]
    Provider { kind: &'static str, error: ProviderError },
    #[error(
        "{kind} did not answer when it was asked for an edge address, and bills it if it made one: {next}. Edge mode can \
         be turned on again now: {error}"
    )]
    NoAnswer {
        kind: &'static str,
        /// What Weft does about the address (`EdgeAsked::looked_for`).
        next: String,
        error: ProviderError,
    },
    #[error(
        "{why}. And {kind} did not take back {address}, the address made for it, which it bills until it does: {error}. \
         Weft tries again every half minute; if it cannot, delete the address in {kind}'s console"
    )]
    NotGivenBack { why: Box<EdgeError>, kind: &'static str, address: IpAddr, error: ProviderError },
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
    /// Whether this control plane publishes Weft's names, which an address turned off then waits for.
    pub published: bool,
}

/// The team's servers in one account as edge mode sees them: those that may hold the address in placement's order,
/// why each other may not, and the servers Weft made there.
pub(crate) struct Sorted {
    pub fit: Vec<ServerId>,
    pub unfit: BTreeMap<ServerId, Unfit>,
    pub made: Vec<CloudServer>,
}

impl Sorted {
    /// That no server of `kind`'s account may hold the address, and why each of them may not.
    pub(crate) fn too_few(&self, kind: CloudKind) -> EdgeError {
        let why = |made: &CloudServer| self.unfit.get(&made.id).map(|unfit| unfit.why(&made.id));
        let why: Vec<String> = self.made.iter().filter_map(why).collect();
        let why = if why.is_empty() { String::new() } else { format!(": {}", why.join("; ")) };
        EdgeError::TooFew { kind: kind.as_str(), why }
    }
}

impl<S, Cl, A, X, I, C> Edge<'_, S, Cl, A, X, I, C>
where
    S: ServerStore + EdgeStore,
    Cl: CloudStore,
    A: ActivityStore + AlertStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    pub(crate) fn cloud(&self) -> Clouds<'_, Cl, X, I, C> {
        Clouds { team: self.team, store: self.clouds, sealer: self.sealer, ids: self.ids, clock: self.clock }
    }

    /// The team's edge, if it has one.
    pub async fn get(&self) -> Result<Option<EdgeRecord>, EdgeError> {
        Ok(self.servers.edge(self.team).await?)
    }

    /// For an address made in `region`; where that is not known (`made_in`), in its holder's.
    pub(crate) async fn sorted(
        &self,
        kind: CloudKind,
        region: Option<&str>,
        holder: Option<&ServerId>,
    ) -> Result<Sorted, EdgeError> {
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
        let held_in = || made.iter().find(|m| Some(&m.id) == holder).map(|m| m.region.as_str());
        let region = region.or_else(held_in);
        let (fit, unfit) = sort_out(&records, &placements, &made, kind, region, self.clock.now());
        Ok(Sorted { fit, unfit, made })
    }

    /// Turns edge mode off: the next pass over the team's names points each at its server again, and the address is given
    /// back two TTLs after that. The edge as it now stands.
    pub async fn disable(&self) -> Result<EdgeRecord, EdgeError> {
        for _ in 0..3 {
            let Some(edge) = self.servers.edge(self.team).await? else { return Err(EdgeError::Off) };
            if !edge.on() {
                return self.left_if_unpublished(edge).await;
            }
            if let EdgeWritten::Done(ended) =
                self.servers.end_edge(self.team, edge.revision, self.clock.now()).await?
            {
                let (what, why) = turned_off(ended.address);
                self.log(what, why).await?;
                return self.left_if_unpublished(ended).await;
            }
        }
        Err(EdgeError::Busy)
    }

    /// Where Weft publishes no names, none leads to an address where none belongs, and no pass over them will say so.
    async fn left_if_unpublished(&self, edge: EdgeRecord) -> Result<EdgeRecord, EdgeError> {
        if self.published || edge.has_names() || edge.names_left.is_some() {
            return Ok(edge);
        }
        let now = self.clock.now();
        self.servers.edge_names_left(&edge, now).await?;
        Ok(EdgeRecord { names_left: Some(now), ..edge })
    }

    /// Disconnects `kind`'s account, unless the team's edge address is there, on or not yet given back: only the
    /// account's token gives it back, and an address never given back is billed for ever and keeps edge mode from
    /// being turned on again. An address asked for that no edge holds is given back with the token as it goes. Read and
    /// acted on under the team's edge lock, as a destroy is (`guarded`).
    pub async fn disconnect(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
    ) -> Result<(), CloudError> {
        let unavailable = |error: ServerStoreError| CloudError::Unavailable(error.to_string());
        let held = self.servers.lock_edge(self.team).await.map_err(unavailable)?;
        let outcome = async {
            let edge = self.servers.edge(self.team).await.map_err(unavailable)?;
            if let Some(edge) = edge.filter(|edge| edge.cloud == kind) {
                let until = edge.given_back_when();
                return Err(CloudError::HoldsEdge { kind: kind.as_str(), address: edge.address, until });
            }
            let asked = self.asked_of(kind).await.map_err(|e| unread(&e))?;
            let token = self.token_of(kind).await;
            self.cloud().disconnect(kind).await?;
            self.let_go(provider, token, asked).await.map_err(|e| unread(&e))
        }
        .await;
        self.servers.unlock_edge(held).await;
        outcome
    }

    /// The first half of a look at the team's edge, while it is on: a holder or standby that can no longer hold the
    /// address is replaced. What it wrote in the activity log. It reads and writes the store alone, so it waits on no
    /// provider, and on no other team's; the region of an address made before Weft kept it is its holder's until the
    /// other half has asked the provider (`made_in`).
    pub async fn choose_servers(&self) -> Result<Vec<Activity>, EdgeError> {
        let edge = self.servers.edge(self.team).await?;
        let Some(edge) = edge.filter(EdgeRecord::on) else { return Ok(Vec::new()) };
        let sorted = self.sorted(edge.cloud, edge.region.as_deref(), edge.holder.as_ref()).await?;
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
    /// its time comes. What it wrote in the activity log. It holds the team's edge lock for as long as the provider
    /// takes to answer.
    pub async fn bring_provider(
        &self,
        provider: &impl ComputeProvider,
    ) -> Result<Option<Activity>, EdgeError> {
        let Some(edge) = self.servers.edge(self.team).await? else { return Ok(None) };
        let (_, token) = self.cloud().account(edge.cloud).await?;
        let edge = self.left_if_unpublished(edge).await?;
        if !edge.on() {
            if edge.given_back_at().is_some_and(|at| self.clock.now() >= at) {
                self.give_back(provider, &token, &edge).await?;
            }
            return Ok(None);
        }
        self.made_in(provider, &token, &edge).await?;
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        match self.reconcile(provider, &token, &made).await {
            Ok(()) => Ok(None),
            Err(error @ ProviderError::Unavailable(_)) => {
                Err(EdgeError::Provider { kind: edge.cloud.as_str(), error })
            }
            Err(answered) => self.say_not_routed(&answered).await,
        }
    }

    /// The provider answered that it does not route the address to its holder, so every name of the team leads nowhere:
    /// said, and mailed, once, until something else becomes of the edge.
    async fn say_not_routed(&self, error: &ProviderError) -> Result<Option<Activity>, EdgeError> {
        let Some(edge) = self.servers.edge(self.team).await? else { return Ok(None) };
        let Some(holder) = edge.holder.as_ref() else { return Ok(None) };
        let (what, why) = not_routed(&edge, holder, error);
        if self.activity.recent_by(self.team, EDGE, 1).await?.first().is_some_and(|last| last.what == what) {
            return Ok(None);
        }
        let entry = Activity { done: false, ..self.entry(what, why) };
        self.activity.record_alert(entry.clone()).await.map_err(ActivityStoreError::from)?;
        Ok(Some(entry))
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

    pub(crate) fn entry(&self, what: String, why: String) -> Activity {
        let (team, at, by) = (self.team.clone(), self.clock.now(), EDGE.to_owned());
        Activity { team, at, by, what, why, done: true }
    }

    pub(crate) async fn log(&self, what: String, why: String) -> Result<Activity, EdgeError> {
        let entry = self.entry(what, why);
        self.activity.record(entry.clone()).await?;
        Ok(entry)
    }
}

/// What was asked of a provider could not be read or written, as the answer to someone at the account it was asked of.
pub(crate) fn unread(error: &EdgeError) -> CloudError {
    CloudError::Unavailable(error.to_string())
}

/// Why a team with an edge cannot turn another on.
pub(crate) fn on_already(edge: &EdgeRecord) -> EdgeError {
    match edge.given_back_when() {
        Some(when) => EdgeError::TurningOff { address: edge.address, when },
        None => EdgeError::AlreadyOn(edge.address),
    }
}

/// Whether `server`, about to be destroyed at `now`, may go: not while the team's edge names it, nor while its address
/// is routed to it and another server is to take it, or anybody is led there. With no holder there is none to wait for:
/// the names point at the servers themselves, and once resolvers know it the provider takes the address off the machine
/// it deletes, and the next holder is given it by the next pass. Read and acted on under the team's edge lock, with
/// `destroy`, as the models' `Destroy` (`specs/tla/EdgeAddress.tla`, `specs/tla/EdgeGivenBack.tla`).
pub(crate) async fn guarded<S, P, T>(
    servers: &S,
    provider: &P,
    token: &str,
    server: &CloudServer,
    now: Timestamp,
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
            let led_here = edge.holder.is_some() || edge.leads_nobody_at().is_none_or(|at| now < at);
            if edge.names(&server.id) || (routed_here && led_here) {
                let (server, address) = (server.id.to_string(), edge.address);
                return Err(CloudError::InEdge { server, address, when: lets_go(&edge) });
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

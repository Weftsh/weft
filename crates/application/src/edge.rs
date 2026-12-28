//! A team's edge (decision 0086, `specs/tla/EdgeAddress.tla`): one address its provider moves between its servers in
//! a connected cloud account, the holder (to which it is routed) and, once a second eligible server is online, the
//! standby. Turning it on (`crate::edge_on`) asks the provider for the address and records it with the server (or two
//! servers) chosen as placement chooses; turning it off points every name back at its server, and the address is given
//! back once resolvers have let it go. Every half minute each team's edge is looked at: a holder or standby that can no
//! longer hold it is replaced by compare-and-set, judged against the servers as they stand (`crate::edge_choosing`), and
//! the provider is brought to the record under the team's edge lock (`Edge::bring_provider`, `crate::edge_moves`), as a
//! server's leaving reads and acts under it (`crate::edge_leaving`).

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::edge::{not_routed, region_of, turned_off};
use weft_domain::edge_chosen::{SortedOut, sort_out};
use weft_domain::{
    Activity, CloudKind, CloudServer, EdgeRecord, Placement, ServerId, ServerRecord, TeamId, Timestamp,
};
use weft_ports::{
    ActivityStore, ActivityStoreError, AlertStore, Clock, CloudStore, ComputeProvider, EdgeStore,
    EdgeWritten, Ids, Mail, ProviderError, Sealer, ServerStore, ServerStoreError, TellsOfEdges, Word,
};

use crate::clouds::{CloudError, Clouds};
use crate::edge_moves::{Routed, Went};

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

/// What bringing a provider to a team's edge came to (`Edge::bring_provider`).
#[derive(Debug)]
pub struct Brought {
    /// Whether the team's routing tables now say another server of the address than before, so that the team is to be
    /// told: also where the provider then refused the move, or did not answer.
    pub changed: bool,
    /// Whether the provider said yes to a move, which it has yet to make.
    pub moving: bool,
    /// What it wrote in the activity log, or why it could not.
    pub told: Result<Option<Activity>, EdgeError>,
}

impl Brought {
    pub(crate) const fn nothing() -> Self {
        Self { changed: false, moving: false, told: Ok(None) }
    }
}

/// The team's servers as edge mode sees them for one account, and those Weft made there.
#[derive(Debug)]
pub(crate) struct Sorted {
    pub out: SortedOut,
    pub servers: Vec<ServerRecord>,
    pub made: Vec<CloudServer>,
}

/// One team's rows, as they were read, by which its servers are sorted.
#[derive(Debug, Default)]
pub(crate) struct Rows {
    /// Those Weft made, in any cloud.
    pub made: Vec<CloudServer>,
    /// Retired ones too: why a holder went is said by its row.
    pub servers: Vec<ServerRecord>,
    /// Those on `servers`.
    pub placements: Vec<Placement>,
}

impl Rows {
    /// The servers for an address of `kind` as `Edge::sorted` has it, quiet or not by `now`.
    pub(crate) fn sorted(
        self,
        kind: CloudKind,
        region: Option<&str>,
        holder: Option<&ServerId>,
        now: Timestamp,
    ) -> Sorted {
        let Self { mut made, servers, placements } = self;
        made.retain(|server| server.kind == kind);
        let region = region_of(region, holder, &made);
        let out = sort_out(&servers, &placements, &made, kind, region, now);
        Sorted { out, servers, made }
    }
}

impl Sorted {
    /// That no server of `kind`'s account may hold the address, and why each of them may not.
    pub(crate) fn too_few(&self, kind: CloudKind) -> EdgeError {
        let why = |made: &CloudServer| self.out.unfit.get(&made.id).map(|unfit| unfit.why(&made.id));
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
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        let servers = self.servers.list(self.team).await?;
        let placements = self.servers.placements_in(self.team).await?;
        let rows = Rows { made, servers, placements };
        Ok(rows.sorted(kind, region, holder, self.clock.now()))
    }

    /// Turns edge mode off: the next pass over the team's names points each at its server again, and the address is given
    /// back two TTLs after that. Its entry is saved with it, or it stays on. The edge as it now stands.
    pub async fn disable(&self) -> Result<EdgeRecord, EdgeError>
    where
        S: TellsOfEdges<A>,
    {
        for _ in 0..3 {
            let Some(edge) = self.servers.edge(self.team).await? else { return Err(EdgeError::Off) };
            if !edge.on() {
                return self.left_if_unpublished(edge).await;
            }
            let word = self.word(turned_off(edge.address));
            let (servers, at) = (self.servers, word.entry.at);
            if let EdgeWritten::Done(ended) =
                servers.end_edge_telling(self.activity, self.team, edge.revision, at, &word).await?
            {
                return self.left_if_unpublished(*ended).await;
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
        if self.servers.edge_names_left(&edge, now).await? {
            return Ok(EdgeRecord { names_left: Some(now), ..edge });
        }
        // Another pass wrote it first, or the edge moved on: as it stands now, when it still does.
        Ok(self.servers.edge(self.team).await?.unwrap_or(edge))
    }

    /// Disconnects `kind`'s account, unless the team's edge address is there, on or not yet given back: only the
    /// account's token gives it back, and an address never given back is billed for ever and keeps edge mode from
    /// being turned on again. An address asked for that no edge holds is given back with the token as it goes. Read and
    /// acted on under the team's edge lock, as a server's leaving is (`guarded`).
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

    /// The second half of a look at the team's edge, after its servers are chosen (`crate::edge_choosing`): the provider is brought to the record, and the address of an edge turned off is given back once
    /// its time comes. It holds the team's edge lock for as long as the provider takes to answer.
    pub async fn bring_provider(&self, provider: &impl ComputeProvider) -> Brought {
        let brought = self.bring(provider).await;
        brought.unwrap_or_else(|error| Brought { told: Err(error), ..Brought::nothing() })
    }

    /// `bring_provider`; an error here is one from before anything of the address was written.
    async fn bring(&self, provider: &impl ComputeProvider) -> Result<Brought, EdgeError> {
        let Some(edge) = self.servers.edge(self.team).await? else { return Ok(Brought::nothing()) };
        let (_, token) = self.cloud().account(edge.cloud).await?;
        let edge = self.left_if_unpublished(edge).await?;
        if !edge.on() {
            if edge.given_back_at().is_some_and(|at| self.clock.now() >= at) {
                self.give_back(provider, &token, &edge).await?;
            }
            return Ok(Brought::nothing());
        }
        self.made_in(provider, &token, &edge).await?;
        let made = self.clouds.servers(self.team).await.map_err(CloudError::from)?;
        let unanswered = |error| Err(EdgeError::Provider { kind: edge.cloud.as_str(), error });
        let (changed, refused) = match self.reconcile(provider, &token, &made).await {
            Ok(Routed { changed, went: Went::Asked(Err(error)) }) => (changed, error),
            Ok(Routed { changed, went }) => {
                return Ok(Brought { changed, moving: went == Went::Asked(Ok(())), told: Ok(None) });
            }
            Err(error) => (false, error),
        };
        let told = match refused {
            error @ ProviderError::Unavailable(_) => unanswered(error),
            answered => self.say_not_routed(&answered).await,
        };
        Ok(Brought { changed, moving: false, told })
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
                // conditional-write-dropped: already forgotten at this revision; the address is gone either way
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

    /// An entry that a step of the store writes as it changes the edge, and that is mailed to nobody.
    pub(crate) fn word(&self, (what, why): (String, String)) -> Word {
        Word { entry: self.entry(what, why), mail: Mail::None }
    }

    /// Writes an entry by itself. One that tells of a change to the edge's record goes with that change (`word`).
    pub(crate) async fn log(&self, what: String, why: String) -> Result<Activity, EdgeError> {
        let entry = self.entry(what, why);
        // ast-grep-ignore: entry-written-apart -- edge mode turned on, for a person who reads the error, and an address given back, whose entry can still be lost (#1645).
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

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
